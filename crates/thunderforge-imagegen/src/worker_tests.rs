//! The worker loop against a fake server: an axum router answering the
//! worker routes the way a scenario needs.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes as Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use mbr_imagegen::GeneratorInfo;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::*;

/// A generator for these tests: fixed bytes after a delay, or an error.
#[derive(Default)]
struct TestGenerator {
    delay: Duration,
    fail: Option<GenerateError>,
    given: Arc<Mutex<Vec<GenerateRequest>>>,
}

impl ImageGenerator for TestGenerator {
    fn describe(&self) -> GeneratorInfo {
        GeneratorInfo {
            adapter: "test",
            model_label: "Test model".into(),
            workflow_fingerprint: Some("sha256:00".into()),
        }
    }
    async fn health(&self) -> Result<(), GenerateError> {
        Ok(())
    }
    async fn generate(
        &self,
        req: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError> {
        self.given.lock().unwrap().push(req.clone());
        tokio::select! {
            () = cancel.cancelled() => return Err(GenerateError::Cancelled),
            () = tokio::time::sleep(self.delay) => {}
        }
        if let Some(e) = &self.fail {
            return Err(e.clone());
        }
        Ok(GeneratedImage {
            bytes: bytes::Bytes::from_static(b"\x89PNGfake"),
            content_type: "image/png".into(),
            seed_used: Some(req.seed.unwrap_or(99)),
        })
    }
}

#[derive(Default)]
struct Fake {
    /// What each claim answers, in order; empty means 401.
    claims: VecDeque<Option<serde_json::Value>>,
    hello_status: Option<StatusCode>,
    cancel_on_beat: bool,
    events: Vec<String>,
    upload: Option<(String, Option<String>, Vec<u8>)>,
    hello_body: Option<serde_json::Value>,
    /// What each reference position answers; any other is a 404.
    references: Vec<(u32, &'static [u8])>,
}

type Shared = Arc<Mutex<Fake>>;

fn authorized(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer tfai_test")
}

async fn hello(
    State(s): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let mut fake = s.lock().unwrap();
    fake.events.push("hello".into());
    fake.hello_body = Some(body);
    if !authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(status) = fake.hello_status.take() {
        return (
            status,
            Json(json!({"code": "FEATURE_OFF", "message": "off"})),
        )
            .into_response();
    }
    Json(json!({"heartbeatSeconds": 1, "claimWaitSeconds": 1, "keyName": "desktop"}))
        .into_response()
}

async fn claim(State(s): State<Shared>) -> Response {
    let mut fake = s.lock().unwrap();
    fake.events.push("claim".into());
    match fake.claims.pop_front() {
        Some(Some(job)) => Json(json!({ "job": job })).into_response(),
        Some(None) => StatusCode::NO_CONTENT.into_response(),
        None => (
            StatusCode::UNAUTHORIZED,
            Json(json!({"code": "KEY_UNKNOWN"})),
        )
            .into_response(),
    }
}

async fn progress(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(body): Json<Progress>,
) -> Response {
    let mut fake = s.lock().unwrap();
    fake.events.push(format!("progress {id} {}", body.stage));
    Json(json!({"cancel": fake.cancel_on_beat})).into_response()
}

async fn fail(State(s): State<Shared>, Path(id): Path<String>, Json(body): Json<Fail>) -> Response {
    s.lock()
        .unwrap()
        .events
        .push(format!("fail {id} {}", body.code));
    StatusCode::NO_CONTENT.into_response()
}

async fn reference(
    State(s): State<Shared>,
    Path((id, position)): Path<(String, u32)>,
    headers: HeaderMap,
) -> Response {
    let mut fake = s.lock().unwrap();
    fake.events.push(format!("reference {id} {position}"));
    if !authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match fake.references.iter().find(|(p, _)| *p == position) {
        Some((_, bytes)) => ([("content-type", "image/png")], *bytes).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"code": "JOB_UNKNOWN"}))).into_response(),
    }
}

async fn upload(
    State(s): State<Shared>,
    Path(ticket): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let mut fake = s.lock().unwrap();
    fake.events.push("upload".into());
    let seed = headers
        .get(protocol::SEED_USED_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    fake.upload = Some((ticket, seed, body.to_vec()));
    (StatusCode::CREATED, Json(json!({"kind": "generation"}))).into_response()
}

async fn serve(fake: Fake) -> (Url, Shared) {
    let shared: Shared = Arc::new(Mutex::new(fake));
    let app = Router::new()
        .route("/api/local-ai/hello", post(hello))
        .route("/api/local-ai/claim", post(claim))
        .route("/api/local-ai/jobs/{id}/progress", post(progress))
        .route("/api/local-ai/jobs/{id}/fail", post(fail))
        .route(
            "/api/local-ai/jobs/{id}/references/{position}",
            get(reference),
        )
        .route("/api/image-uploads/{ticket}", put(upload))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Url::parse(&format!("http://{addr}/")).unwrap(), shared)
}

