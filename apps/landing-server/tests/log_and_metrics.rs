//! `specs/130-homepage-server/contracts/log-and-metrics.md`. The names are read
//! from the contract itself, as `scripts/check-observability.mjs` reads them.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::serve::Listener as _;
use futures_util::{FutureExt as _, StreamExt as _};
use serde_json::Value;
use thunderforge_landing_server::config::{GithubLogin, Secret};
use thunderforge_landing_server::lifecycle;
use thunderforge_landing_server::metrics::Counted;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tower::ServiceExt as _;

mod support;
use support::{FakeGithub, Homepage, INSTALLATION, REPOSITORY, Says, app_login, pass, until};

const CONTRACT: &str =
    include_str!("../../../specs/130-homepage-server/contracts/log-and-metrics.md");

/// Longer than one piece of a file.
const BIG: usize = 1_000_000;

fn section(heading: &str) -> &'static str {
    let after = CONTRACT.split_once(&format!("\n## {heading}\n")).unwrap().1;
    after.split("\n## ").next().unwrap()
}

fn words(cell: &str) -> impl Iterator<Item = String> {
    cell.split('`').skip(1).step_by(2).map(String::from)
}

/// The rows of a section's table, without its heading.
fn rows(heading: &str) -> Vec<Vec<&'static str>> {
    section(heading)
        .lines()
        .filter(|line| line.starts_with("| `"))
        .map(|line| line.trim_matches('|').split('|').collect())
        .collect()
}

/// Every series the contract allows, as Prometheus writes it.
fn series_of_the_contract() -> BTreeSet<String> {
    rows("Metrics")
        .iter()
        .flat_map(|row| {
            let name = words(row[0]).next().unwrap();
            let mut labels = words(row[2]);
            match labels.next() {
                None => vec![name],
                Some(label) => labels
                    .map(|value| format!("{name}{{{label}=\"{value}\"}}"))
                    .collect(),
            }
        })
        .collect()
}

fn samples(metrics: &str) -> Vec<(&str, i64)> {
    metrics
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.rsplit_once(' ').unwrap())
        .map(|(series, value)| (series, value.parse().unwrap()))
        .collect()
}

async fn value(homepage: &Homepage, series: &str) -> i64 {
    let metrics = homepage.metrics().await;
    samples(&metrics)
        .iter()
        .find(|(name, _)| *name == series)
        .unwrap_or_else(|| panic!("no {series} in {metrics}"))
        .1
}

