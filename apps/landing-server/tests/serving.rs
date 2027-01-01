//! `specs/130-homepage-server/contracts/serving.md`, over a small site made in
//! a temporary folder.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use tempfile::TempDir;
use thunderforge_landing_server::access_log::AccessLog;
use thunderforge_landing_server::config::GithubLogin;
use thunderforge_landing_server::github::Github;
use thunderforge_landing_server::metrics::Metrics;
use thunderforge_landing_server::resilience::Limits;
use thunderforge_landing_server::{AppState, app};
use thunderforge_site::browser_telemetry;
use tower::ServiceExt as _;

const HOME: &str = "<!doctype html><title>the homepage of the site</title>";
const DEMO: &str = "<!doctype html><title>the demo of the whole thing</title>";
const SCRIPT: &str = "export const words = 'a script long enough to compress';";
const ENGINE: &str = "an engine, long enough that compressing it would pay";
const SECRET: &str = "outside the folder";

const KEPT: &str = "public, max-age=31536000, immutable";

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|v| v.to_str().unwrap())
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }
}

struct Site {
    app: Router,
    _root: TempDir,
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Nothing here asks GitHub, and nothing listens there.
fn no_github() -> Github {
    Github::start(
        &"http://127.0.0.1:1".parse().unwrap(),
        GithubLogin::None,
        &Metrics::new().unwrap(),
    )
    .unwrap()
}

fn site_with(settings: &[(&str, &str)]) -> Site {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    write(r, "secret.txt", SECRET);
    write(r, "site/index.html", HOME);
    write(r, "site/index.html.br", "small home");
    write(r, "site/maps/forge.json", SCRIPT);
    write(r, "site/maps/forge.json.br", "small map");
    write(r, "site/brand-mark.svg", &format!("<svg>{SCRIPT}</svg>"));
    write(r, "site/social-card.png", &"png".repeat(50));
    write(r, "site/room/lamp.webp", "a lamp");
    write(r, "site/assets/index-abc.js", SCRIPT);
    write(r, "site/assets/index-abc.js.br", "small script");
    write(r, "site/assets/plain-abc.js", SCRIPT);
    write(r, "site/demo/index.html", DEMO);
    write(r, "site/demo/index.html.br", "small demo");
    write(r, "site/demo/maps/maps.json", SCRIPT);
    write(r, "site/demo/maps/maps.json.br", "small maps");
    write(
        r,
        "site/demo/engine.json",
        r#"{"bytes":{"br":1,"gz":2,"raw":3}}"#,
    );
    write(r, "site/demo/maps/NOTICE.txt", "whose maps");
    write(r, "site/demo/assets/engine_bg-abc.wasm", ENGINE);
    write(r, "site/demo/assets/engine_bg-abc.wasm.br", "small engine");

    let (telemetry, _) = browser_telemetry::read(
        |name| {
            settings
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        },
        "production",
    );
    Site {
        app: app(&AppState {
            static_dir: r.join("site"),
            telemetry,
            limits: Limits::default(),
            github: no_github(),
            metrics: Metrics::new().unwrap(),
            access_log: AccessLog::new(std::io::sink()),
        }),
        _root: root,
    }
}

fn site() -> Site {
    site_with(&[])
}

impl Site {
    async fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        Answer {
            status: parts.status,
            headers: parts.headers,
            body: to_bytes(body, usize::MAX).await.unwrap().to_vec(),
        }
    }

    async fn get(&self, path: &str) -> Answer {
        self.ask("GET", path, &[]).await
    }
}

fn ungzip(bytes: &[u8]) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[tokio::test]
async fn each_address_gives_its_file_and_how_long_to_keep_it() {
    let site = site();
    for (path, body, kind, caching) in [
        ("/", HOME, "text/html", "no-cache"),
        ("/index.html", HOME, "text/html", "no-cache"),
        ("/room/lamp.webp", "a lamp", "image/webp", "no-cache"),
        ("/assets/index-abc.js", SCRIPT, "text/javascript", KEPT),
        ("/demo/", DEMO, "text/html", "no-cache"),
        ("/demo/world/demo/play", DEMO, "text/html", "no-cache"),
        ("/demo/maps", DEMO, "text/html", "no-cache"),
        ("/demo/maps/", DEMO, "text/html", "no-cache"),
        (
            "/demo/maps/NOTICE.txt",
            "whose maps",
            "text/plain",
            "no-cache",
        ),
        (
            "/demo/engine.json",
            r#"{"bytes":{"br":1,"gz":2,"raw":3}}"#,
            "application/json",
            "no-cache",
        ),
        (
            "/demo/assets/engine_bg-abc.wasm",
            ENGINE,
            "application/wasm",
            KEPT,
        ),
    ] {
        let answer = site.get(path).await;
        assert_eq!(answer.status, StatusCode::OK, "{path}");
        assert_eq!(answer.text(), body, "{path}");
        assert_eq!(answer.header("content-type"), Some(kind), "{path}");
        assert_eq!(answer.header("cache-control"), Some(caching), "{path}");
        assert_eq!(answer.header("content-encoding"), None, "{path}");
    }
}

