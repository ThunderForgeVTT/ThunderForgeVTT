//! Against a hostile local server: each test scripts what it answers.

use super::*;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

const SHEET: &str = "/sheet-pdfs/someone_12345.pdf";

/// What the server does with one request.
#[derive(Clone)]
enum Answer {
    Pdf(Vec<u8>),
    Raw(&'static str),
    Redirect(String),
    Status(u16),
    Stall,
    Endless,
}

/// Starts a server that answers requests in order (the last answer repeats)
/// and records every request's head.
async fn serve(answers: Vec<Answer>) -> (Origin, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        let mut i = 0;
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let answer = answers[i.min(answers.len() - 1)].clone();
            i += 1;
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                match answer {
                    Answer::Pdf(body) => {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(&body).await;
                    }
                    Answer::Raw(text) => {
                        let _ = sock.write_all(text.as_bytes()).await;
                    }
                    Answer::Redirect(to) => {
                        let head = format!(
                            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                    }
                    Answer::Status(code) => {
                        let head = format!(
                            "HTTP/1.1 {code} X\r\nContent-Type: application/xml\r\nContent-Length: 5\r\nConnection: close\r\n\r\n<x/>\n"
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                    }
                    Answer::Stall => {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                    Answer::Endless => {
                        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nConnection: close\r\n\r\n%PDF-1.7\n";
                        let _ = sock.write_all(head.as_bytes()).await;
                        let block = vec![b'x'; 64 * 1024];
                        while sock.write_all(&block).await.is_ok() {}
                    }
                }
                let _ = sock.shutdown().await;
            });
        }
    });
    let origin = Origin::test_origin(&format!("http://127.0.0.1:{port}")).unwrap();
    (origin, seen)
}

fn pdf() -> Vec<u8> {
    b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF\n".to_vec()
}

fn quick() -> Limits {
    Limits {
        max_bytes: 1024 * 1024,
        connect: Duration::from_secs(2),
        total: Duration::from_secs(3),
    }
}

#[tokio::test]
async fn a_sheet_is_fetched_with_an_honest_agent_and_no_cookie() {
    let (origin, seen) = serve(vec![Answer::Pdf(pdf())]).await;
    let body = fetch_sheet(&origin, SHEET, None, quick()).await.unwrap();
    assert_eq!(body, pdf());
    let head = seen.lock().unwrap()[0].to_ascii_lowercase();
    assert!(head.starts_with(&format!("get {SHEET} http/1.1")), "{head}");
    assert!(head.contains("user-agent: thunderforgevtt sheet import"));
    assert!(!head.contains("cookie:"));
}

#[tokio::test]
async fn the_session_goes_only_as_a_cookie() {
    let (origin, seen) = serve(vec![Answer::Pdf(pdf())]).await;
    let session = SecretString::from("s3cr3t-cobalt");
    fetch_sheet(&origin, SHEET, Some(&session), quick())
        .await
        .unwrap();
    let head = seen.lock().unwrap()[0].clone();
    assert!(
        head.contains("cookie: CobaltSession=s3cr3t-cobalt"),
        "{head}"
    );
    let first_line = head.lines().next().unwrap();
    assert!(!first_line.contains("s3cr3t"));
}

#[tokio::test]
async fn only_sheet_paths_are_requested() {
    let (origin, seen) = serve(vec![Answer::Pdf(pdf())]).await;
    for path in [
        "/",
        "/characters/1",
        "/sheet-pdfs/a_1.pdf?x",
        "/sheet-pdfs/../x_1.pdf",
    ] {
        assert_eq!(
            fetch_sheet(&origin, path, None, quick()).await,
            Err(FetchError::Blocked),
            "{path}"
        );
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_redirect_off_the_sheet_path_or_host_is_refused() {
    for to in [
        "http://evil.example/sheet-pdfs/someone_12345.pdf".to_string(),
        "http://169.254.169.254/latest/meta-data".to_string(),
        "/characters/12345".to_string(),
        "/sheet-pdfs/someone_12345.pdf?next=x".to_string(),
    ] {
        let (origin, _) = serve(vec![Answer::Redirect(to.clone()), Answer::Pdf(pdf())]).await;
        assert_eq!(
            fetch_sheet(&origin, SHEET, None, quick()).await,
            Err(FetchError::Blocked),
            "{to}"
        );
    }
}

#[tokio::test]
async fn a_redirect_to_another_sheet_on_the_origin_is_followed_three_times_at_most() {
    let other = "/sheet-pdfs/someone_999.pdf".to_string();
    let (origin, _) = serve(vec![Answer::Redirect(other.clone()), Answer::Pdf(pdf())]).await;
    assert_eq!(fetch_sheet(&origin, SHEET, None, quick()).await, Ok(pdf()));

    let (origin, seen) = serve(vec![Answer::Redirect(other)]).await;
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, quick()).await,
        Err(FetchError::Blocked)
    );
    assert_eq!(seen.lock().unwrap().len(), MAX_REDIRECTS + 1);
}

