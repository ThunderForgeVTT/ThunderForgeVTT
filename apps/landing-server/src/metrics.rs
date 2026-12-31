//! What the dashboards and alerts read, on a private address
//! (`contracts/log-and-metrics.md`, research R12).

use std::io::{self, IoSlice};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use axum::serve::Listener;
use mbr_metrics_text::axum::metrics_handler;
use mbr_metrics_text::{Gauge, LabelValue, MetricsError, Registry, TypedCounter, TypedGauge};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::AppState;

/// A label with a fixed list of values, the only kind there is here.
macro_rules! label {
    ($(#[$doc:meta])* $type:ident, $name:literal, $($value:ident = $text:literal),+) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum $type {
            $($value),+
        }

        impl LabelValue for $type {
            const NAMES: &'static [&'static str] = &[$name];

            fn values(&self) -> Vec<&'static str> {
                vec![match self { $(Self::$value => $text),+ }]
            }

            fn all() -> Vec<Self> {
                vec![$(Self::$value),+]
            }
        }
    };
}

label!(
    /// The first digit of a status.
    Class,
    "class",
    Success = "2xx",
    Redirect = "3xx",
    Refusal = "4xx",
    Failure = "5xx"
);
label!(
    /// How a request to GitHub ended.
    Outcome,
    "outcome",
    Ok = "ok",
    Refused = "refused",
    Failed = "failed",
    Timeout = "timeout"
);
label!(
    /// What a request to GitHub carries.
    Kind,
    "kind",
    App = "app",
    Token = "token",
    None = "none"
);

/// The numbers. Clones share them.
#[derive(Clone, Debug)]
pub struct Metrics {
    registry: Arc<Registry>,
    requests: TypedCounter<Class>,
    in_flight: Arc<Gauge>,
    connections: Arc<Gauge>,
    github: TypedCounter<Outcome>,
    credential: TypedGauge<Kind>,
}

impl Metrics {
    /// # Errors
    ///
    /// When a name is not one Prometheus takes, or is used twice. Neither
    /// depends on anything outside this file.
    pub fn new() -> Result<Self, MetricsError> {
        let registry = Registry::new();
        let requests = TypedCounter::new(
            "landing_http_requests_total",
            "Requests on the public address, by class of status.",
        )?;
        registry.register(Arc::new(requests.clone()))?;
        let in_flight = registry.gauge(
            "landing_http_requests_in_flight",
            "Requests begun and not yet answered to the last byte.",
            &[],
        )?;
        let connections = registry.gauge(
            "landing_connections_open",
            "Connections open on the public address.",
            &[],
        )?;
        // A plain gauge is not written until it is set, and "no value" on a
        // panel would read as a broken one.
        in_flight.set(0);
        connections.set(0);
        let github = TypedCounter::new(
            "landing_github_requests_total",
            "Requests to GitHub for the star chart, by outcome.",
        )?;
        registry.register(Arc::new(github.clone()))?;
        let credential = TypedGauge::new(
            "landing_github_credential",
            "What requests to GitHub carry: 1 for the one in use.",
        )?;
        registry.register(Arc::new(credential.clone()))?;
        Ok(Self {
            registry: Arc::new(registry),
            requests,
            in_flight,
            connections,
            github,
            credential,
        })
    }

    pub(crate) fn request_began(&self) -> InFlight {
        InFlight(Raised::new(&self.in_flight))
    }

    pub(crate) fn answered(&self, status: u16) {
        let class = match status {
            ..300 => Class::Success,
            300..400 => Class::Redirect,
            400..500 => Class::Refusal,
            500.. => Class::Failure,
        };
        self.requests.with(class).inc();
    }

    pub(crate) fn github_answered(&self, outcome: Outcome) {
        self.github.with(outcome).inc();
    }

    fn credential_is(&self, in_use: Kind) {
        for kind in Kind::all() {
            self.credential.with(kind).set((kind == in_use).into());
        }
    }
}

/// One more, until it is dropped.
#[derive(Debug)]
struct Raised(Arc<Gauge>);

impl Raised {
    fn new(gauge: &Arc<Gauge>) -> Self {
        gauge.inc();
        Self(Arc::clone(gauge))
    }
}

impl Drop for Raised {
    fn drop(&mut self) {
        self.0.dec();
    }
}

/// Held for as long as a request runs.
#[derive(Debug)]
pub(crate) struct InFlight(#[expect(dead_code, reason = "held for its end")] Raised);

/// `GET /metrics` and nothing else, for the private address.
pub fn router(state: &AppState) -> Router {
    let (metrics, github) = (state.metrics.clone(), state.github.clone());
    Router::new().route(
        "/metrics",
        get(async move || {
            // Asked now: a token expires without anything happening here.
            metrics.credential_is(github.credential_in_use());
            metrics_handler(State(Arc::clone(&metrics.registry))).await
        }),
    )
}

/// A listener whose open connections are counted, however each one ends.
#[derive(Debug)]
pub struct Counted<L> {
    listener: L,
    open: Arc<Gauge>,
}

impl<L> Counted<L> {
    pub fn new(listener: L, metrics: &Metrics) -> Self {
        Self {
            listener,
            open: Arc::clone(&metrics.connections),
        }
    }
}

impl<L: Listener> Listener for Counted<L> {
    type Io = Connection<L::Io>;
    type Addr = L::Addr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        let (io, address) = self.listener.accept().await;
        let connection = Connection {
            io,
            _open: Raised::new(&self.open),
        };
        (connection, address)
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

/// A connection that is counted until it is dropped.
#[derive(Debug)]
pub struct Connection<T> {
    io: T,
    _open: Raised,
}

impl<T: AsyncRead + Unpin> AsyncRead for Connection<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Connection<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }

    // Without these two, headers and body would go out in separate writes.
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}
