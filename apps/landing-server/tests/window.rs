//! `specs/130-homepage-server/contracts/github-window.md`, against a stand-in
//! GitHub on loopback.

use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use serde_json::{Value, json};
use thunderforge_landing_server::config::{GithubLogin, Secret};

mod support;
use support::{
    APP_TOKEN, Answer, FakeGithub, Homepage, INSTALLATION, PUBLIC_KEY, REPOSITORY, Says, TOKENS,
    app_login, app_login_with, pass, until,
};

const ERROR: &str = r#"{"error":"github_unavailable"}"#;
const MINUTE: Duration = Duration::from_mins(1);

fn token() -> GithubLogin {
    GithubLogin::Token(Secret::new("a-given-token"))
}

/// Exactly these headers: GitHub's own are not passed on.
#[track_caller]
fn expect(answer: &Answer, status: u16, cache: Option<&str>, body: &str) {
    assert_eq!(answer.status, status);
    assert_eq!(answer.header("x-cache"), cache);
    assert_eq!(answer.body, body);
    let kept = if status == 200 {
        "public, max-age=300"
    } else {
        "no-store"
    };
    assert_eq!(answer.header("cache-control"), Some(kept));
    assert_eq!(
        answer.header("content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
    for name in answer.headers.keys() {
        assert!(
            [
                "cache-control",
                "content-length",
                "content-security-policy",
                "content-type",
                "referrer-policy",
                "vary",
                "x-cache",
                "x-content-type-options",
            ]
            .contains(&name.as_str()),
            "{name} was passed on"
        );
    }
}

#[tokio::test]
async fn each_address_is_one_fixed_request() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, token());
    for (path, body) in [
        ("/gh/repo?spend=the-token", r#"{"stargazers_count":7}"#),
        ("/gh/contributors?per_page=1&page=3", r#"["someone"]"#),
        ("/gh/stargazers?x=1&page=12&per_page=1", r#"["a star"]"#),
    ] {
        expect(&homepage.get(path).await, 200, Some("MISS"), body);
        expect(&homepage.get(path).await, 200, Some("HIT"), body);
    }
    // Another spelling is the same address, not another entry.
    let again = homepage.get("/gh/repo?another=1").await;
    assert_eq!(again.header("x-cache"), Some("HIT"));
    assert_eq!(
        github.addresses(),
        [
            REPOSITORY.to_string(),
            format!("{REPOSITORY}/contributors?per_page=100"),
            format!("{REPOSITORY}/stargazers?per_page=100&page=12"),
        ]
    );
}

#[tokio::test]
async fn nothing_of_the_visitor_reaches_github() {
    let github = FakeGithub::start().await;
    for (login, authorization) in [
        (token(), Some("Bearer a-given-token")),
        (GithubLogin::None, None),
    ] {
        let homepage = Homepage::new(&github.api, login);
        let visitor = Request::get("/gh/repo")
            .header("cookie", "a=visitor")
            .header("authorization", "Bearer the-visitor's")
            .header("accept", "text/visitor")
            .header("user-agent", "a visitor")
            .header("referer", "https://visitor.example")
            .header("x-forwarded-for", "192.0.2.1")
            .body(Body::empty())
            .unwrap();
        assert_eq!(homepage.send(visitor).await.status, 200);

        let request = github.received().pop().unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.header("authorization"), authorization);
        assert_eq!(
            request.header("accept"),
            Some("application/vnd.github+json")
        );
        assert_eq!(request.header("user-agent"), Some("thunderforge.dev"));
        for name in request.headers.keys() {
            assert!(
                ["accept", "authorization", "host", "user-agent"].contains(&name.as_str()),
                "{name} was sent"
            );
        }
    }
}

#[tokio::test]
async fn any_other_address_is_refused_without_asking() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, token());
    for page in [
        "",
        "?",
        "?page",
        "?page=",
        "?page=0",
        "?page=01",
        "?page=100",
        "?page=-1",
        "?page=1.5",
        "?page=one",
        "?page=%31",
        "?page=1%26x",
        "?page=0&page=1",
        "?pages=1",
    ] {
        let answer = homepage.get(&format!("/gh/stargazers{page}")).await;
        expect(&answer, 400, None, ERROR);
    }
    for path in [
        "/gh",
        "/gh/",
        "/gh/repo/",
        "/gh/repo/issues",
        "/gh/user",
        "/gh/../gh/user",
        "/gh/%2e%2e/user",
    ] {
        assert_eq!(homepage.get(path).await.status, 404, "{path}");
    }
    let post = Request::post("/gh/repo").body(Body::empty()).unwrap();
    assert_eq!(homepage.send(post).await.status, 405);
    assert_eq!(github.addresses(), [""; 0]);
}

