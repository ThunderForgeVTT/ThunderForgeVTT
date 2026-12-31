//! FR-015: no answer, log line or error holds the App's key, an assertion or a
//! token, whatever happens.
//!
//! One test, in a file of its own, because the log belongs to the process.

use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use thunderforge_landing_server::config::{GithubLogin, Secret};

mod support;
use support::{
    APP_TOKEN, FakeGithub, Homepage, INSTALLATION, Log, REFUSAL, Says, TOKENS, app_login,
    app_login_with, pass, until,
};

const GIVEN: &str = "ghp_a-token-we-were-given";

/// Everything secret: tokens, each line of the key as text and as it is set,
/// and every assertion GitHub received.
fn secrets(github: &FakeGithub) -> Vec<String> {
    let GithubLogin::App {
        private_key_base64, ..
    } = app_login()
    else {
        unreachable!()
    };
    let encoded = private_key_base64.expose();
    let pem = String::from_utf8(BASE64_STANDARD.decode(encoded).unwrap()).unwrap();
    let mut secrets = vec![APP_TOKEN.into(), GIVEN.into(), REFUSAL.into()];
    secrets.extend(
        encoded
            .as_bytes()
            .chunks(40)
            .filter(|c| c.len() == 40)
            .map(|chunk| String::from_utf8(chunk.to_vec()).unwrap()),
    );
    secrets.extend(pem.lines().filter(|l| l.len() > 20).map(String::from));
    for request in github.received() {
        if let Some(value) = request.header("authorization") {
            secrets.push(value.trim_start_matches("Bearer ").into());
        }
    }
    secrets
}

#[tokio::test]
async fn nothing_we_say_holds_a_secret() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .init();
    let github = FakeGithub::start().await;
    let mut said = String::new();
    // The access log and the metrics.
    let mut measured = String::new();

    let GithubLogin::App {
        private_key_base64, ..
    } = app_login()
    else {
        unreachable!()
    };
    // A key cut short, and one that is not a key though it is base64.
    let cut = &private_key_base64.expose()[..private_key_base64.expose().len() / 2];
    let not_wrapped = format!("{}!", private_key_base64.expose());

    for says in [
        None,
        Some(Says::Status(401)),
        Some(Says::Status(500)),
        Some(Says::BreaksOff),
        Some(Says::Redirect(format!("/{REFUSAL}"))),
        // A secret where another type belongs, which a parser likes to quote.
        Some(Says::Json(format!(r#""{APP_TOKEN}""#))),
        Some(Says::Json(format!(
            r#"{{"id":42,"token":"{APP_TOKEN}","expires_at":"{APP_TOKEN}"}}"#
        ))),
    ] {
        for login in [
            app_login(),
            app_login_with(cut),
            app_login_with(&not_wrapped),
            GithubLogin::Token(Secret::new(GIVEN)),
        ] {
            said += &format!("{login:?}\n");
            github.says(INSTALLATION, Says::Json(r#"{"id":42}"#.into()));
            let signs_in = Says::Json(format!(
                r#"{{"token":"{APP_TOKEN}","expires_at":"2099-01-01T00:00:00Z"}}"#
            ));
            github.says(TOKENS, signs_in);
            if let Some(says) = &says {
                // Once from the start, and once after a good sign-in.
                github.says(TOKENS, says.clone());
            }
            let homepage = Homepage::new(&github.api, login.clone());
            for path in [
                "/gh/repo",
                "/gh/contributors",
                "/gh/stargazers?page=1",
                "/gh/x",
            ] {
                let answer = homepage.get(path).await;
                // The stand-in's own words may be passed on with a 200 only.
                said += &format!("{} {:?}\n{}\n", answer.status, answer.headers, answer.body);
            }
            said += &format!("{:?}\n", homepage.state);
            measured += &homepage.log.text();
            measured += &homepage.metrics().await;
        }
    }

    // The window itself refused, with a token that was good.
    let homepage = Homepage::new(&github.api, GithubLogin::Token(Secret::new(GIVEN)));
    for status in [401, 403, 500] {
        github.says_everywhere(&Says::Status(status));
        let answer = homepage.get("/gh/repo").await;
        assert_ne!(answer.status, 200);
        said += &format!("{:?}\n{}\n", answer.headers, answer.body);
        pass(Duration::from_mins(1)).await;
    }
    measured += &homepage.log.text();
    measured += &homepage.metrics().await;

    until(async || log.text().contains("no new GitHub token")).await;
    let log = log.text();
    // The log was really read, at its most talkative.
    assert!(log.contains("signed in to GitHub as the App"));
    assert!(log.contains("is not base64"));
    assert!(log.contains("is not an RSA key in PEM"));
    assert!(log.contains("\"TRACE\""));
    assert!(measured.contains(r#""path":"/gh/repo""#));
    assert!(measured.contains(r#"landing_github_requests_total{outcome="refused"} 2"#));

    let secrets = secrets(&github);
    assert!(secrets.iter().any(|s| s.starts_with("eyJ")), "no assertion");
    for (what, text) in [
        ("an answer", &said),
        ("the log", &log),
        ("the access log or a metric", &measured),
    ] {
        for secret in &secrets {
            if let Some(at) = text.find(secret.as_str()) {
                let from = text[..at].rfind('\n').map_or(0, |n| n + 1);
                let line: String = text[from..].chars().take(300).collect();
                panic!("{what} holds a secret: {line}");
            }
        }
    }
}
