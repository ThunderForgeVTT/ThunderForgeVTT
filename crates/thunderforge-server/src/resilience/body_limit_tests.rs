//! Spec 127 T030: body caps per route class, through the real layer
//! stack: 1 MiB for ordinary routes and GraphQL JSON, 50 MiB for uploads
//! and GraphQL multipart, a declared or streamed body over the cap refused
//! before anything parses it.

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Multipart;
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use tower::ServiceExt as _;

use super::test_schema::{TestSchema, schema};
use super::{Limits, RouteClasses, assemble, graphql_request};

const MIB: usize = 1024 * 1024;

async fn graphql(
    Extension(schema): Extension<TestSchema>,
    request: axum::extract::Request,
) -> Response {
    match graphql_request(request).await {
        Ok(batch) => Json(schema.execute_batch(batch).await).into_response(),
        Err(refused) => refused,
    }
}

async fn login(Json(_): Json<serde_json::Value>) -> &'static str {
    "ok"
}

async fn upload(mut multipart: Multipart) -> String {
    let mut bytes = 0usize;
    while let Ok(Some(field)) = multipart.next_field().await {
        bytes += field.bytes().await.map(|b| b.len()).unwrap_or(0);
    }
    bytes.to_string()
}

fn app() -> Router {
    assemble(
        RouteClasses {
            probe: Router::new(),
            ordinary: Router::new()
                .route("/api/graphql/public", post(graphql))
                .route("/api/authentication/login", post(login)),
            upload: Router::new().route("/api/graphql", post(graphql)).route(
                "/api/map-import",
                post(upload).layer(axum::extract::DefaultBodyLimit::max(
                    super::MAX_UPLOAD_BYTES,
                )),
            ),
            long_lived: Router::new(),
        },
        &Limits::default(),
    )
    .layer(Extension(schema()))
}

fn json_of(size: usize) -> Vec<u8> {
    serde_json::json!({ "query": "{ ok }", "variables": { "pad": "x".repeat(size) } })
        .to_string()
        .into_bytes()
}

fn post_json(uri: &str, body: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .header("content-length", body.len())
        .body(Body::from(body))
        .expect("request")
}

const BOUNDARY: &str = "spec127boundary";

/// A GraphQL multipart request with `files` files of `each` bytes.
fn graphql_multipart(files: usize, each: usize) -> Vec<u8> {
    let vars: serde_json::Map<String, serde_json::Value> = (0..files)
        .map(|i| (format!("f{i}"), serde_json::Value::Null))
        .collect();
    let map: serde_json::Map<String, serde_json::Value> = (0..files)
        .map(|i| {
            (
                i.to_string(),
                serde_json::json!([format!("variables.f{i}")]),
            )
        })
        .collect();
    let mut out = Vec::new();
    let mut part = |name: &str, filename: Option<&str>, body: &[u8]| {
        out.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        match filename {
            Some(f) => out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
            ),
            None => out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        out.extend_from_slice(body);
        out.extend_from_slice(b"\r\n");
    };
    part(
        "operations",
        None,
        serde_json::json!({ "query": "{ ok }", "variables": vars })
            .to_string()
            .as_bytes(),
    );
    part(
        "map",
        None,
        serde_json::Value::Object(map).to_string().as_bytes(),
    );
    let blob = vec![b'a'; each];
    for i in 0..files {
        part(&i.to_string(), Some("f.bin"), &blob);
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

fn post_multipart(uri: &str, body: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(
            "content-type",
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .header("content-length", body.len())
        .body(Body::from(body))
        .expect("request")
}

async fn send(request: Request<Body>) -> (StatusCode, serde_json::Value) {
    let response = app().oneshot(request).await.expect("infallible");
    let status = response.status();
    let body = to_bytes(response.into_body(), 4 * MIB).await.expect("body");
    (
        status,
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    )
}

fn is_body_size(status: StatusCode, body: &serde_json::Value) -> bool {
    status == StatusCode::PAYLOAD_TOO_LARGE && body["error"] == "body_size"
}

#[tokio::test]
async fn graphql_json_over_one_mib_is_refused_on_both_endpoints() {
    for uri in ["/api/graphql", "/api/graphql/public"] {
        let (status, body) = send(post_json(uri, json_of(2 * MIB))).await;
        assert!(is_body_size(status, &body), "{uri}: {status} {body}");
        assert_eq!(body["limit"], 1_048_576);
        let (status, _) = send(post_json(uri, json_of(1024))).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn a_chunked_body_without_a_length_is_refused_too() {
    let chunks: Vec<Result<Bytes, std::convert::Infallible>> = json_of(2 * MIB)
        .chunks(64 * 1024)
        .map(|c| Ok(Bytes::copy_from_slice(c)))
        .collect();
    let request = Request::builder()
        .method("POST")
        .uri("/api/graphql")
        .header("content-type", "application/json")
        .body(Body::from_stream(futures_util::stream::iter(chunks)))
        .expect("request");
    let (status, body) = send(request).await;
    assert!(is_body_size(status, &body), "{status} {body}");
}

#[tokio::test]
async fn graphql_multipart_takes_uploads_up_to_fifty_mib_and_eight_files() {
    let (status, body) = send(post_multipart(
        "/api/graphql",
        graphql_multipart(1, 40 * MIB),
    ))
    .await;
    assert_eq!(status, StatusCode::OK, "40 MiB is accepted: {body}");
    let (status, body) = send(post_multipart(
        "/api/graphql",
        graphql_multipart(1, 60 * MIB),
    ))
    .await;
    assert!(is_body_size(status, &body), "60 MiB: {status} {body}");
    let (status, _) = send(post_multipart("/api/graphql", graphql_multipart(9, 16))).await;
    assert!(status.is_client_error(), "nine files are refused: {status}");
    let (status, _) = send(post_multipart("/api/graphql", graphql_multipart(8, 16))).await;
    assert_eq!(status, StatusCode::OK, "eight are fine");
}

#[tokio::test]
async fn an_ordinary_route_refuses_two_mib() {
    let (status, body) = send(post_json("/api/authentication/login", json_of(2 * MIB))).await;
    assert!(is_body_size(status, &body), "{status} {body}");
    let (status, _) = send(post_json("/api/authentication/login", json_of(16))).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn an_upload_route_takes_forty_mib() {
    let response = app()
        .oneshot(post_multipart(
            "/api/map-import",
            graphql_multipart(1, 40 * MIB),
        ))
        .await
        .expect("infallible");
    assert_eq!(response.status(), StatusCode::OK);
}
