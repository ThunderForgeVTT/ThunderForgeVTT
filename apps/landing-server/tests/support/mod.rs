//! A stand-in GitHub on loopback, which answers as it is told and records what
//! it receives, and the server under test in front of it.
#![allow(dead_code, reason = "each test file uses a part")]

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use tempfile::TempDir;
use thunderforge_landing_server::access_log::AccessLog;
use thunderforge_landing_server::config::{GithubLogin, Secret};
use thunderforge_landing_server::github::Github;
use thunderforge_landing_server::metrics::{self, Metrics};
use thunderforge_landing_server::resilience::Limits;
use thunderforge_landing_server::{AppState, app};
use thunderforge_site::browser_telemetry;
use tower::ServiceExt as _;

pub const REPOSITORY: &str = "/repos/ThunderForgeVTT/ThunderForgeVTT";
pub const INSTALLATION: &str = "/repos/ThunderForgeVTT/ThunderForgeVTT/installation";
pub const TOKENS: &str = "/app/installations/42/access_tokens";
pub const APP_TOKEN: &str = "ghs_a-token-of-the-app";
/// What a refusal says, which no visitor and no log may see.
pub const REFUSAL: &str = "the-words-of-a-refusal";

const PRIVATE_KEY: &[u8] = include_bytes!(
    "../../../../crates/thunderforge-repo-host/tests/fixtures/throwaway-test-app-key.pem"
);
pub const PUBLIC_KEY: &[u8] = include_bytes!(
    "../../../../crates/thunderforge-repo-host/tests/fixtures/throwaway-test-app-key.pub.pem"
);

#[derive(Clone, Debug)]
pub enum Says {
    Json(String),
    Status(u16),
    Redirect(String),
    /// Never answers.
    Stalls,
    /// Promises a body and breaks off.
    BreaksOff,
}

#[derive(Clone, Debug)]
pub struct Received {
    pub method: Method,
    /// With the query.
    pub address: String,
    pub headers: HeaderMap,
    pub body: String,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|v| v.to_str().unwrap())
    }
}

#[derive(Clone, Default)]
struct Shared {
    says: Arc<Mutex<HashMap<String, Says>>>,
    received: Arc<Mutex<Vec<Received>>>,
}

pub struct FakeGithub {
    pub api: url::Url,
    shared: Shared,
}

impl FakeGithub {
    /// Answers everything the window asks, and signs the App in.
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let github = Self {
            api: api.parse().unwrap(),
            shared: Shared::default(),
        };
        github.says(REPOSITORY, Says::Json(r#"{"stargazers_count":7}"#.into()));
        github.says(
            &format!("{REPOSITORY}/contributors"),
            Says::Json(r#"["someone"]"#.into()),
        );
        github.says(
            &format!("{REPOSITORY}/stargazers"),
            Says::Json(r#"["a star"]"#.into()),
        );
        github.says(INSTALLATION, Says::Json(r#"{"id":42}"#.into()));
        github.says(
            TOKENS,
            Says::Json(format!(
                r#"{{"token":"{APP_TOKEN}","expires_at":"2099-01-01T00:00:00Z"}}"#
            )),
        );
        let app = Router::new()
            .fallback(answer)
            .with_state(github.shared.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        github
    }

    /// `path` without its query.
    pub fn says(&self, path: &str, says: Says) {
        self.shared
            .says
            .lock()
            .unwrap()
            .insert(path.to_string(), says);
    }

    pub fn says_everywhere(&self, says: &Says) {
        for value in self.shared.says.lock().unwrap().values_mut() {
            *value = says.clone();
        }
    }

    pub fn received(&self) -> Vec<Received> {
        self.shared.received.lock().unwrap().clone()
    }

    pub fn addresses(&self) -> Vec<String> {
        self.received().into_iter().map(|r| r.address).collect()
    }
}

async fn answer(
    State(shared): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    shared.received.lock().unwrap().push(Received {
        method,
        address: uri.to_string(),
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    });
    let says = shared.says.lock().unwrap().get(uri.path()).cloned();
    let mut response = match says.unwrap_or(Says::Status(404)) {
        Says::Json(json) => {
            ([("content-type", "application/json; charset=utf-8")], json).into_response()
        }
        Says::Status(status) => (StatusCode::from_u16(status).unwrap(), REFUSAL).into_response(),
        Says::Redirect(to) => (StatusCode::FOUND, [("location", to)]).into_response(),
        Says::Stalls => std::future::pending().await,
        Says::BreaksOff => {
            let part = futures_util::stream::iter([
                Ok(Bytes::from_static(b"{\"half\":")),
                Err(std::io::Error::other("on purpose")),
            ]);
            Body::from_stream(part).into_response()
        }
    };
    // What GitHub adds and nobody else needs.
    for (name, value) in [
        ("set-cookie", "a=cookie"),
        ("x-ratelimit-remaining", "1"),
        ("x-oauth-scopes", "repo"),
        ("access-control-allow-origin", "*"),
        ("link", "<next>"),
        ("cache-control", "private, max-age=60"),
    ] {
        response.headers_mut().insert(name, value.parse().unwrap());
    }
    response
}

pub fn app_login() -> GithubLogin {
    app_login_with(&BASE64_STANDARD.encode(PRIVATE_KEY))
}

pub fn app_login_with(private_key_base64: &str) -> GithubLogin {
    GithubLogin::App {
        client_id: "a-client-id".into(),
        private_key_base64: Secret::new(private_key_base64),
    }
}

pub struct Answer {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|v| v.to_str().unwrap())
    }
}

/// Keeps what is written to it. Clones share it.
#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

/// The whole server, in front of a stand-in GitHub.
pub struct Homepage {
    pub app: Router,
    pub state: AppState,
    /// The access log.
    pub log: Log,
    folder: TempDir,
}

impl Homepage {
    pub fn new(api: &url::Url, login: GithubLogin) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let log = Log::default();
        let metrics = Metrics::new().unwrap();
        let state = AppState {
            static_dir: folder.path().to_path_buf(),
            telemetry: browser_telemetry::read(|_| None, "production").0,
            limits: Limits::default(),
            github: Github::start(api, login, &metrics).unwrap(),
            metrics,
            access_log: AccessLog::new(log.clone()),
        };
        Self {
            app: app(&state),
            state,
            log,
            folder,
        }
    }

    pub fn write(&self, path: &str, bytes: &[u8]) {
        std::fs::write(self.folder.path().join(path), bytes).unwrap();
    }

    /// What the private address answers.
    pub async fn metrics(&self) -> String {
        let request = Request::get("/metrics").body(Body::empty()).unwrap();
        let private = metrics::router(&self.state);
        let response = private.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    }

    pub async fn send(&self, request: Request<Body>) -> Answer {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        Answer {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    pub async fn get(&self, path: &str) -> Answer {
        self.send(Request::get(path).body(Body::empty()).unwrap())
            .await
    }
}

/// Moves tokio's clock without waiting. The requests before and after run on
/// the real one, so that the clock never jumps past a request under way.
pub async fn pass(time: Duration) {
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

/// Lets a background task get as far as `done`.
pub async fn until(done: impl AsyncFn() -> bool) {
    for _ in 0..5_000 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("it did not happen within five seconds");
}
