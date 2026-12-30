//! `thunderforge-landing-server`: thunderforge.dev on our own server
//! (spec 130, ADR-130).
//!
//! It answers its health check and nothing else yet. The site, the GitHub
//! window, the log and the metrics follow in `specs/130-homepage-server/tasks.md`.

use axum::Router;
use axum::routing::get;

/// Everything the public address answers.
pub fn app() -> Router {
    Router::new().route("/healthz", get(async || "ok\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt as _;

    #[tokio::test]
    async fn the_health_check_answers_ok() {
        let request = Request::get("/healthz").body(Body::empty()).unwrap();
        let response = app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"],
            "text/plain; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body, "ok\n");
    }
}