/// The records so far.
fn records(homepage: &Homepage) -> Vec<Value> {
    let log = homepage.log.text();
    assert!(log.is_empty() || log.ends_with('\n'));
    log.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn homepage() -> (FakeGithub, Homepage) {
    let github = FakeGithub::start().await;
    let homepage = Homepage::new(&github.api, GithubLogin::None);
    homepage.write("index.html", b"home");
    homepage.write("big.bin", &vec![7; BIG]);
    (github, homepage)
}

#[tokio::test]
async fn a_record_has_the_contracts_fields_and_no_others() {
    let (_github, homepage) = homepage().await;
    homepage.get("/").await;
    homepage.get("/gh/repo").await;
    homepage.get("/gh/repo").await;
    let head = Request::head("/big.bin").body(Body::empty()).unwrap();
    assert_eq!(
        homepage.send(head).await.header("content-length"),
        Some("1000000")
    );
    homepage
        .send(Request::post("/").body(Body::empty()).unwrap())
        .await;

    let fields: BTreeSet<String> = rows("Access log")
        .iter()
        .flat_map(|row| words(row[0]))
        .collect();
    assert_eq!(fields.len(), 8);
    let records = records(&homepage);
    for record in &records {
        let record = record.as_object().unwrap();
        assert_eq!(record.keys().cloned().collect::<BTreeSet<_>>(), fields);
        let time = record["time"].as_str().unwrap();
        assert!(time.starts_with("20") && time.contains('T') && time.ends_with('Z'));
        assert!(record["request_time"].as_f64().unwrap() < 60.0);
    }
    let said: Vec<_> = records
        .iter()
        .map(|r| {
            (
                r["method"].as_str().unwrap(),
                r["path"].as_str().unwrap(),
                r["status"].as_u64().unwrap(),
                r["bytes"].as_u64().unwrap(),
                r["cache"].as_str().unwrap(),
            )
        })
        .collect();
    let repository = r#"{"stargazers_count":7}"#.len() as u64;
    assert_eq!(
        said,
        [
            ("GET", "/", 200, 4, ""),
            ("GET", "/gh/repo", 200, repository, "MISS"),
            ("GET", "/gh/repo", 200, repository, "HIT"),
            ("HEAD", "/big.bin", 200, 0, ""),
            ("POST", "/", 405, 0, ""),
        ]
    );
}

#[tokio::test]
async fn nothing_that_identifies_a_visitor_is_logged() {
    let (_github, homepage) = homepage().await;
    let names = [
        "x-forwarded-for",
        "x-real-ip",
        "forwarded",
        "cf-connecting-ip",
        "user-agent",
        "cookie",
        "authorization",
        "accept-language",
        "x-request-id",
        "x-cache",
        "from",
    ];
    let mut request = Request::get("/gh/repo?visitor-query=visitor");
    for name in names {
        request = request.header(name, format!("visitor-{name}"));
    }
    let request = request
        .header(
            "referer",
            "https://visitor-name:visitor-word@example.com:8443/visitor-path?visitor#visitor",
        )
        .body(Body::empty())
        .unwrap();
    homepage.send(request).await;

    let log = homepage.log.text();
    assert_eq!(records(&homepage)[0]["path"], "/gh/repo");
    assert_eq!(
        records(&homepage)[0]["referrer_origin"],
        "https://example.com:8443"
    );
    assert!(!log.contains("visitor"), "{log}");
    let metrics = homepage.metrics().await;
    assert!(!metrics.contains("visitor") && !metrics.contains("repo"));

    // What is not a page on the web says nothing.
    for referrer in ["visitor", "android-app://visitor/", "file:///visitor", ""] {
        let request = Request::get("/").header("referer", referrer);
        homepage.send(request.body(Body::empty()).unwrap()).await;
        let last = records(&homepage).pop().unwrap();
        assert_eq!(last["referrer_origin"], "", "{referrer}");
    }
}

#[tokio::test]
async fn a_download_that_is_cut_off_is_logged_with_what_was_sent() {
    let (_github, homepage) = homepage().await;
    let request = Request::get("/big.bin").body(Body::empty()).unwrap();
    let response = homepage.app.clone().oneshot(request).await.unwrap();
    let mut body = response.into_body().into_data_stream();
    let sent = body.next().await.unwrap().unwrap().len();
    assert!(0 < sent && sent < BIG);
    assert!(records(&homepage).is_empty(), "logged before its end");
    assert_eq!(value(&homepage, "landing_http_requests_in_flight").await, 1);

    drop(body);
    let records = records(&homepage);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["status"], 200);
    assert_eq!(records[0]["bytes"], sent);
    assert_eq!(value(&homepage, "landing_http_requests_in_flight").await, 0);
}

#[tokio::test]
async fn a_visitor_who_leaves_before_the_answer_is_logged_as_nginx_does() {
    let (github, homepage) = homepage().await;
    github.says(REPOSITORY, Says::Stalls);
    // Asked, then dropped without an answer.
    assert!(homepage.get("/gh/repo").now_or_never().is_none());
    let records = records(&homepage);
    assert_eq!(records[0]["status"], 499);
    assert_eq!(records[0]["bytes"], 0);
    assert_eq!(value(&homepage, "landing_http_requests_in_flight").await, 0);
}

#[tokio::test]
async fn the_health_check_is_not_logged_and_the_metrics_are_not_public() {
    let (_github, homepage) = homepage().await;
    assert_eq!(homepage.get("/healthz").await.status, 200);
    assert!(records(&homepage).is_empty());
    assert_eq!(homepage.get("/metrics").await.status, 404);

    // Nor is anything public on the private address.
    let private = thunderforge_landing_server::metrics::router(&homepage.state);
    for path in ["/", "/index.html", "/gh/repo", "/healthz"] {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = private.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), 404, "{path}");
    }
}

