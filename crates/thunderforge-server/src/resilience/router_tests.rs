//! Spec 127 T011: a panic in one request answers 500 for that request
//! alone, counted by the surface whose layer contained it.

use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Extension, Router};
use tower::ServiceExt as _;

use super::panic::{Surface, install_hook, panic_count};
use super::test_schema::{TestSchema, schema};

fn get_req(path: &str) -> Request<Body> {
    Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request")
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1 << 16).await.expect("body");
    serde_json::from_slice(&bytes).expect("json")
}

async fn boom() -> &'static str {
    panic!("handler blew up")
}

async fn slow_ok() -> &'static str {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    "ok"
}

#[tokio::test]
async fn a_panicking_handler_answers_500_while_a_concurrent_request_answers_200() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    let app = super::layers(
        Router::new()
            .route("/boom", get(boom))
            .route("/ok", get(slow_ok)),
    );
    let before = panic_count(Surface::Http);
    let (boomed, ok) = tokio::join!(
        app.clone().oneshot(get_req("/boom")),
        app.clone().oneshot(get_req("/ok")),
    );
    let boomed = boomed.expect("infallible");
    assert_eq!(boomed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body_json(boomed).await,
        serde_json::json!({"error": "internal_error"})
    );
    assert_eq!(ok.expect("infallible").status(), StatusCode::OK);
    assert_eq!(panic_count(Surface::Http), before + 1);
    // And the next request is served.
    let again = app.oneshot(get_req("/ok")).await.expect("infallible");
    assert_eq!(again.status(), StatusCode::OK);
}

async fn graphql(Extension(schema): Extension<TestSchema>, req: GraphQLRequest) -> GraphQLResponse {
    schema.execute(req.into_inner()).await.into()
}

fn graphql_post(query: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/graphql")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "query": query }).to_string(),
        ))
        .expect("request")
}

#[tokio::test]
async fn a_panicking_resolver_is_counted_as_graphql() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    let app = super::layers(
        Router::new()
            .route("/graphql", post(graphql))
            .route_layer(super::graphql_layer())
            .layer(Extension(schema())),
    );
    let before = panic_count(Surface::Graphql);
    let http_before = panic_count(Surface::Http);
    let boomed = app
        .clone()
        .oneshot(graphql_post("{ boom }"))
        .await
        .expect("infallible");
    assert_eq!(boomed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(panic_count(Surface::Graphql), before + 1);
    assert_eq!(
        panic_count(Surface::Http),
        http_before,
        "counted once, innermost"
    );
    let ok = app
        .oneshot(graphql_post("{ ok }"))
        .await
        .expect("infallible");
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(body_json(ok).await["data"]["ok"], 1);
}

#[tokio::test]
async fn a_panic_under_the_mcp_router_is_counted_as_mcp() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    let mcp = Router::new()
        .route("/mcp", post(boom))
        .layer(super::mcp_layer());
    let app = super::layers(Router::new().route("/ok", get(slow_ok)).merge(mcp));
    let before = panic_count(Surface::Mcp);
    let boomed = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("infallible");
    assert_eq!(boomed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(panic_count(Surface::Mcp), before + 1);
    let ok = app.oneshot(get_req("/ok")).await.expect("infallible");
    assert_eq!(ok.status(), StatusCode::OK);
}
