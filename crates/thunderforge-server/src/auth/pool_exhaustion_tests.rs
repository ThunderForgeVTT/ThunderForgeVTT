//! Spec 127 T022: with every pool connection held, each sign-in path
//! answers 503 `db_unavailable` within 2 s instead of panicking, and signs
//! in again once the connection is released.

use std::time::{Duration, Instant};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt as _;

use crate::state::AppState;
use crate::test_support::test_app_state;

/// A state whose pool has one connection and a 1 s checkout timeout.
fn exhausted_state() -> AppState {
    let mut state = test_app_state();
    state.pg = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None)
        .acquire_timeout(Duration::from_secs(1))
        .connect_lazy(&crate::test_support::test_database_url())
        .expect("a pool of one");
    state
}

fn json(method: &str, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("user-agent", "pool-exhaustion-test")
        .body(Body::from(body.to_string()))
        .expect("request")
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header("user-agent", "pool-exhaustion-test")
        .body(Body::empty())
        .expect("request")
}

/// Every sign-in path the database can fail under, with a body that gets
/// it past validation to its first query.
fn sign_in_paths() -> Vec<(&'static str, Request<Body>)> {
    let id = uuid::Uuid::now_v7();
    vec![
        (
            "password sign-in",
            json(
                "POST",
                "/authentication/login",
                serde_json::json!({ "identifier": "someone", "password": "a password" }),
            ),
        ),
        (
            "OAuth start",
            get("/authentication/oauth/discord/start?redirect_uri=http%3A%2F%2Flocalhost%2Fcb"),
        ),
        (
            "OAuth callback",
            get("/authentication/oauth/discord/callback?code=c&state=s"),
        ),
        (
            "OAuth link confirm",
            json(
                "POST",
                "/authentication/oauth/link/confirm",
                serde_json::json!({ "challenge_id": id, "password": "a password" }),
            ),
        ),
        (
            "2FA verify",
            json(
                "POST",
                "/authentication/2fa/verify",
                serde_json::json!({ "challenge_id": id, "code": "123456" }),
            ),
        ),
        (
            "2FA enrolment start",
            json(
                "POST",
                "/authentication/2fa/setup/start",
                serde_json::json!({ "username": "someone", "password": "a password" }),
            ),
        ),
        (
            "2FA enrolment confirm",
            json(
                "POST",
                "/authentication/2fa/setup/confirm",
                serde_json::json!({ "username": "someone", "password": "a password", "code": "123456" }),
            ),
        ),
        (
            "first-run setup status",
            get("/authentication/setup/status"),
        ),
        (
            "first-run setup step",
            json(
                "POST",
                "/authentication/setup/basic",
                serde_json::json!({
                    "admin_code": "code",
                    "username": "admin",
                    "email": "admin@example.com",
                    "password": "a long enough password",
                    "operator_acknowledgement": { "terms_version_id": "v1" },
                }),
            ),
        ),
        (
            "register",
            json(
                "POST",
                "/authentication/register",
                serde_json::json!({
                    "username": "someone",
                    "email": "someone@example.com",
                    "password": "a long enough password",
                }),
            ),
        ),
    ]
}

#[tokio::test]
async fn every_sign_in_path_answers_db_unavailable_while_the_pool_is_exhausted() {
    let state = exhausted_state();
    let held = state.pg.acquire().await.expect("the one connection");
    let app = crate::auth::router()
        .with_state(state.clone())
        .layer(tower_cookies::CookieManagerLayer::new());

    let mut wrong = Vec::new();
    for (name, request) in sign_in_paths() {
        let started = Instant::now();
        // On a task of its own, so a panic is reported for this path and
        // the rest still run.
        let answered = tokio::spawn(app.clone().oneshot(request)).await;
        let took = started.elapsed();
        let response = match answered {
            Ok(Ok(response)) => response,
            Ok(Err(never)) => match never {},
            Err(join) => {
                wrong.push(format!("{name}: panicked ({join})"));
                continue;
            }
        };
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        let text = String::from_utf8_lossy(&body);
        if status != StatusCode::SERVICE_UNAVAILABLE || !text.contains("db_unavailable") {
            wrong.push(format!("{name}: {status} {text}"));
        }
        if took > Duration::from_secs(2) {
            wrong.push(format!("{name}: took {took:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "paths that did not answer 503 db_unavailable:\n{}",
        wrong.join("\n")
    );

    drop(held);
    // Released: sign-in works again (wrong credentials, but answered).
    let answered = app
        .oneshot(json(
            "POST",
            "/authentication/login",
            serde_json::json!({ "identifier": "nobody-here", "password": "a password" }),
        ))
        .await
        .expect("infallible");
    assert_eq!(answered.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_db_unavailable_answer_says_when_to_retry() {
    let state = exhausted_state();
    let _held = state.pg.acquire().await.expect("the one connection");
    let app = crate::auth::router()
        .with_state(state.clone())
        .layer(tower_cookies::CookieManagerLayer::new());
    let response = app
        .oneshot(json(
            "POST",
            "/authentication/login",
            serde_json::json!({ "identifier": "someone", "password": "a password" }),
        ))
        .await
        .expect("infallible");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response
            .headers()
            .get("retry-after")
            .map(|v| v.to_str().unwrap()),
        Some("1")
    );
}
