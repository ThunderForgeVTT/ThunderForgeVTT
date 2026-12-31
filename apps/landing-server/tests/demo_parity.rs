//! The homepage server answers for the demo as the game server does (spec 130,
//! US4). The game server's half is `static_files/tests.rs` in
//! `thunderforge-server`; both read one table.

use std::fs;
use std::path::Path;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use serde_json::Value;
use thunderforge_landing_server::access_log::AccessLog;
use thunderforge_landing_server::config::GithubLogin;
use thunderforge_landing_server::github::Github;
use thunderforge_landing_server::metrics::Metrics;
use thunderforge_landing_server::resilience::Limits;
use thunderforge_landing_server::{AppState, app};
use thunderforge_site::browser_telemetry;
use tower::ServiceExt as _;

const DEMO_ANSWERS: &str =
    include_str!("../../../crates/thunderforge-site/fixtures/demo-answers.json");

#[tokio::test]
async fn the_demo_answers_as_the_shared_table_says() {
    matches_the_shared_table(|site, setting| {
        let metrics = Metrics::new().unwrap();
        // Nothing here asks GitHub, and nothing listens there.
        let nowhere = "http://127.0.0.1:1".parse().unwrap();
        app(&AppState {
            static_dir: site.to_owned(),
            telemetry: browser_telemetry::read(setting, "production").0,
            limits: Limits::default(),
            github: Github::start(&nowhere, GithubLogin::None, &metrics).unwrap(),
            metrics,
            access_log: AccessLog::new(std::io::sink()),
        })
    })
    .await;
}

/// Asks one server everything in the shared table (spec 130, US4). `app` builds
/// the server over a demo folder, with a state's settings.
async fn matches_the_shared_table(app: impl Fn(&Path, &dyn Fn(&str) -> Option<String>) -> Router) {
    let table: Value = serde_json::from_str(DEMO_ANSWERS).unwrap();
    let root = tempfile::tempdir().unwrap();
    let demo = root.path().join("demo");
    for (path, text) in table["files"].as_object().unwrap() {
        let path = demo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text.as_str().unwrap()).unwrap();
    }
    for state in table["states"].as_array().unwrap() {
        let app = app(root.path(), &|name| {
            state["settings"][name].as_str().map(str::to_owned)
        });
        for asked in table["requests"].as_array().unwrap() {
            let path = asked["path"].as_str().unwrap();
            let what = format!("{path} {} ({})", asked["ask"], state["name"]);
            let mut request = Request::get(path);
            for (name, value) in asked["ask"].as_object().into_iter().flatten() {
                request = request.header(name, value.as_str().unwrap());
            }
            let answer = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(
                u64::from(answer.status().as_u16()),
                asked["status"],
                "{what}"
            );
            let header = |name: &str| answer.headers().get(name).map(|v| v.to_str().unwrap());
            assert_eq!(
                header("content-security-policy"),
                state["restrictions"].as_str(),
                "{what}"
            );
            for (name, value) in table["every_answer"]
                .as_object()
                .into_iter()
                .chain(asked["headers"].as_object())
                .flatten()
            {
                // Whether a type names its charset is up to the file server.
                let got = header(name).map(|v| v.split(';').next().unwrap());
                assert_eq!(got, value.as_str(), "{what}: {name}");
            }
            let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
                .await
                .unwrap();
            if let Some(file) = asked["body_of"].as_str() {
                assert_eq!(body, table["files"][file].as_str().unwrap(), "{what}");
            }
            if path.ends_with("/telemetry.json") {
                let mut served: Value = serde_json::from_slice(&body).unwrap();
                let served = served.as_object_mut().unwrap();
                served.remove("instanceId");
                if state["settings"]["THUNDERFORGE_BROWSER_TELEMETRY_ENVIRONMENT"].is_null() {
                    served.remove("environment");
                }
                assert_eq!(Some(&*served), state["config"].as_object(), "{what}");
            }
        }
    }
}
