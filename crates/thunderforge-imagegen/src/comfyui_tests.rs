//! The ComfyUI adapter against a fake ComfyUI.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::workflow::Workflow;

const FLOW: &str = r#"{
  "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "$prompt"}},
  "3": {"class_type": "KSampler", "inputs": {"seed": "$seed"}},
  "9": {"class_type": "SaveImage", "inputs": {}}
}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Ok,
    NodeErrors,
    ErrorStatus,
    OutOfMemory,
    /// Never finishes; reports itself running or queued.
    Running,
    Queued,
    NotAnImage,
    Huge,
}

struct Fake {
    script: Script,
    submitted: Option<Value>,
    calls: Vec<String>,
}

type Shared = Arc<Mutex<Fake>>;

async fn system_stats() -> Json<Value> {
    Json(json!({"system": {}}))
}

async fn prompt(State(s): State<Shared>, Json(body): Json<Value>) -> Response {
    let mut fake = s.lock().unwrap();
    fake.calls.push("prompt".into());
    fake.submitted = Some(body);
    if fake.script == Script::NodeErrors {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": {"message": "Prompt outputs failed validation"}, "node_errors": {"4": {}}})),
        )
            .into_response();
    }
    Json(json!({"prompt_id": "p1", "number": 1, "node_errors": {}})).into_response()
}

async fn history(State(s): State<Shared>, Path(id): Path<String>) -> Json<Value> {
    let fake = s.lock().unwrap();
    let error = |message: &str| {
        json!({ id.clone(): {"outputs": {}, "status": {"status_str": "error", "completed": false,
            "messages": [["execution_start", {}], ["execution_error", {"exception_message": message}]]}}})
    };
    Json(match fake.script {
        Script::ErrorStatus => error("Error while deserializing header"),
        Script::OutOfMemory => {
            error("Allocation on device 0 would exceed allowed memory. (out of memory)")
        }
        Script::Running | Script::Queued => json!({}),
        _ => {
            json!({ id.clone(): {"outputs": {"9": {"images": [{"filename": "tf_0001.png", "subfolder": "", "type": "output"}]}},
            "status": {"status_str": "success", "completed": true}}})
        }
    })
}

async fn view(
    State(s): State<Shared>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let fake = s.lock().unwrap();
    assert_eq!(q.get("filename").map(String::as_str), Some("tf_0001.png"));
    match fake.script {
        Script::NotAnImage => ([(header::CONTENT_TYPE, "text/html")], "<html>").into_response(),
        Script::Huge => ([(header::CONTENT_TYPE, "image/png")], vec![0u8; 4096]).into_response(),
        _ => (
            [(header::CONTENT_TYPE, "image/png")],
            b"\x89PNGfake".to_vec(),
        )
            .into_response(),
    }
}

async fn queue_get(State(s): State<Shared>) -> Json<Value> {
    let fake = s.lock().unwrap();
    Json(match fake.script {
        Script::Running => {
            json!({"queue_running": [[1, "p1", {}, {}, []]], "queue_pending": [[2, "theirs", {}, {}, []]]})
        }
        Script::Queued => {
            json!({"queue_running": [[0, "theirs", {}, {}, []]], "queue_pending": [[1, "p1", {}, {}, []]]})
        }
        _ => json!({"queue_running": [], "queue_pending": []}),
    })
}

async fn queue_post(State(s): State<Shared>, Json(body): Json<Value>) -> StatusCode {
    s.lock().unwrap().calls.push(format!("queue {body}"));
    StatusCode::OK
}

async fn interrupt(State(s): State<Shared>) -> StatusCode {
    s.lock().unwrap().calls.push("interrupt".into());
    StatusCode::OK
}

async fn serve(script: Script) -> (ComfyUi, Shared) {
    let shared = Arc::new(Mutex::new(Fake {
        script,
        submitted: None,
        calls: Vec::new(),
    }));
    let app = Router::new()
        .route("/system_stats", get(system_stats))
        .route("/prompt", post(prompt))
        .route("/history/{id}", get(history))
        .route("/view", get(view))
        .route("/queue", get(queue_get).post(queue_post))
        .route("/interrupt", post(interrupt))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let base = Url::parse(&format!("http://{addr}/")).unwrap();
    let workflow = Workflow::load(FLOW.as_bytes(), None).unwrap();
    let comfy = ComfyUi::new(base, workflow, "FLUX.1 [schnell] fp8")
        .with_poll(Duration::from_millis(5), Duration::from_millis(10));
    (comfy, shared)
}

fn req() -> GenerateRequest {
    GenerateRequest {
        prompt: "a crowned stag".into(),
        negative_prompt: String::new(),
        width: 1024,
        height: 1024,
        seed: Some(5),
        run_label: "job-1".into(),
        max_bytes: 1024,
    }
}

