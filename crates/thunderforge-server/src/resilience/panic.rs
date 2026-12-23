//! Spec 127 US1 (research R8): a panic ends only its request, socket, loop
//! pass or blocking job; it is logged once, with where it happened and on
//! which surface, and counted in `thunderforge.panics{surface}`.
//!
//! The release build unwinds (`[profile.release] panic = "unwind"`), so a
//! panic is an unwind these wrappers stop. Which surface a panic happened on
//! is a thread-local, set by [`Contained`] and [`ContainLayer`] around every
//! poll and read by the hook [`install_hook`] installs: the hook is the only
//! place that logs and counts, so every panic is logged exactly once however
//! many wrappers it passes through.

use std::any::Any;
use std::cell::Cell;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tower::Layer;
use tower_http::catch_panic::{CatchPanic, CatchPanicLayer};

/// Where a panic was contained. Its string is the `surface` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Http,
    Graphql,
    Websocket,
    Mcp,
    Background,
    Blocking,
    Other,
}

impl Surface {
    pub const ALL: [Surface; 7] = [
        Self::Http,
        Self::Graphql,
        Self::Websocket,
        Self::Mcp,
        Self::Background,
        Self::Blocking,
        Self::Other,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Graphql => "graphql",
            Self::Websocket => "websocket",
            Self::Mcp => "mcp",
            Self::Background => "background",
            Self::Blocking => "blocking",
            Self::Other => "other",
        }
    }
}

thread_local! {
    static CURRENT: Cell<Surface> = const { Cell::new(Surface::Other) };
}

/// The surface the current thread is running, `Other` outside any wrapper.
pub fn current() -> Surface {
    CURRENT.with(Cell::get)
}

/// Runs `f` with `surface` as the current one, restoring the previous one
/// after (also when `f` unwinds).
pub fn with_surface<R>(surface: Surface, f: impl FnOnce() -> R) -> R {
    struct Restore(Surface);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.replace(surface)));
    f()
}

static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// How many panics this process has contained on `surface`.
pub fn panic_count(surface: Surface) -> u64 {
    COUNTS[surface as usize].load(Ordering::Relaxed)
}

fn count(surface: Surface) {
    COUNTS[surface as usize].fetch_add(1, Ordering::Relaxed);
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.panics.add(
            1,
            &[opentelemetry::KeyValue::new("surface", surface.as_str())],
        );
    }
}

/// The message a panic carried, if it was a string. Never formats an
/// unknown payload: its `Display` could panic inside the hook.
fn message_of(payload: &(dyn Any + Send)) -> Option<&str> {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
}

/// Installs the process's panic hook (once; later calls do nothing). It
/// logs one `tracing` error per panic, with the surface, `file:line` and the
/// message through `telemetry::redact`, and counts it. It replaces the
/// default hook rather than chaining to it, so a panic is one structured
/// line, not that line plus a stderr dump. (Under `cfg(test)` it also calls
/// the previous hook, so a failing test still prints why.)
pub fn install_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        #[cfg(test)]
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let surface = current();
            let location = info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()))
                .unwrap_or_else(|| "unknown".to_string());
            let message = match message_of(info.payload()) {
                Some(text) => crate::telemetry::redact::redact(text),
                None => "non-string panic payload".to_string(),
            };
            tracing::error!(
                surface = surface.as_str(),
                location = location.as_str(),
                "panic contained: {message}"
            );
            count(surface);
            #[cfg(test)]
            if surface == Surface::Other {
                previous(info);
            }
        }));
    });
}

/// A panic that [`Contained`] stopped. The hook already logged and counted
/// it; this only says it happened.
#[derive(Debug)]
pub struct PanicContained;

impl std::fmt::Display for PanicContained {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a panic was contained")
    }
}

impl std::error::Error for PanicContained {}

/// A future run on `surface`: each poll sets the surface, and a panic in a
/// poll ends this future with `Err(PanicContained)` instead of unwinding
/// further.
pub struct Contained<F> {
    surface: Surface,
    inner: Option<Pin<Box<F>>>,
}

impl<F: Future> Contained<F> {
    pub fn new(surface: Surface, inner: F) -> Self {
        Self {
            surface,
            inner: Some(Box::pin(inner)),
        }
    }
}

impl<F: Future> Future for Contained<F> {
    type Output = Result<F::Output, PanicContained>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let surface = self.surface;
        let Some(inner) = self.inner.as_mut() else {
            return Poll::Ready(Err(PanicContained));
        };
        let polled = with_surface(surface, || {
            catch_unwind(AssertUnwindSafe(|| inner.as_mut().poll(cx)))
        });
        match polled {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(out)) => {
                self.inner = None;
                Poll::Ready(Ok(out))
            }
            Err(_) => {
                // Dropping the future may itself panic; that is contained too.
                let inner = self.inner.take();
                let _ = with_surface(surface, || catch_unwind(AssertUnwindSafe(|| drop(inner))));
                Poll::Ready(Err(PanicContained))
            }
        }
    }
}

/// The 500 a contained HTTP panic answers.
pub fn internal_error() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": "internal_error" })),
    )
        .into_response()
}

fn panic_response(_: Box<dyn Any + Send + 'static>) -> Response {
    internal_error()
}

/// A tower layer: requests through it run on `surface`, and a panic in the
/// handler answers 500 `{"error":"internal_error"}`.
#[derive(Clone, Copy, Debug)]
pub struct ContainLayer {
    surface: Surface,
}

impl ContainLayer {
    pub const fn new(surface: Surface) -> Self {
        Self { surface }
    }
}

type PanicHandler = fn(Box<dyn Any + Send + 'static>) -> Response;

impl<S> Layer<S> for ContainLayer {
    type Service = OnSurface<CatchPanic<S, PanicHandler>>;

    fn layer(&self, inner: S) -> Self::Service {
        OnSurface {
            surface: self.surface,
            inner: CatchPanicLayer::custom(panic_response as PanicHandler).layer(inner),
        }
    }
}

/// Sets the surface around `call` and every poll of the response future.
#[derive(Clone, Debug)]
pub struct OnSurface<S> {
    surface: Surface,
    inner: S,
}

impl<S, R> tower::Service<R> for OnSurface<S>
where
    S: tower::Service<R>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = OnSurfaceFuture<S::Future>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: R) -> Self::Future {
        let surface = self.surface;
        let inner = with_surface(surface, || self.inner.call(req));
        OnSurfaceFuture {
            surface,
            inner: Box::pin(inner),
        }
    }
}

pub struct OnSurfaceFuture<F> {
    surface: Surface,
    inner: Pin<Box<F>>,
}

impl<F: Future> Future for OnSurfaceFuture<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let surface = self.surface;
        with_surface(surface, || self.inner.as_mut().poll(cx))
    }
}
