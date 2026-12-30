//! The addresses under `/gh/`.

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use super::{Failure, Github, Key, Page};

pub fn router(github: Github) -> Router {
    Router::new()
        .route(
            "/gh/repo",
            get(async |State(github): State<Github>| github.answer(Key::Repository).await),
        )
        .route(
            "/gh/contributors",
            get(async |State(github): State<Github>| github.answer(Key::Contributors).await),
        )
        .route("/gh/stargazers", get(stargazers))
        .route("/gh/{*other}", get(async || StatusCode::NOT_FOUND))
        .with_state(github)
}

async fn stargazers(State(github): State<Github>, RawQuery(query): RawQuery) -> Response {
    let page = query
        .iter()
        .flat_map(|query| query.split('&'))
        .find_map(|parameter| parameter.strip_prefix("page="))
        .and_then(Page::parse);
    match page {
        Some(page) => github.answer(Key::Stargazers(page)).await,
        None => unavailable(StatusCode::BAD_REQUEST),
    }
}

impl Github {
    async fn answer(&self, key: Key) -> Response {
        let (outcome, source) = self.cache.get(key).await;
        let mut response = match outcome {
            Ok(body) => (
                [
                    (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                    (header::CACHE_CONTROL, "public, max-age=300"),
                ],
                body,
            )
                .into_response(),
            Err(failure) => unavailable(match failure {
                Failure::Refused(status) => status,
                Failure::Failed => StatusCode::BAD_GATEWAY,
                Failure::TimedOut => StatusCode::GATEWAY_TIMEOUT,
            }),
        };
        response
            .headers_mut()
            .insert("x-cache", HeaderValue::from_static(source.as_str()));
        response
    }
}

/// The one error body. What GitHub said is not passed on.
fn unavailable(status: StatusCode) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        r#"{"error":"github_unavailable"}"#,
    )
        .into_response()
}