#[tokio::test]
async fn a_head_request_is_a_get_without_the_body() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, token());
    let head = Request::head("/gh/repo").body(Body::empty()).unwrap();
    let answer = homepage.send(head).await;
    expect(&answer, 200, Some("MISS"), "");
    assert_eq!(github.received()[0].method, "GET");
}

#[tokio::test]
async fn with_nothing_to_give_the_failure_is_told_and_remembered() {
    let github = FakeGithub::start().await;
    let elsewhere = FakeGithub::start().await;
    for (says, status) in [
        (Says::Status(401), 401),
        (Says::Status(403), 403),
        (Says::Status(404), 404),
        (Says::Status(429), 429),
        (Says::Status(500), 502),
        (Says::Status(503), 502),
        (Says::Status(204), 502),
        (Says::Status(422), 502),
        (Says::Redirect(elsewhere.api.to_string()), 502),
        (Says::BreaksOff, 502),
        (Says::Json(" ".repeat(2 * 1024 * 1024 + 1)), 502),
    ] {
        let homepage = Homepage::new(&github.api, token());
        github.says(REPOSITORY, says.clone());
        let asked = github.received().len();
        expect(&homepage.get("/gh/repo").await, status, Some("MISS"), ERROR);
        expect(&homepage.get("/gh/repo").await, status, Some("HIT"), ERROR);
        assert_eq!(github.received().len(), asked + 1, "{status}");
    }
    assert_eq!(elsewhere.addresses(), [""; 0], "a redirect was followed");
}

#[tokio::test]
async fn an_answer_of_two_mebibytes_is_still_read() {
    let github = FakeGithub::start().await;
    let long = " ".repeat(2 * 1024 * 1024);
    github.says(REPOSITORY, Says::Json(long.clone()));
    let homepage = Homepage::new(&github.api, token());
    assert_eq!(homepage.get("/gh/repo").await.body, long);
}

#[tokio::test]
async fn a_github_that_cannot_be_reached_is_502() {
    let homepage = Homepage::new(&"http://127.0.0.1:1".parse().unwrap(), token());
    expect(&homepage.get("/gh/repo").await, 502, Some("MISS"), ERROR);
}

/// The paused clock jumps to the limit once nothing else can happen.
#[tokio::test(start_paused = true)]
async fn a_github_that_stalls_is_504_after_ten_seconds() {
    let github = FakeGithub::start().await;
    github.says(REPOSITORY, Says::Stalls);
    let homepage = Homepage::new(&github.api, token());
    let before = tokio::time::Instant::now();
    expect(&homepage.get("/gh/repo").await, 504, Some("MISS"), ERROR);
    let took = before.elapsed();
    assert!((10..11).contains(&took.as_secs()), "{took:?}");
}

#[tokio::test]
async fn an_expired_answer_is_given_while_github_is_asked_again() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, token());
    let old = r#"{"stargazers_count":7}"#;
    homepage.get("/gh/repo").await;

    github.says(REPOSITORY, Says::Status(429));
    pass(MINUTE * 10).await;
    expect(&homepage.get("/gh/repo").await, 200, Some("UPDATING"), old);
    until(async || homepage.get("/gh/repo").await.header("x-cache") == Some("STALE")).await;
    expect(&homepage.get("/gh/repo").await, 200, Some("STALE"), old);

    let new = r#"{"stargazers_count":8}"#;
    github.says(REPOSITORY, Says::Json(new.into()));
    pass(MINUTE).await;
    expect(&homepage.get("/gh/repo").await, 200, Some("UPDATING"), old);
    until(async || homepage.get("/gh/repo").await.header("x-cache") == Some("HIT")).await;
    expect(&homepage.get("/gh/repo").await, 200, Some("HIT"), new);
}

