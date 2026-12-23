//! Spec 127 T009: blocking work off the async workers, bounded by its
//! semaphore, its panics contained, and a stack big enough for deep input.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;

use super::blocking::{run, run_with_stack};
use super::panic::{Surface, install_hook, panic_count};

#[tokio::test]
async fn a_panicking_job_is_an_error_counted_as_blocking() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    static SEM: Semaphore = Semaphore::const_new(1);
    let before = panic_count(Surface::Blocking);
    let out: Result<u32, _> = run(&SEM, || panic!("decode blew up")).await;
    assert!(out.is_err());
    assert_eq!(panic_count(Surface::Blocking), before + 1);
    // The permit came back: the next job runs.
    assert_eq!(run(&SEM, || 5).await.ok(), Some(5));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_semaphore_bounds_how_many_run_at_once() {
    static SEM: Semaphore = Semaphore::const_new(2);
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let mut jobs = Vec::new();
    for _ in 0..6 {
        let running = running.clone();
        let most = most.clone();
        jobs.push(tokio::spawn(async move {
            run(&SEM, move || {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                running.fetch_sub(1, Ordering::SeqCst);
            })
            .await
        }));
    }
    for job in jobs {
        job.await.expect("join").expect("ran");
    }
    assert_eq!(most.load(Ordering::SeqCst), 2, "at most two at once");
}

/// Recursion deep enough to overflow tokio's 2 MiB blocking stack.
fn recurse(n: u32) -> u64 {
    let pad = std::hint::black_box([n as u8; 512]);
    if n == 0 {
        return pad[0] as u64;
    }
    recurse(n - 1) + std::hint::black_box(pad[1] as u64)
}

#[tokio::test]
async fn run_with_stack_survives_recursion_that_overflows_a_blocking_thread() {
    // ~600 bytes a frame x 6 000 frames ~ 3.6 MiB: over 2 MiB, under 8 MiB.
    let out = run_with_stack(8 << 20, || recurse(6_000)).await;
    assert!(out.is_ok());
}
