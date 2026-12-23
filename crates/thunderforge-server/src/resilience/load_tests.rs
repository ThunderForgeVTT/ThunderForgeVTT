//! Spec 127 T048: the time and load budgets per route class, through the
//! layer assembly the app uses, with test-sized values.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use tokio::sync::Semaphore;
use tower::ServiceExt as _;

use super::{Limits, RouteClasses, assemble};

fn limits() -> Limits {
    Limits {
        max_body: 1024 * 1024,
        request_timeout: Duration::from_millis(200),
        upload_timeout: Duration::from_secs(1),
        max_in_flight: 4,
    }
}

/// `/hold` waits until the test adds a permit to `gate`.
fn app(gate: Arc<Semaphore>) -> Router {
    let hold = move || {
        let gate = gate.clone();
        async move {
            let _permit = gate.acquire().await.expect("open");
            "released"
        }
    };
    let slow = || async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        "slow"
    };
    assemble(
        RouteClasses {
            probe: Router::new()
                .route("/api/healthz", get(|| async { "alive" }))
                .route("/api/readyz", get(|| async { "ready" })),
            ordinary: Router::new()
                .route("/api/hold", get(hold))
                .route("/api/slow", get(slow))
                .route("/api/quick", get(|| async { "quick" })),
            upload: Router::new().route("/api/upload-slow", get(slow)),
            long_lived: Router::new().route("/api/ws", get(slow)),
        },
        &limits(),
    )
}

fn get_req(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request")
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fifth_request_in_flight_is_shed_and_probes_still_answer() {
    let gate = Arc::new(Semaphore::new(0));
    let app = app(gate.clone());

    let held: Vec<_> = (0..4)
        .map(|_| tokio::spawn(app.clone().oneshot(get_req("/api/hold"))))
        .collect();
    // Let the four reach the handler and take their slots.
    tokio::time::sleep(Duration::from_millis(50)).await;

    let started = Instant::now();
    let fifth = app
        .clone()
        .oneshot(get_req("/api/quick"))
        .await
        .expect("infallible");
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(fifth.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        fifth
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );
    assert_eq!(body_json(fifth).await["error"], "busy");

    for probe in ["/api/healthz", "/api/readyz"] {
        let answer = app
            .clone()
            .oneshot(get_req(probe))
            .await
            .expect("infallible");
        assert_eq!(answer.status(), StatusCode::OK, "{probe} while saturated");
    }

    gate.add_permits(4);
    for h in held {
        let response = h.await.expect("joined").expect("infallible");
        assert_eq!(response.status(), StatusCode::OK);
    }
    let after = app
        .oneshot(get_req("/api/quick"))
        .await
        .expect("infallible");
    assert_eq!(after.status(), StatusCode::OK, "slots come back");
}

#[tokio::test]
async fn a_slow_ordinary_request_times_out_and_an_upload_does_not() {
    let app = app(Arc::new(Semaphore::new(0)));

    let ordinary = app
        .clone()
        .oneshot(get_req("/api/slow"))
        .await
        .expect("infallible");
    assert_eq!(ordinary.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body_json(ordinary).await["error"], "timeout");

    let upload = app
        .clone()
        .oneshot(get_req("/api/upload-slow"))
        .await
        .expect("infallible");
    assert_eq!(upload.status(), StatusCode::OK, "the upload class has 1 s");

    let socket = app.oneshot(get_req("/api/ws")).await.expect("infallible");
    assert_eq!(
        socket.status(),
        StatusCode::OK,
        "long-lived routes have no time budget"
    );
}

#[test]
fn the_defaults_are_the_contract() {
    let d = Limits::from_lookup(|_| None);
    assert_eq!(d.max_body, 1024 * 1024);
    assert_eq!(d.request_timeout, Duration::from_secs(30));
    assert_eq!(d.upload_timeout, Duration::from_secs(300));
    assert_eq!(d.max_in_flight, 256);
}