#[tokio::test]
async fn the_series_are_the_contracts_whatever_is_asked() {
    let (github, homepage) = homepage().await;
    let contract = series_of_the_contract();
    assert_eq!(contract.len(), 13);
    let before = homepage.metrics().await;
    assert_eq!(names(&before), contract, "before any request");

    for path in ["/", "/no/such/page", "/gh/other", "/gh/repo"] {
        homepage.get(path).await;
    }
    github.says_everywhere(&Says::Status(403));
    homepage.get("/gh/contributors").await;
    let odd = Request::builder().method("VISITOR").uri("/");
    homepage.send(odd.body(Body::empty()).unwrap()).await;

    let after = homepage.metrics().await;
    assert_eq!(names(&after), contract);
    for (series, expected) in [
        (r#"landing_http_requests_total{class="2xx"}"#, 2),
        (r#"landing_http_requests_total{class="4xx"}"#, 4),
        (r#"landing_http_requests_total{class="5xx"}"#, 0),
        ("landing_http_requests_in_flight", 0),
    ] {
        assert_eq!(value(&homepage, series).await, expected, "{series}");
    }

    // The types too.
    for row in rows("Metrics") {
        let name = words(row[0]).next().unwrap();
        let line = format!("# TYPE {name} {}\n", row[1].trim());
        assert!(after.contains(&line), "no {line}");
    }
}

fn names(metrics: &str) -> BTreeSet<String> {
    samples(metrics)
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect()
}

#[tokio::test]
async fn what_github_answers_is_counted_once_for_each_time_it_is_asked() {
    let (github, homepage) = homepage().await;
    let outcome = async |outcome: &str| {
        let series = format!("landing_github_requests_total{{outcome=\"{outcome}\"}}");
        value(&homepage, &series).await
    };
    homepage.get("/gh/repo").await;
    homepage.get("/gh/repo").await;
    assert_eq!(outcome("ok").await, 1, "a remembered answer asks nothing");

    github.says_everywhere(&Says::Status(403));
    homepage.get("/gh/contributors").await;
    assert_eq!(outcome("refused").await, 1);
    github.says_everywhere(&Says::Status(500));
    homepage.get("/gh/stargazers?page=1").await;
    assert_eq!(outcome("failed").await, 1);

    github.says_everywhere(&Says::Stalls);
    let asked = github.received().len();
    let (answer, ()) = tokio::join!(homepage.get("/gh/stargazers?page=2"), async {
        until(async || github.received().len() > asked).await;
        pass(Duration::from_secs(10)).await;
    });
    assert_eq!(answer.status, 504);
    assert_eq!(outcome("timeout").await, 1);
    assert_eq!(outcome("ok").await, 1);
}

#[tokio::test]
async fn the_credential_in_use_is_the_one_that_is_1() {
    let github = FakeGithub::start().await;
    let in_use = async |homepage: &Homepage| {
        let mut kinds = Vec::new();
        for kind in ["app", "token", "none"] {
            let series = format!("landing_github_credential{{kind=\"{kind}\"}}");
            kinds.push(value(homepage, &series).await);
        }
        kinds
    };
    let none = Homepage::new(&github.api, GithubLogin::None);
    assert_eq!(in_use(&none).await, [0, 0, 1]);
    let token = Homepage::new(&github.api, GithubLogin::Token(Secret::new("given")));
    assert_eq!(in_use(&token).await, [0, 1, 0]);

    let app = Homepage::new(&github.api, app_login());
    until(async || in_use(&app).await == [1, 0, 0]).await;

    // An App that cannot sign in carries nothing.
    github.says(INSTALLATION, Says::Status(401));
    let refused = Homepage::new(&github.api, app_login());
    refused.get("/gh/repo").await;
    assert_eq!(in_use(&refused).await, [0, 0, 1]);
}

/// Serves `app` as `main` does, its connections counted.
async fn serve(homepage: &Homepage, app: Router) -> std::net::SocketAddr {
    let listener = lifecycle::listen(([127, 0, 0, 1], 0).into()).await.unwrap();
    let listener = Counted::new(listener, &homepage.state.metrics);
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    address
}

#[tokio::test]
async fn a_connection_is_counted_until_it_ends_however_it_ends() {
    let (_github, homepage) = homepage().await;
    let address = serve(&homepage, homepage.app.clone()).await;
    let open = async || value(&homepage, "landing_connections_open").await;

    let mut kept = TcpStream::connect(address).await.unwrap();
    kept.write_all(b"GET /healthz HTTP/1.1\r\nhost: test\r\n\r\n")
        .await
        .unwrap();
    kept.read_u8().await.unwrap();
    let mut closes = TcpStream::connect(address).await.unwrap();
    until(async || open().await == 2).await;

    // The server closes one, as asked.
    closes
        .write_all(b"GET / HTTP/1.1\r\nhost: test\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    closes.read_to_string(&mut answer).await.unwrap();
    // The wrapped body still has a known length.
    assert!(answer.contains("content-length: 4\r\n"), "{answer}");
    until(async || open().await == 1).await;

    // One that is not HTTP, and one that leaves in the middle of a download.
    let mut nonsense = TcpStream::connect(address).await.unwrap();
    nonsense.write_all(b"\0\0\r\n\r\n").await.unwrap();
    let mut leaves = TcpStream::connect(address).await.unwrap();
    leaves
        .write_all(b"GET /big.bin HTTP/1.1\r\nhost: test\r\n\r\n")
        .await
        .unwrap();
    leaves.read_u8().await.unwrap();
    drop(leaves);
    until(async || open().await == 1).await;
    until(async || {
        records(&homepage)
            .iter()
            .any(|record| record["path"] == "/big.bin")
    })
    .await;

    drop(kept);
    until(async || open().await == 0).await;
    assert_eq!(value(&homepage, "landing_http_requests_in_flight").await, 0);
}