#[tokio::test]
async fn an_address_with_no_file_is_a_miss() {
    let site = site();
    let long = format!("/{}", "a".repeat(300));
    let deep = "/a".repeat(3000);
    for path in [
        "/nothing",
        "/room",
        "/room/",
        "/assets",
        "/assets/",
        "/assets/missing.js",
        "/demo/assets/missing.js",
        "/metrics",
        &long,
        &deep,
    ] {
        let answer = site.get(path).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
        assert_ne!(answer.header("cache-control"), Some(KEPT), "{path}");
    }
}

#[tokio::test]
async fn the_demo_without_its_slash_is_sent_to_the_one_with() {
    let answer = site().get("/demo").await;
    assert_eq!(answer.status, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(answer.header("location"), Some("/demo/"));
}

#[tokio::test]
async fn the_health_check_answers_ok() {
    let answer = site().get("/healthz").await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.text(), "ok\n");
    assert_eq!(
        answer.header("content-type"),
        Some("text/plain; charset=utf-8")
    );
}

#[tokio::test]
async fn the_health_check_answers_while_everything_else_is_refused() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "index.html", HOME);
    let full = Site {
        app: app(&AppState {
            static_dir: root.path().into(),
            telemetry: browser_telemetry::read(|_| None, "production").0,
            limits: Limits {
                in_flight: 0,
                ..Limits::default()
            },
            github: no_github(),
            metrics: Metrics::new().unwrap(),
            access_log: AccessLog::new(std::io::sink()),
        }),
        _root: root,
    };
    let refused = full.get("/").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.header("retry-after"), Some("1"));
    assert_eq!(refused.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(full.get("/healthz").await.status, StatusCode::OK);
}

fn policies(origin: &str) -> [String; 2] {
    [
        format!(
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self'; connect-src 'self'{origin}; frame-ancestors 'none'; base-uri 'self'; form-action 'none'"
        ),
        format!("connect-src 'self' data: blob:{origin}"),
    ]
}