fn job(id: &str) -> serde_json::Value {
    json!({
        "kind": "image_generation",
        "id": id,
        "prompt": "a crowned stag",
        "negativePrompt": "",
        "width": 832,
        "height": 1216,
        "seed": 7,
        "deadline": "2099-01-01T00:00:00Z",
        "upload": {"url": "/api/image-uploads/secret-ticket", "expiresAt": "2099-01-01T00:00:00Z", "maxBytes": 1000000}
    })
}

/// [`job`], painted from the references at these positions.
fn job_with_references(id: &str, positions: &[u32]) -> serde_json::Value {
    let mut job = job(id);
    job["references"] = positions
        .iter()
        .map(|p| {
            let path = protocol::reference_path(id.parse().unwrap(), *p);
            json!({"position": p, "path": path})
        })
        .collect();
    job
}

const JOB: &str = "00000000-0000-0000-0000-000000000001";

fn config(server: Url) -> WorkerConfig {
    let mut c = WorkerConfig::new(server, "tfai_test");
    c.feature_off_retry = Duration::from_millis(20);
    c.backoff_min = Duration::from_millis(10);
    c.backoff_max = Duration::from_millis(40);
    c.negative_prompt = Some(NegativePromptSupport::Ignored);
    c.references = Some(ReferenceSupport::Supported);
    c
}

async fn run_until_stopped(config: WorkerConfig, generator: TestGenerator) -> Stopped {
    tokio::time::timeout(
        Duration::from_secs(10),
        run(
            config,
            DynImageGenerator::new(generator),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("the worker stops on its own")
}

#[tokio::test]
async fn hello_claim_generate_upload_then_stop_on_401() {
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([None, Some(job(JOB))]),
        ..Fake::default()
    })
    .await;
    let stopped = run_until_stopped(
        config(url),
        TestGenerator {
            delay: Duration::from_millis(50),
            fail: None,
            ..TestGenerator::default()
        },
    )
    .await;
    assert_eq!(stopped, Stopped::KeyRefused);
    let fake = shared.lock().unwrap();
    let (ticket, seed, bytes) = fake.upload.clone().expect("the picture was uploaded");
    assert_eq!(ticket, "secret-ticket");
    assert_eq!(seed.as_deref(), Some("7"));
    assert_eq!(bytes, b"\x89PNGfake");
    assert!(fake.events.iter().any(|e| e.ends_with("sampling")));
    assert!(fake.events.iter().any(|e| e.ends_with("uploading")));
    let hello = fake.hello_body.clone().unwrap();
    assert_eq!(hello["modelLabel"], "Test model");
    assert_eq!(hello["capabilities"], json!(["image_generation"]));
    assert_eq!(hello["negativePrompt"], "ignored");
    assert_eq!(hello["references"], "supported");
    assert!(!fake.events.iter().any(|e| e.starts_with("reference")));
}

#[tokio::test]
async fn references_are_fetched_in_order_and_painted_from() {
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([Some(job_with_references(JOB, &[1, 2])), None, None]),
        references: vec![(2, b"the hall"), (1, b"the knight")],
        ..Fake::default()
    })
    .await;
    let generator = TestGenerator::default();
    let given = generator.given.clone();
    run_until_stopped(config(url), generator).await;
    let given = given.lock().unwrap();
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].references, ["the knight", "the hall"]);
    assert_eq!(given[0].seed, Some(7));
    assert!(shared.lock().unwrap().upload.is_some());
}

/// SC-005: never painted without them.
#[tokio::test]
async fn a_job_missing_one_reference_fails_and_nothing_is_painted() {
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([Some(job_with_references(JOB, &[1, 2])), None, None]),
        references: vec![(1, b"the knight")],
        ..Fake::default()
    })
    .await;
    let generator = TestGenerator::default();
    let given = generator.given.clone();
    run_until_stopped(config(url), generator).await;
    assert!(given.lock().unwrap().is_empty(), "nothing was painted");
    let fake = shared.lock().unwrap();
    assert!(
        fake.events
            .contains(&format!("fail {JOB} reference_unavailable")),
        "{:?}",
        fake.events
    );
    assert!(fake.upload.is_none());
}

