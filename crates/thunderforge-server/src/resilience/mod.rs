//! Spec 127: one bad request never takes the server down.
//!
//! Everything that turns a defect into an error instead of an outage lives
//! here, so `main.rs` only composes it:
//!
//! - [`panic`]: which surface a panic happened on, the hook that logs and
//!   counts it once, and the wrappers that keep it inside its request,
//!   socket or loop pass.
//! - [`refusal`]: the fixed list of reasons a request is refused and how
//!   each renders (contracts/refusals.md).
//! - [`budgets`]: the GraphQL budgets per endpoint (contracts/budgets.md).
//! - [`supervisor`]: background loops restarted with backoff, their
//!   heartbeats feeding liveness.
//! - [`blocking`]: CPU-heavy work off the async workers, behind semaphores.
//! - [`shutdown`]: the process-wide shutdown token and the startup wait for
//!   the database.
//! - `probe` (feature `panic-probe` only): routes that panic on purpose for
//!   the release-profile proof.

pub mod blocking;
pub mod budgets;
pub mod panic;
#[cfg(feature = "panic-probe")]
pub mod probe;
pub mod probes;
pub mod refusal;
pub mod shutdown;
pub mod supervisor;

use std::sync::LazyLock;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use self::panic::{ContainLayer, Surface};
use self::refusal::{Refusal, RefusalReason};

/// The cap on an upload's body: one picture, map or sheet, or a GraphQL
/// multipart request. The same 50 MiB every upload path already checks.
pub const MAX_UPLOAD_BYTES: usize = crate::storage::transcode::MAX_UPLOAD_BYTES;

/// Files in one GraphQL multipart request.
pub const MAX_UPLOAD_FILES: usize = 8;

const DEFAULT_MAX_BODY_BYTES: usize = 1024 * 1024;

fn parsed<T: std::str::FromStr>(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &str,
    default: T,
) -> T {
    lookup(name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

static MAX_BODY_BYTES: LazyLock<usize> = LazyLock::new(|| Limits::from_env().max_body);

/// The budgets the layer assembly applies (contracts/budgets.md).
#[derive(Clone, Debug)]
pub struct Limits {
    /// Every route outside the upload class: 1 MiB
    /// (`THUNDERFORGE_MAX_BODY_BYTES`).
    pub max_body: usize,
    /// An ordinary request's time budget: 30 s
    /// (`THUNDERFORGE_REQUEST_TIMEOUT_SECS`).
    pub request_timeout: Duration,
    /// An upload, import or export's: 300 s
    /// (`THUNDERFORGE_UPLOAD_TIMEOUT_SECS`).
    pub upload_timeout: Duration,
    /// Requests in flight before the next is shed with 503 `busy`: 256
    /// (`THUNDERFORGE_MAX_IN_FLIGHT`).
    pub max_in_flight: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self::from_env()
    }
}

impl Limits {
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// From `lookup`; a missing or unparsable value keeps the contract's.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            max_body: parsed(
                &lookup,
                "THUNDERFORGE_MAX_BODY_BYTES",
                DEFAULT_MAX_BODY_BYTES,
            ),
            request_timeout: Duration::from_secs(parsed(
                &lookup,
                "THUNDERFORGE_REQUEST_TIMEOUT_SECS",
                30,
            )),
            upload_timeout: Duration::from_secs(parsed(
                &lookup,
                "THUNDERFORGE_UPLOAD_TIMEOUT_SECS",
                300,
            )),
            max_in_flight: parsed(&lookup, "THUNDERFORGE_MAX_IN_FLIGHT", 256usize).max(1),
        }
    }
}

/// The app's routes by class. Each class gets its own caps, side by side
/// and never nested: a 1 MiB layer outside a 50 MiB one would cap uploads
/// at 1 MiB, because the outer limit wins.
pub struct RouteClasses<S> {
    /// `/healthz`, `/readyz`: no cap, no timeout, never shed.
    pub probe: Router<S>,
    /// Everything else that takes a small body.
    pub ordinary: Router<S>,
    /// Uploads, imports, exports and `/graphql` (whose JSON is still held
    /// to the ordinary cap by [`graphql_request`]).
    pub upload: Router<S>,
    /// `/ws` and `/mcp`: the body cap, no time budget.
    pub long_lived: Router<S>,
}