#[tokio::test]
async fn a_loopback_address_is_refused_for_a_real_origin() {
    let (mut origin, seen) = serve(vec![Answer::Pdf(pdf())]).await;
    origin.allow_loopback = false;
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, quick()).await,
        Err(FetchError::Blocked)
    );
    let mut named = origin.clone();
    named.host = "localhost".into();
    assert_eq!(
        fetch_sheet(&named, SHEET, None, quick()).await,
        Err(FetchError::Blocked)
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn private_and_special_addresses_are_forbidden() {
    for ip in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "240.0.0.1",
        "::1",
        "::",
        "fc00::1",
        "fd12::1",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "64:ff9b::a00:1",
    ] {
        assert!(forbidden(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["104.18.1.1", "52.216.0.1", "2606:4700::1"] {
        assert!(!forbidden(ip.parse().unwrap()), "{ip}");
    }
}

#[tokio::test]
async fn statuses_become_reasons() {
    let session = SecretString::from("x");
    for (code, with, want) in [
        (404, None, FetchError::NotFound),
        (403, None, FetchError::NotFound),
        (403, Some(&session), FetchError::SessionRefused),
        (401, Some(&session), FetchError::SessionRefused),
        (429, None, FetchError::Busy),
        (500, None, FetchError::Unavailable),
    ] {
        let (origin, _) = serve(vec![Answer::Status(code)]).await;
        assert_eq!(
            fetch_sheet(&origin, SHEET, with, quick()).await,
            Err(want),
            "{code}"
        );
    }
}

#[tokio::test]
async fn an_html_page_is_not_a_pdf() {
    let (origin, _) = serve(vec![Answer::Raw(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>",
    )])
    .await;
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, quick()).await,
        Err(FetchError::NotAPdf)
    );
    // A PDF content type over something that is not one.
    let (origin, _) = serve(vec![Answer::Raw(
        "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>",
    )])
    .await;
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, quick()).await,
        Err(FetchError::NotAPdf)
    );
}

#[tokio::test]
async fn a_body_past_the_bound_is_abandoned() {
    let (origin, _) = serve(vec![Answer::Endless]).await;
    let limits = Limits {
        max_bytes: 256 * 1024,
        ..quick()
    };
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, limits).await,
        Err(FetchError::TooLarge)
    );
    let mut big = pdf();
    big.resize(300 * 1024, b' ');
    let (origin, _) = serve(vec![Answer::Pdf(big)]).await;
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, limits).await,
        Err(FetchError::TooLarge)
    );
}

#[tokio::test]
async fn a_stalled_answer_times_out() {
    let (origin, _) = serve(vec![Answer::Stall]).await;
    let limits = Limits {
        total: Duration::from_millis(500),
        ..quick()
    };
    let started = std::time::Instant::now();
    assert_eq!(
        fetch_sheet(&origin, SHEET, None, limits).await,
        Err(FetchError::TimedOut)
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn the_test_origin_is_loopback_only() {
    assert!(Origin::test_origin("http://127.0.0.1:9").is_some());
    assert!(Origin::test_origin("http://10.0.0.1:9").is_none());
    assert!(Origin::test_origin("http://example.com:9").is_none());
    assert_eq!(Origin::production().host, "www.dndbeyond.com");
}

#[test]
fn errors_say_nothing_about_the_request() {
    let shown = format!("{:?}", FetchError::SessionRefused);
    assert_eq!(shown, "SessionRefused");
    assert_eq!(FetchError::SessionRefused.code(), "SESSION_EXPIRED");
}