/// The key never leaves for another host, whatever the claim says.
#[tokio::test]
async fn a_reference_on_another_server_is_not_asked_for() {
    let (elsewhere, other) = serve(Fake {
        references: vec![(1, b"the knight")],
        ..Fake::default()
    })
    .await;
    let mut job = job_with_references(JOB, &[1]);
    let path = protocol::reference_path(JOB.parse().unwrap(), 1);
    job["references"][0]["path"] = json!(elsewhere.join(&path).unwrap().as_str());
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([Some(job), None, None]),
        ..Fake::default()
    })
    .await;
    run_until_stopped(config(url), TestGenerator::default()).await;
    assert!(other.lock().unwrap().events.is_empty());
    assert!(
        shared
            .lock()
            .unwrap()
            .events
            .contains(&format!("fail {JOB} reference_unavailable"))
    );
}

#[tokio::test]
async fn a_cancelling_beat_stops_the_run_and_nothing_is_uploaded() {
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([Some(job(JOB))]),
        cancel_on_beat: true,
        ..Fake::default()
    })
    .await;
    // Slow enough that the claim's 401 cannot come before the cancelled run
    // has been told: the first beat is immediate.
    let stopped = run_until_stopped(
        config(url),
        TestGenerator {
            delay: Duration::from_secs(30),
            fail: None,
            ..TestGenerator::default()
        },
    )
    .await;
    assert_eq!(stopped, Stopped::KeyRefused);
    let fake = shared.lock().unwrap();
    assert!(fake.upload.is_none());
    assert!(!fake.events.iter().any(|e| e.starts_with("fail")));
}

#[tokio::test]
async fn a_generator_failure_is_reported_with_its_code() {
    let (url, shared) = serve(Fake {
        claims: VecDeque::from([Some(job(JOB)), None, None]),
        ..Fake::default()
    })
    .await;
    run_until_stopped(
        config(url),
        TestGenerator {
            delay: Duration::ZERO,
            fail: Some(GenerateError::OutOfMemory),
            ..TestGenerator::default()
        },
    )
    .await;
    let fake = shared.lock().unwrap();
    assert!(
        fake.events.contains(&format!("fail {JOB} out_of_memory")),
        "{:?}",
        fake.events
    );
    assert!(fake.upload.is_none());
}

#[tokio::test]
async fn an_unknown_key_stops_at_hello() {
    let (url, shared) = serve(Fake::default()).await;
    let mut c = config(url);
    c.key = "tfai_wrong".into();
    let stopped = run_until_stopped(
        c,
        TestGenerator {
            delay: Duration::ZERO,
            fail: None,
            ..TestGenerator::default()
        },
    )
    .await;
    assert_eq!(stopped, Stopped::KeyRefused);
    assert_eq!(shared.lock().unwrap().events, vec!["hello"]);
}

#[tokio::test]
async fn feature_off_idles_then_says_hello_again() {
    let (url, shared) = serve(Fake {
        hello_status: Some(StatusCode::SERVICE_UNAVAILABLE),
        ..Fake::default()
    })
    .await;
    run_until_stopped(
        config(url),
        TestGenerator {
            delay: Duration::ZERO,
            fail: None,
            ..TestGenerator::default()
        },
    )
    .await;
    let events = shared.lock().unwrap().events.clone();
    assert_eq!(events[..3], ["hello", "hello", "claim"]);
}

#[tokio::test]
async fn an_unreachable_server_is_retried_until_shutdown() {
    // Nothing listens here.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    drop(listener);
    let shutdown = CancellationToken::new();
    let handle = tokio::spawn(run(
        config(url),
        DynImageGenerator::new(TestGenerator {
            delay: Duration::ZERO,
            fail: None,
            ..TestGenerator::default()
        }),
        shutdown.clone(),
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!handle.is_finished(), "it keeps retrying");
    shutdown.cancel();
    assert_eq!(handle.await.unwrap(), Stopped::Shutdown);
}

#[test]
fn backoff_doubles_to_its_cap() {
    let mut b = Backoff::new(Duration::from_secs(1), Duration::from_secs(30));
    let waits: Vec<u64> = (0..7).map(|_| b.next().as_secs()).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
    b.reset();
    assert_eq!(b.next().as_secs(), 1);
}

#[test]
fn a_config_never_prints_its_key() {
    let config = WorkerConfig::new(
        Url::parse("https://vtt.example/").unwrap(),
        "tfai_secret_never_shown",
    );
    let shown = format!("{config:?}");
    assert!(!shown.contains("tfai_secret_never_shown"), "{shown}");
    assert!(shown.contains("[redacted]"));
}