#[tokio::test]
async fn telemetry_decides_the_served_config_and_both_policies() {
    const ENDPOINT: &str = "THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT";
    for (settings, origin, served) in [
        (
            &[][..],
            " https://telemetry.thunderforge.dev",
            r#""tier":"anonymous""#,
        ),
        (&[("TELEMETRY", "off")], "", r#"{"enabled":false}"#),
        (
            &[(ENDPOINT, "https://otel.example.org/otlp")],
            " https://otel.example.org",
            r#""tier":"operator""#,
        ),
        (&[(ENDPOINT, "not a url")], "", r#""tier":"anonymous""#),
    ] {
        let site = site_with(settings);
        let [home, demo] = policies(origin);
        assert_eq!(
            site.get("/").await.header("content-security-policy"),
            Some(home.as_str())
        );
        assert_eq!(
            site.get("/demo/").await.header("content-security-policy"),
            Some(demo.as_str())
        );
        for path in ["/telemetry.json", "/demo/telemetry.json"] {
            let answer = site.get(path).await;
            assert_eq!(answer.status, StatusCode::OK, "{path}");
            assert_eq!(answer.header("cache-control"), Some("no-store"), "{path}");
            assert_eq!(
                answer.header("content-type"),
                Some("application/json"),
                "{path}"
            );
            assert!(answer.text().contains(served), "{path}: {}", answer.text());
            assert!(!answer.text().contains("instanceId"), "{path}");
        }
    }
}

#[tokio::test]
async fn every_answer_carries_the_security_headers() {
    let site = site();
    let [home, demo] = policies(" https://telemetry.thunderforge.dev");
    for (method, path, status, policy) in [
        ("GET", "/", 200, &home),
        ("HEAD", "/", 200, &home),
        ("GET", "/telemetry.json", 200, &home),
        ("GET", "/assets/index-abc.js", 200, &home),
        ("GET", "/assets/missing.js", 404, &home),
        ("GET", "/nothing", 404, &home),
        ("GET", "/demonstration", 404, &home),
        ("POST", "/", 405, &home),
        ("GET", "/demo", 301, &demo),
        ("GET", "/demo/", 200, &demo),
        ("GET", "/demo/telemetry.json", 200, &demo),
        ("GET", "/demo/assets/missing.js", 404, &demo),
        ("POST", "/demo/", 405, &demo),
    ] {
        let answer = site.ask(method, path, &[]).await;
        assert_eq!(answer.status.as_u16(), status, "{method} {path}");
        assert_eq!(
            answer.header("x-content-type-options"),
            Some("nosniff"),
            "{method} {path}"
        );
        assert_eq!(
            answer.header("referrer-policy"),
            Some("strict-origin-when-cross-origin"),
            "{method} {path}"
        );
        let sent: Vec<_> = answer
            .headers
            .get_all("content-security-policy")
            .iter()
            .collect();
        assert_eq!(sent, [policy.as_str()], "{method} {path}");
    }
}

#[tokio::test]
async fn a_hashed_file_goes_out_as_its_brotli_copy_typed_as_itself() {
    let site = site();
    for (path, body, kind) in [
        ("/assets/index-abc.js", "small script", "text/javascript"),
        (
            "/demo/assets/engine_bg-abc.wasm",
            "small engine",
            "application/wasm",
        ),
    ] {
        let answer = site
            .ask("GET", path, &[("accept-encoding", "gzip, deflate, br")])
            .await;
        assert_eq!(answer.text(), body, "{path}");
        assert_eq!(answer.header("content-encoding"), Some("br"), "{path}");
        assert_eq!(answer.header("content-type"), Some(kind), "{path}");
        assert_eq!(answer.header("cache-control"), Some(KEPT), "{path}");
        assert_eq!(
            answer
                .header("vary")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("accept-encoding"),
            "{path}"
        );
        assert!(answer.header("etag").unwrap().starts_with('"'), "{path}");
    }
}

#[tokio::test]
async fn a_page_and_its_data_go_out_as_their_brotli_copies_and_are_asked_again() {
    let site = site();
    let brotli = ("accept-encoding", "gzip, deflate, br, zstd");
    for (path, body, kind) in [
        ("/", "small home", "text/html"),
        ("/maps/forge.json", "small map", "application/json"),
        ("/demo/", "small demo", "text/html"),
        ("/demo/world/demo/play", "small demo", "text/html"),
        ("/demo/maps/maps.json", "small maps", "application/json"),
    ] {
        let answer = site.ask("GET", path, &[brotli]).await;
        assert_eq!(answer.text(), body, "{path}");
        assert_eq!(answer.header("content-encoding"), Some("br"), "{path}");
        assert_eq!(answer.header("content-type"), Some(kind), "{path}");
        assert_eq!(answer.header("cache-control"), Some("no-cache"), "{path}");
        assert_eq!(
            answer
                .header("vary")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("accept-encoding"),
            "{path}"
        );
        let tag = answer.header("etag").unwrap().to_owned();
        let again = site
            .ask("GET", path, &[brotli, ("if-none-match", &tag)])
            .await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{path}");
    }
}

#[tokio::test]
async fn other_text_is_gzipped_with_a_weak_tag() {
    let site = site();
    let gzip = [("accept-encoding", "gzip")];
    for (path, body) in [
        ("/", HOME),
        ("/assets/index-abc.js", SCRIPT),
        ("/assets/plain-abc.js", SCRIPT),
        ("/demo/", DEMO),
        ("/demo/assets/engine_bg-abc.wasm", ENGINE),
        ("/demo/engine.json", r#"{"bytes":{"br":1,"gz":2,"raw":3}}"#),
    ] {
        let answer = site.ask("GET", path, &gzip).await;
        assert_eq!(answer.header("content-encoding"), Some("gzip"), "{path}");
        assert_eq!(ungzip(&answer.body), body, "{path}");
        assert_eq!(
            answer
                .header("vary")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("accept-encoding"),
            "{path}"
        );
        let plain = site.get(path).await;
        assert!(plain.header("vary").is_some(), "{path}");
        let tag = plain.header("etag").unwrap();
        assert!(tag.starts_with('"'), "{path}: {tag}");
        assert_eq!(
            answer.header("etag"),
            Some(format!("W/{tag}").as_str()),
            "{path}"
        );
    }
    // A browser that takes brotli still gets gzip where there is no copy.
    let answer = site
        .ask(
            "GET",
            "/assets/plain-abc.js",
            &[("accept-encoding", "gzip, br")],
        )
        .await;
    assert_eq!(answer.header("content-encoding"), Some("gzip"));
    // A picture is already small.
    let answer = site.ask("GET", "/social-card.png", &gzip).await;
    assert_eq!(answer.header("content-encoding"), None);
}

#[tokio::test]
async fn a_browser_that_refuses_a_plain_file_still_gets_one() {
    let site = site();
    for encoding in ["identity;q=0", "*;q=0"] {
        for path in ["/", "/assets/index-abc.js", "/demo/", "/social-card.png"] {
            let answer = site
                .ask("GET", path, &[("accept-encoding", encoding)])
                .await;
            assert_eq!(answer.status, StatusCode::OK, "{path}, {encoding}");
            assert_eq!(
                answer.header("content-encoding"),
                None,
                "{path}, {encoding}"
            );
        }
    }
}

#[tokio::test]
async fn head_has_gets_headers_and_no_body() {
    let site = site();
    for encoding in ["", "gzip", "gzip, br"] {
        for path in [
            "/",
            "/assets/index-abc.js",
            "/assets/missing.js",
            "/demo/",
            "/telemetry.json",
            "/healthz",
        ] {
            let accept = [("accept-encoding", encoding)];
            let get = site.ask("GET", path, &accept).await;
            let head = site.ask("HEAD", path, &accept).await;
            assert_eq!(head.status, get.status, "{path} {encoding:?}");
            assert_eq!(head.headers, get.headers, "{path} {encoding:?}");
            assert!(head.body.is_empty(), "{path} {encoding:?}");
        }
    }
}

#[tokio::test]
async fn a_part_of_a_file_can_be_asked_for() {
    let site = site();
    let path = "/demo/assets/engine_bg-abc.wasm";
    let answer = site.ask("GET", path, &[("range", "bytes=3-8")]).await;
    assert_eq!(answer.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(answer.text(), &ENGINE[3..=8]);
    assert_eq!(
        answer.header("content-range"),
        Some(format!("bytes 3-8/{}", ENGINE.len()).as_str())
    );
    assert_eq!(answer.header("cache-control"), Some(KEPT));

    let answer = site.ask("GET", path, &[("range", "bytes=9000-")]).await;
    assert_eq!(answer.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        answer.header("content-range"),
        Some(format!("bytes */{}", ENGINE.len()).as_str())
    );
    assert_ne!(answer.header("cache-control"), Some(KEPT));

    let answer = site.ask("GET", path, &[("range", "bytes=0-1,4-5")]).await;
    assert_eq!((answer.status, answer.text()), (StatusCode::OK, ENGINE));
}

/// Joining the rest of a new file to the start of an old one breaks both.
#[tokio::test]
async fn a_download_resumes_only_while_the_file_is_the_same() {
    let site = site();
    let path = "/assets/plain-abc.js";
    let now = site.get(path).await;
    for copy in ["etag", "last-modified"] {
        let copy = now.header(copy).unwrap();
        let answer = site
            .ask("GET", path, &[("range", "bytes=3-"), ("if-range", copy)])
            .await;
        assert_eq!(answer.status, StatusCode::PARTIAL_CONTENT, "{copy}");
        assert_eq!(answer.text(), &SCRIPT[3..]);
    }
    for range in ["bytes=3-", "bytes=9000-"] {
        let answer = site
            .ask("GET", path, &[("range", range), ("if-range", "\"old\"")])
            .await;
        assert_eq!((answer.status, answer.text()), (StatusCode::OK, SCRIPT));
    }
}

#[tokio::test]
async fn a_current_copy_is_not_sent_again() {
    let site = site();
    for encoding in ["", "gzip", "gzip, br"] {
        for (path, caching) in [
            ("/", "no-cache"),
            ("/assets/index-abc.js", KEPT),
            ("/demo/", "no-cache"),
            ("/demo/assets/engine_bg-abc.wasm", KEPT),
        ] {
            let accept = ("accept-encoding", encoding);
            let first = site.ask("GET", path, &[accept]).await;
            for (question, value) in [
                ("if-none-match", first.header("etag").unwrap()),
                ("if-modified-since", first.header("last-modified").unwrap()),
            ] {
                let again = site.ask("GET", path, &[accept, (question, value)]).await;
                assert_eq!(
                    again.status,
                    StatusCode::NOT_MODIFIED,
                    "{path} {encoding:?} {question}"
                );
                assert_eq!(again.header("cache-control"), Some(caching), "{path}");
                assert!(again.body.is_empty());
            }
        }
    }
}

/// The first answer comes from the folder and the next from memory.
#[tokio::test]
async fn memory_answers_as_the_folder_does() {
    for path in ["/", "/assets/index-abc.js", "/demo/"] {
        for encoding in ["", "gzip", "gzip, br"] {
            let accept = ("accept-encoding", encoding);
            let site = site();
            let plain = site.ask("HEAD", path, &[]).await;
            let tag = plain.header("etag").unwrap();
            let weak = format!("W/{tag}");
            let asked = [
                vec![accept],
                vec![accept, ("if-none-match", "\"old\"")],
                vec![
                    accept,
                    ("if-none-match", "\"old\""),
                    ("if-modified-since", plain.header("last-modified").unwrap()),
                ],
            ];
            for headers in &asked {
                let cold = self::site();
                let folder = cold.ask("GET", path, headers).await;
                site.ask("GET", path, &[accept]).await;
                let memory = site.ask("GET", path, headers).await;
                assert_eq!(memory.status, StatusCode::OK, "{path} {headers:?}");
                assert_eq!(memory.status, folder.status, "{path} {headers:?}");
                assert_eq!(memory.body, folder.body, "{path} {headers:?}");
            }
            let full = site.ask("GET", path, &[accept]).await;
            let current = full.header("etag").unwrap();
            for tag in [current, current.trim_start_matches("W/")]
                .into_iter()
                .chain((encoding.is_empty()).then_some(&*weak))
            {
                let again = site
                    .ask("GET", path, &[accept, ("if-none-match", tag)])
                    .await;
                assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{path} {tag}");
                assert!(again.body.is_empty());
                assert_eq!(again.header("etag"), Some(current));
                for name in ["cache-control", "last-modified", "content-security-policy"] {
                    assert_eq!(again.header(name), full.header(name), "{path} {name}");
                }
                for name in ["content-type", "content-encoding", "content-length"] {
                    assert_eq!(again.header(name), None, "{path} {name}");
                }
            }
        }
    }
}

#[tokio::test]
async fn only_get_and_head_are_answered() {
    let site = site();
    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        for path in [
            "/",
            "/assets/index-abc.js",
            "/demo",
            "/demo/",
            "/telemetry.json",
            "/healthz",
            "/nothing",
        ] {
            let answer = site.ask(method, path, &[]).await;
            assert_eq!(
                answer.status,
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} {path}"
            );
            assert_eq!(answer.header("allow"), Some("GET, HEAD"));
        }
    }
}

#[tokio::test]
async fn no_path_leaves_the_folder() {
    let site = site();
    for start in ["/", "/assets/", "/demo/", "/demo/assets/"] {
        for up in [
            "../",
            "%2e%2e/",
            "..%2f",
            "%2e%2e%2f",
            "%252e%252e%252f",
            "..%5c",
        ] {
            for steps in 1..=4 {
                let path = format!("{start}{}secret.txt", up.repeat(steps));
                let answer = site.get(&path).await;
                assert!(!answer.text().contains(SECRET), "{path}");
                // Under the demo's own page, an unknown address is the demo.
                if start == "/demo/" {
                    assert_eq!(answer.text(), DEMO, "{path}");
                } else {
                    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
                }
            }
        }
    }
    let absolute = site._root.path().join("secret.txt");
    for path in [
        format!("/{}", absolute.display()),
        format!("/%2f{}", absolute.display()),
        "/secret.txt%00.html".into(),
    ] {
        assert_eq!(
            site.get(&path).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}