#[tokio::test]
async fn generates_through_prompt_history_and_view() {
    let (comfy, shared) = serve(Script::Ok).await;
    comfy.health().await.unwrap();
    let image = comfy
        .generate(req(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(&image.bytes[..], b"\x89PNGfake");
    assert_eq!(image.content_type, "image/png");
    assert_eq!(image.seed_used, Some(5));
    let submitted = shared.lock().unwrap().submitted.clone().unwrap();
    assert_eq!(submitted["client_id"], "job-1");
    assert_eq!(submitted["prompt"]["6"]["inputs"]["text"], "a crowned stag");
    assert_eq!(submitted["prompt"]["3"]["inputs"]["seed"], 5);
    assert!(
        comfy
            .describe()
            .workflow_fingerprint
            .unwrap()
            .starts_with("sha256:")
    );
}

#[tokio::test]
async fn refusals_and_failures_map_to_their_errors() {
    let (comfy, _) = serve(Script::NodeErrors).await;
    let e = comfy
        .generate(req(), CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(&e, GenerateError::Refused(m) if m.contains("nodes 4")),
        "{e:?}"
    );

    let (comfy, _) = serve(Script::ErrorStatus).await;
    let e = comfy
        .generate(req(), CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(&e, GenerateError::Refused(m) if m.contains("deserializing")),
        "{e:?}"
    );

    let (comfy, _) = serve(Script::OutOfMemory).await;
    assert_eq!(
        comfy.generate(req(), CancellationToken::new()).await,
        Err(GenerateError::OutOfMemory)
    );

    let (comfy, _) = serve(Script::NotAnImage).await;
    assert!(matches!(
        comfy.generate(req(), CancellationToken::new()).await,
        Err(GenerateError::BadOutput(_))
    ));

    let (comfy, _) = serve(Script::Huge).await;
    assert!(matches!(
        comfy.generate(req(), CancellationToken::new()).await,
        Err(GenerateError::BadOutput(_))
    ));
}

#[tokio::test]
async fn a_dead_comfyui_is_unreachable_and_says_no_address() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    drop(listener);
    let comfy = ComfyUi::new(base, Workflow::load(FLOW.as_bytes(), None).unwrap(), "x");
    assert_eq!(comfy.health().await, Err(GenerateError::Unreachable));
    let e = comfy
        .generate(req(), CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(e, GenerateError::Unreachable);
    assert!(!e.to_string().contains("127.0.0.1"));
}

async fn cancel_after_a_moment(comfy: &ComfyUi) -> Result<GeneratedImage, GenerateError> {
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop.cancel();
    });
    comfy.generate(req(), cancel).await
}

#[tokio::test]
async fn cancel_interrupts_only_its_own_running_prompt() {
    let (comfy, shared) = serve(Script::Running).await;
    assert_eq!(
        cancel_after_a_moment(&comfy).await,
        Err(GenerateError::Cancelled)
    );
    let calls = shared.lock().unwrap().calls.clone();
    assert!(calls.contains(&"interrupt".to_owned()), "{calls:?}");
    assert!(!calls.iter().any(|c| c.starts_with("queue")), "{calls:?}");
}

#[tokio::test]
async fn cancel_of_a_queued_prompt_deletes_it_and_interrupts_nothing() {
    let (comfy, shared) = serve(Script::Queued).await;
    assert_eq!(
        cancel_after_a_moment(&comfy).await,
        Err(GenerateError::Cancelled)
    );
    let calls = shared.lock().unwrap().calls.clone();
    assert!(!calls.contains(&"interrupt".to_owned()), "{calls:?}");
    assert!(
        calls.contains(&r#"queue {"delete":["p1"]}"#.to_owned()),
        "{calls:?}"
    );
}

/// Spec 116: the workflow's statement is reported; the worker's setting wins.
#[test]
fn describe_reports_the_workflow_statement_unless_overridden() {
    use crate::protocol::NegativePromptSupport::{Honoured, Ignored};
    let base = Url::parse("http://127.0.0.1:9").unwrap();
    let stated = FLOW.replacen(
        '{',
        r#"{"_thunderforge": {"negativePrompt": "ignored"},"#,
        1,
    );
    let workflow = Workflow::load(stated.as_bytes(), None).unwrap();
    let comfy = ComfyUi::new(base.clone(), workflow.clone(), "x");
    assert_eq!(comfy.describe().negative_prompt, Some(Ignored));
    let kept = ComfyUi::new(base.clone(), workflow.clone(), "x").with_negative_prompt(None);
    assert_eq!(kept.describe().negative_prompt, Some(Ignored));
    let overridden = ComfyUi::new(base.clone(), workflow, "x").with_negative_prompt(Some(Honoured));
    assert_eq!(overridden.describe().negative_prompt, Some(Honoured));
    let silent = ComfyUi::new(base, Workflow::load(FLOW.as_bytes(), None).unwrap(), "x");
    assert_eq!(silent.describe().negative_prompt, None);
}