/// The claims of an assertion the App's key signed.
fn claims(authorization: &str) -> Value {
    let assertion = authorization.strip_prefix("Bearer ").unwrap();
    let mut rules = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
    rules.set_issuer(&["a-client-id"]);
    let key = jsonwebtoken::DecodingKey::from_rsa_pem(PUBLIC_KEY).unwrap();
    jsonwebtoken::decode::<Value>(assertion, &key, &rules)
        .unwrap()
        .claims
}

/// The first visitor comes before the sign-in has ended, and waits for it.
#[tokio::test]
async fn the_app_signs_in_for_this_repository_alone() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, app_login());
    assert_eq!(homepage.get("/gh/repo").await.status, 200);

    let requests = github.received();
    assert_eq!(github.addresses(), [INSTALLATION, TOKENS, REPOSITORY]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for signed in &requests[..2] {
        let claims = claims(signed.header("authorization").unwrap());
        let issued = claims["iat"].as_u64().unwrap();
        let expires = claims["exp"].as_u64().unwrap();
        assert!((now - 90..=now - 60).contains(&issued), "{issued} at {now}");
        assert!(expires > now && expires - issued <= 600, "{claims}");
    }
    assert_eq!(requests[1].method, "POST");
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].body).unwrap(),
        json!({
            "repositories": ["ThunderForgeVTT"],
            "permissions": { "metadata": "read", "contents": "write" },
        })
    );
    assert_eq!(
        requests[2].header("authorization"),
        Some(format!("Bearer {APP_TOKEN}").as_str())
    );
}

#[tokio::test]
async fn a_key_wrapped_as_base64_prints_it_works() {
    let github = FakeGithub::start().await;
    let GithubLogin::App {
        private_key_base64, ..
    } = app_login()
    else {
        unreachable!()
    };
    let lines: Vec<_> = private_key_base64.expose().as_bytes().chunks(76).collect();
    let wrapped = String::from_utf8(lines.join(&b'\n')).unwrap() + "\n";
    let homepage = Homepage::new(&github.api, app_login_with(&wrapped));
    homepage.get("/gh/repo").await;
    assert_eq!(github.addresses(), [INSTALLATION, TOKENS, REPOSITORY]);
}

/// Without a token the window still shows what GitHub tells anybody, and the
/// sign-in is tried again a minute later.
#[tokio::test]
async fn a_sign_in_that_fails_is_tried_again() {
    let github = FakeGithub::start().await;
    github.says(TOKENS, Says::Status(500));
    let homepage = Homepage::new(&github.api, app_login());
    assert_eq!(homepage.get("/gh/repo").await.status, 200);
    let last = github.received().pop().unwrap();
    assert_eq!(last.header("authorization"), None);

    github.says(
        TOKENS,
        Says::Json(r#"{"token":"later","expires_at":"2099-01-01T00:00:00Z"}"#.into()),
    );
    pass(MINUTE).await;
    until(async || github.addresses().iter().filter(|a| *a == TOKENS).count() == 2).await;
    until(async || {
        pass(MINUTE).await;
        homepage.get("/gh/contributors").await;
        pass(MINUTE * 10).await;
        homepage.get("/gh/contributors").await;
        let last = github.received().pop().unwrap();
        last.header("authorization") == Some("Bearer later")
    })
    .await;
}

#[tokio::test]
async fn an_app_token_that_github_refuses_is_replaced() {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, app_login());
    github.says(REPOSITORY, Says::Status(401));
    expect(&homepage.get("/gh/repo").await, 401, Some("MISS"), ERROR);
    let sign_ins = || github.addresses().iter().filter(|a| *a == TOKENS).count();
    assert_eq!(sign_ins(), 1);
    pass(MINUTE).await;
    until(async || sign_ins() == 2).await;
}

#[tokio::test]
async fn an_unusable_key_asks_nothing_and_stops_nothing() {
    for key in ["not base64!", "bm90IGEga2V5"] {
        let github = FakeGithub::start().await;
        let homepage = Homepage::new(&github.api, app_login_with(key));
        assert_eq!(homepage.get("/gh/repo").await.status, 200);
        assert_eq!(github.addresses(), [REPOSITORY]);
        assert_eq!(github.received()[0].header("authorization"), None);
    }
}