/// One router from the classes, each under its own caps:
///
/// | class | body | time | in flight |
/// |-------|------|------|-----------|
/// | probe | none | none | never shed |
/// | ordinary | `max_body` | `request_timeout` | shared limit |
/// | upload | [`MAX_UPLOAD_BYTES`] | `upload_timeout` | shared limit |
/// | long-lived | `max_body` | none | shared limit |
///
/// One in-flight limit is shared by the three classes; a request over it
/// is shed at once with 503 `busy`, never queued (AGENTS.md §3). An
/// upgrade or a stream holds its slot only until its response starts.
pub fn assemble<S>(classes: RouteClasses<S>, limits: &Limits) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    use axum::error_handling::HandleErrorLayer;
    use tower::ServiceBuilder;

    let RouteClasses {
        probe,
        ordinary,
        upload,
        long_lived,
    } = classes;
    let in_flight = tower::limit::GlobalConcurrencyLimitLayer::new(limits.max_in_flight);
    let shed = || {
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(load_error))
            .layer(tower::load_shed::LoadShedLayer::new())
            .layer(in_flight.clone())
    };
    let timed = |budget: Duration| {
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(load_error))
            .layer(tower::timeout::TimeoutLayer::new(budget))
    };
    let capped = |limit: usize| axum::middleware::from_fn_with_state(limit, cap_body);

    probe
        .merge(
            ordinary
                .layer(capped(limits.max_body))
                .layer(timed(limits.request_timeout))
                .layer(shed()),
        )
        .merge(
            upload
                .layer(capped(MAX_UPLOAD_BYTES))
                .layer(timed(limits.upload_timeout))
                .layer(shed()),
        )
        .merge(long_lived.layer(capped(limits.max_body)).layer(shed()))
}

/// Shed or timed out: the refusal; anything else a layer below raised
/// (none does today): 500.
async fn load_error(error: tower::BoxError) -> Response {
    if error.is::<tower::load_shed::error::Overloaded>() {
        Refusal::new(RefusalReason::Busy, 0).into_response()
    } else if error.is::<tower::timeout::error::Elapsed>() {
        Refusal::new(RefusalReason::Timeout, 0).into_response()
    } else {
        tracing::error!(error = %error, "a request layer failed");
        panic::internal_error()
    }
}

fn declared_length(headers: &axum::http::HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
}

fn body_size(limit: usize) -> Response {
    Refusal::new(RefusalReason::BodySize, limit as u64).into_response()
}

/// A declared length over `limit` is refused before the handler runs; a
/// body without one is cut off at `limit`, which axum's extractors answer
/// 413 (the length-limit error they recognise).
async fn cap_body(State(limit): State<usize>, request: Request, next: Next) -> Response {
    if declared_length(request.headers()).is_some_and(|n| n > limit as u64) {
        return body_size(limit);
    }
    let request = request.map(|body| Body::new(http_body_util::Limited::new(body, limit)));
    next.run(request).await
}

fn is_length_limit(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(e) = current {
        if e.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        current = e.source();
    }
    false
}

