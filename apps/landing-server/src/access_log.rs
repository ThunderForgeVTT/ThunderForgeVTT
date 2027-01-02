//! One JSON line on standard output for each public request
//! (`contracts/log-and-metrics.md`, research R11).
//!
//! A [`Record`] is made from the allowed values and nothing else. The request's
//! headers never reach the code that writes, so what must not be logged has no
//! way in.

use std::fmt;
use std::io::Write;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use http_body::{Frame, SizeHint};
use serde::Serialize;
use tokio::time::Instant;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime as _, SystemTime};
use url::Url;

use crate::metrics::{InFlight, Metrics};

/// A visitor who left before the answer began; nginx's number for it.
const LEFT: u16 = 499;

/// Where the lines go. Clones share it.
#[derive(Clone)]
pub struct AccessLog(Arc<Mutex<Box<dyn Write + Send>>>);

impl AccessLog {
    pub fn new(to: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Box::new(to))))
    }

    pub fn stdout() -> Self {
        Self::new(std::io::stdout())
    }

    /// One write for the whole line, so that lines never mix. A log that
    /// cannot be written is no reason to fail a visitor.
    fn write(&self, record: &Record<'_>) {
        let Ok(mut line) = serde_json::to_vec(record) else {
            return;
        };
        line.push(b'\n');
        let mut to = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = to.write_all(&line).and_then(|()| to.flush());
    }
}

impl fmt::Debug for AccessLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessLog")
    }
}

/// The contract's fields, and no others.
#[derive(Serialize)]
struct Record<'a> {
    time: String,
    method: &'a str,
    path: &'a str,
    status: u16,
    bytes: u64,
    request_time: f64,
    cache: &'a str,
    referrer_origin: &'a str,
}

/// A request under way. Dropping it is its end, whatever ended it: the last
/// byte, a failure or a visitor who left.
struct Running {
    /// None for the health check.
    log: Option<AccessLog>,
    metrics: Metrics,
    _in_flight: InFlight,
    began: Instant,
    method: Method,
    path: String,
    referrer_origin: String,
    status: u16,
    cache: String,
    bytes: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.metrics.answered(self.status);
        let Some(log) = &self.log else { return };
        let mut time = String::new();
        let _ = SystemTime.format_time(&mut Writer::new(&mut time));
        log.write(&Record {
            time,
            method: self.method.as_str(),
            path: &self.path,
            status: self.status,
            bytes: self.bytes,
            request_time: (self.began.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
            cache: &self.cache,
            referrer_origin: &self.referrer_origin,
        });
    }
}

/// The scheme and host of the page that linked here. Never its path, its query
/// or a name and password.
fn referrer_origin(headers: &HeaderMap) -> String {
    headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Url::parse(value).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_default()
}

pub(crate) async fn every_request(
    State((log, metrics)): State<(AccessLog, Metrics)>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let mut running = Running {
        log: (path != "/healthz").then_some(log),
        _in_flight: metrics.request_began(),
        metrics,
        began: Instant::now(),
        method: request.method().clone(),
        path: path.to_string(),
        referrer_origin: referrer_origin(request.headers()),
        status: LEFT,
        cache: String::new(),
        bytes: 0,
    };
    let response = next.run(request).await;
    running.status = response.status().as_u16();
    if running.path.starts_with("/gh/") {
        running.cache = response
            .headers()
            .get("x-cache")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
    }
    response.map(|body| Body::new(Counting { body, running }))
}

/// Passes a body on as it is, length included, and counts what is taken.
struct Counting {
    body: Body,
    running: Running,
}

impl HttpBody for Counting {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let polled = Pin::new(&mut self.body).poll_frame(cx);
        if let Poll::Ready(Some(Ok(frame))) = &polled
            && let Some(data) = frame.data_ref()
        {
            self.running.bytes += data.len() as u64;
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}
