//! Spec 127 T049 (SC-005): image decodes and Argon2 hashes run off the
//! async workers, so an ordinary handler stays quick while they run.
//!
//! Two async workers, as a small deployment has. The image is 4096 x 4096
//! rather than the spec's 8192 x 8192: ten of the larger ones would put a
//! few GiB through a box other jobs share, and the claim (work leaves the
//! workers) does not depend on the size.

use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::routing::get;
use tower::ServiceExt as _;

use super::blocking::{IMAGE_DECODES, run};

fn big_png() -> Vec<u8> {
    let side = 4096u32;
    let image = image::RgbaImage::from_fn(side, side, |x, y| {
        image::Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8, 255])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encodes");
    out.into_inner()
}

async fn median_latency(app: &Router, n: usize) -> Duration {
    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let started = Instant::now();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/quick")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("infallible");
        assert!(response.status().is_success());
        samples.push(started.elapsed());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    samples.sort();
    samples[n / 2]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_ordinary_handler_stays_quick_while_decodes_and_hashes_run() {
    let app: Router = Router::new().route("/quick", get(|| async { "quick" }));
    let idle = median_latency(&app, 40).await;

    let png = std::sync::Arc::new(big_png());
    let mut work = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let png = png.clone();
        work.spawn(async move {
            run(&IMAGE_DECODES, move || {
                crate::storage::transcode::transcode_to_webp(&png).map(|_| ())
            })
            .await
            .map(|_| ())
        });
    }
    for i in 0..20 {
        work.spawn(async move {
            crate::auth::sessions::hash_password_off_thread(format!("password {i}"))
                .await
                .map(|_| ())
                .map_err(|_| super::blocking::BlockingError::Cancelled)
        });
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    let busy = median_latency(&app, 40).await;
    let still_running = !work.is_empty();
    while let Some(done) = work.join_next().await {
        let _ = done.expect("no task panicked");
    }

    assert!(still_running);
    // 2x idle, plus a couple of milliseconds for timer granularity on a
    // shared machine: an async worker held by a decode would cost seconds.
    let allowed = idle * 2 + Duration::from_millis(2);
    assert!(busy <= allowed, "idle {idle:?}, busy {busy:?}");
}