/// A GraphQL request from an HTTP one, under the right cap for what it is:
/// JSON at the ordinary cap (1 MiB), multipart at [`MAX_UPLOAD_BYTES`] with
/// at most [`MAX_UPLOAD_FILES`] files. Replaces the `GraphQLRequest`
/// extractor, which reads whatever it is given.
///
/// # Errors
///
/// The response to send instead: 413 `body_size`, or 400 for a body that
/// is not a GraphQL request.
#[allow(clippy::result_large_err)] // the error is the finished response, made once per refused request
pub async fn graphql_request(request: Request) -> Result<async_graphql::BatchRequest, Response> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let multipart = content_type.as_deref().is_some_and(|ct| {
        ct.trim_start()
            .to_ascii_lowercase()
            .starts_with("multipart/")
    });
    let limit = if multipart {
        MAX_UPLOAD_BYTES
    } else {
        *MAX_BODY_BYTES
    };
    if declared_length(request.headers()).is_some_and(|n| n > limit as u64) {
        return Err(body_size(limit));
    }
    let bytes = match axum::body::to_bytes(request.into_body(), limit).await {
        Ok(bytes) => bytes,
        Err(e) if is_length_limit(&e) => return Err(body_size(limit)),
        Err(e) => return Err(bad_request(&e.to_string())),
    };
    let options = async_graphql::http::MultipartOptions::default()
        .max_file_size(MAX_UPLOAD_BYTES)
        .max_num_files(MAX_UPLOAD_FILES);
    let batch = async_graphql::http::receive_batch_body(content_type, bytes.as_ref(), options)
        .await
        .map_err(|e| match e {
            async_graphql::ParseRequestError::PayloadTooLarge => body_size(limit),
            other => bad_request(&other.to_string()),
        })?;
    let files: usize = batch.iter().map(|r| r.uploads.len()).sum();
    if files > MAX_UPLOAD_FILES {
        return Err(bad_request(&format!(
            "At most {MAX_UPLOAD_FILES} files may be sent in one request."
        )));
    }
    Ok(batch)
}

/// [`graphql_request`] for one operation: what both GraphQL endpoints take
/// (a batch is refused, as the extractor it replaces refused one).
///
/// # Errors
///
/// As [`graphql_request`], and 400 for a batch.
#[allow(clippy::result_large_err)] // the error is the finished response, made once per refused request
pub async fn graphql_single(request: Request) -> Result<async_graphql::Request, Response> {
    graphql_request(request)
        .await?
        .into_single()
        .map_err(|e| bad_request(&e.to_string()))
}

fn bad_request(message: &str) -> Response {
    (
        axum::http::StatusCode::BAD_REQUEST,
        axum::Json(serde_json::json!({ "errors": [{ "message": message }] })),
    )
        .into_response()
}

/// The outermost layer of the app: every request runs on the `http`
/// surface, and a panic no inner layer contained answers 500
/// `{"error":"internal_error"}` for that request alone.
pub fn layers<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(ContainLayer::new(Surface::Http))
}

/// Route layer for the GraphQL routes: a resolver's panic is counted as
/// `graphql`.
pub const fn graphql_layer() -> ContainLayer {
    ContainLayer::new(Surface::Graphql)
}

/// Layer for the MCP router: a tool call's panic is counted as `mcp`.
pub const fn mcp_layer() -> ContainLayer {
    ContainLayer::new(Surface::Mcp)
}

#[cfg(test)]
mod blocking_load_tests;
#[cfg(test)]
mod blocking_tests;
#[cfg(test)]
mod body_limit_tests;
#[cfg(test)]
mod budgets_tests;
#[cfg(test)]
mod load_tests;
#[cfg(test)]
mod panic_tests;
#[cfg(test)]
mod probe_route_tests;
#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
mod router_tests;
#[cfg(test)]
mod shutdown_tests;
#[cfg(test)]
mod supervisor_tests;
#[cfg(test)]
pub(crate) mod test_capture;
#[cfg(test)]
pub(crate) mod test_schema;

/// Tests that assert an exact change in a process-wide counter take this,
/// so two of them never count the same label at once. Synchronous tests
/// take it with [`counter_test_lock`], async ones with `.lock().await`.
#[cfg(test)]
pub(crate) static COUNTER_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// [`COUNTER_TEST_LOCK`] from a synchronous test (outside any runtime).
#[cfg(test)]
pub(crate) fn counter_test_lock() -> tokio::sync::MutexGuard<'static, ()> {
    COUNTER_TEST_LOCK.blocking_lock()
}
