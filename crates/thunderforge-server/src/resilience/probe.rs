//! Spec 127 T018: things that panic on purpose, for the release-profile
//! proof (`pnpm resilience:probe`). Built only with the `panic-probe`
//! feature, which no shipped build enables (`scripts/check-panic-profile.mjs`
//! fails if the Dockerfile, the Makefile or CI names it), so the committed
//! schema and every real deployment are without them.
//!
//! - `GET /api/__probe/panic`: an HTTP handler that panics (`http`).
//! - `query { _probePanic }`: a resolver that panics (`graphql`).
//! - `POST /mcp/__probe/panic`: a handler under the MCP router's layer
//!   (`mcp`). A route rather than a tool: a real tool call needs an
//!   assistant's OAuth grant, which a release build cannot mint for a test,
//!   and the layer that contains it is the same one every tool call runs in.
//! - `subscription { probePanic }`: a subscription whose stream panics on its
//!   first poll (`websocket`); `probeTicks` ticks, for the socket that must
//!   keep receiving.

use async_graphql::{Object, Subscription};
use axum::Router;
use axum::routing::{get, post};
use futures_util::Stream;

async fn panic_handler() -> &'static str {
    panic!("panic-probe: http")
}

/// `GET /__probe/panic`, for the API router.
pub fn api_router<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/__probe/panic", get(panic_handler))
}

async fn mcp_panic_handler() -> &'static str {
    panic!("panic-probe: mcp")
}

/// `POST /mcp/__probe/panic`, merged into the MCP router under its layer.
pub fn mcp_router<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/mcp/__probe/panic", post(mcp_panic_handler))
}

#[derive(Default)]
pub struct ProbeQuery;

#[Object]
#[allow(unreachable_code)]
impl ProbeQuery {
    #[graphql(name = "_probePanic")]
    async fn probe_panic(&self) -> bool {
        panic!("panic-probe: graphql")
    }
}

#[derive(Default)]
pub struct ProbeSubscription;

#[Subscription]
#[allow(unreachable_code)]
impl ProbeSubscription {
    async fn probe_panic(&self) -> impl Stream<Item = bool> {
        futures_util::stream::poll_fn(|_| -> std::task::Poll<Option<bool>> {
            panic!("panic-probe: websocket")
        })
    }

    /// A tick every 100 ms: the probe's other socket watches it keep coming.
    async fn probe_ticks(&self) -> impl Stream<Item = i32> {
        futures_util::stream::unfold(0, |n| async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            Some((n, n + 1))
        })
    }
}
