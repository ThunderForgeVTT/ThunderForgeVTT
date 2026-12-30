//! What keeps one bad minute from taking the site down (research R9).
//!
//! The limits cover the time until an answer starts, never the download, so a
//! slow phone fetching the engine is not cut off and does not hold a place.

use std::any::Any;
use std::time::Duration;

use axum::error_handling::HandleErrorLayer;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{BoxError, Router};
use tower::ServiceBuilder;
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::timeout::TimeoutLayer;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Requests waiting for their answer at once. One more is refused.
    pub in_flight: usize,
    /// How long an answer may take to start.
    pub answer_within: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            in_flight: 512,
            answer_within: Duration::from_secs(30),
        }
    }
}

/// `routes`, under the limits, with a panic kept to its own request.
pub fn protect(routes: Router, limits: Limits) -> Router {
    routes.layer(
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(refused))
            .load_shed()
            .layer(GlobalConcurrencyLimitLayer::new(limits.in_flight))
            .layer(CatchPanicLayer::custom(panicked))
            .layer(TimeoutLayer::with_status_code(
                StatusCode::GATEWAY_TIMEOUT,
                limits.answer_within,
            )),
    )
}

/// The only error the stack makes: there is no place left.
async fn refused(_: BoxError) -> impl IntoResponse {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
}

/// The panic hook has logged where it happened. The visitor is told nothing.
fn panicked(_: Box<dyn Any + Send + 'static>) -> Response {
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// Logs a panic as the server's other messages are logged, with where it
/// happened and not what it said: the text could hold a value.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(at, "panicked");
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use axum::body::{Body, Bytes, to_bytes};
    use axum::http::Request;
    use axum::routing::get;
    use futures_util::{StreamExt as _, stream};
    use tokio::sync::Notify;
    use tower::ServiceExt as _;

    async fn ask(app: &Router, path: &str) -> Response {
        let request = Request::get(path).body(Body::empty()).unwrap();
        app.clone().oneshot(request).await.unwrap()
    }

    fn at_most(in_flight: usize) -> Limits {
        Limits {
            in_flight,
            ..Limits::default()
        }
    }

    #[test]
    fn the_limits_are_the_contracts() {
        let limits = Limits::default();
        assert_eq!(limits.in_flight, 512);
        assert_eq!(limits.answer_within, Duration::from_secs(30));
    }

    #[tokio::test]
    async fn one_request_too_many_is_refused_at_once_and_the_rest_are_answered() {
        let (started, go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (tell, wait) = (started.clone(), go.clone());
        let app = protect(
            Router::new()
                .route(
                    "/slow",
                    get(async move || {
                        tell.notify_one();
                        wait.notified().await;
                        "done"
                    }),
                )
                .route("/quick", get(async || "quick")),
            at_most(1),
        );
        let slow = tokio::spawn({
            let app = app.clone();
            async move { ask(&app, "/slow").await }
        });
        started.notified().await;

        // Another route: the limit is one for all of them.
        let response = ask(&app, "/quick").await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["retry-after"], "1");

        go.notify_one();
        assert_eq!(slow.await.unwrap().status(), StatusCode::OK);
        assert_eq!(ask(&app, "/quick").await.status(), StatusCode::OK);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_never_starts_is_given_up_after_thirty_seconds() {
        let app = protect(
            Router::new().route("/stuck", get(std::future::pending::<()>)),
            at_most(1),
        );
        let before = tokio::time::Instant::now();
        assert_eq!(
            ask(&app, "/stuck").await.status(),
            StatusCode::GATEWAY_TIMEOUT
        );
        assert_eq!(before.elapsed().as_secs(), 30);
        // And its place is free again.
        assert_eq!(
            ask(&app, "/stuck").await.status(),
            StatusCode::GATEWAY_TIMEOUT
        );
    }

    #[tokio::test]
    async fn a_panic_is_that_requests_alone() {
        async fn broken() {
            panic!("on purpose");
        }
        let app = protect(
            Router::new()
                .route("/broken", get(broken))
                .route("/fine", get(async || "fine")),
            at_most(1),
        );
        for _ in 0..3 {
            let response = ask(&app, "/broken").await;
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert!(body.is_empty(), "{body:?}");
            assert_eq!(ask(&app, "/fine").await.status(), StatusCode::OK);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_download_is_not_cut_off_and_holds_no_place() {
        let download = async || {
            Body::from_stream(stream::iter(0..10).then(async |n: u8| {
                tokio::time::sleep(Duration::from_secs(60)).await;
                Ok::<_, std::io::Error>(Bytes::from(vec![n]))
            }))
        };
        let app = protect(Router::new().route("/big", get(download)), at_most(1));
        let first = ask(&app, "/big").await;
        let second = ask(&app, "/big").await;
        for response in [first, second] {
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(body.len(), 10);
        }
    }
}
