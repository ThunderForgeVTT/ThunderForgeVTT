//! Spec 127 T054: background loops are supervised: a pass that panics is
//! contained, a loop that ends is restarted with backoff and logged once,
//! and liveness names a loop that has stopped beating.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::panic::{Surface, install_hook, panic_count};
use super::supervisor::{LoopName, Supervisor, restart_count};
use super::test_capture::Capture;

/// Let spawned tasks run up to `d` of paused time.
async fn advance(d: Duration) {
    let step = Duration::from_millis(100);
    let mut gone = Duration::ZERO;
    while gone < d {
        tokio::time::advance(step).await;
        tokio::task::yield_now().await;
        gone += step;
    }
}

#[tokio::test(start_paused = true)]
async fn a_pass_that_panics_is_counted_and_the_next_runs_on_time() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    let supervisor = Supervisor::new();
    let passes = Arc::new(AtomicUsize::new(0));
    let before = panic_count(Surface::Background);
    // The restart count is process-wide; other tests restart this name.
    let restarts_before = restart_count(LoopName::MailSchedule);
    let p = passes.clone();
    supervisor.spawn_periodic(LoopName::MailSchedule, Duration::from_secs(1), move || {
        let p = p.clone();
        async move {
            let n = p.fetch_add(1, Ordering::SeqCst);
            if n == 1 {
                panic!("the second pass blew up");
            }
        }
    });
    advance(Duration::from_millis(4500)).await;
    assert!(passes.load(Ordering::SeqCst) >= 4, "passes kept coming");
    assert_eq!(panic_count(Surface::Background), before + 1);
    assert_eq!(
        restart_count(LoopName::MailSchedule),
        restarts_before,
        "the loop itself never stopped"
    );
    assert!(supervisor.liveness().is_ok());
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn a_loop_that_ends_is_restarted_with_backoff_and_logged_once() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    let capture = Capture::default();
    let _guard = tracing::subscriber::set_default(capture.subscriber());
    let supervisor = Supervisor::new();
    let starts = Arc::new(std::sync::Mutex::new(Vec::<tokio::time::Instant>::new()));
    let before = restart_count(LoopName::DiscordAdjudicator);
    let s = starts.clone();
    supervisor.spawn_loop(
        LoopName::DiscordAdjudicator,
        Duration::from_secs(1),
        move |heartbeat| {
            let s = s.clone();
            async move {
                let n = {
                    let mut starts = s.lock().unwrap();
                    starts.push(tokio::time::Instant::now());
                    starts.len()
                };
                if n <= 4 {
                    return; // ends at once: a failure
                }
                // The fifth start runs and beats.
                loop {
                    heartbeat.beat();
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        },
    );
    advance(Duration::from_secs(20)).await;
    let starts = starts.lock().unwrap().clone();
    assert!(starts.len() >= 5, "{starts:?}");
    let gaps: Vec<u64> = starts
        .windows(2)
        .take(4)
        .map(|w| (w[1] - w[0]).as_millis() as u64 / 100)
        .collect();
    // 1 s, 2 s, 4 s, 8 s (in tenths, within a step of paused time).
    assert_eq!(gaps, vec![10, 20, 40, 80], "{gaps:?}");
    assert_eq!(restart_count(LoopName::DiscordAdjudicator), before + 4);
    let lines: Vec<String> = capture
        .events()
        .iter()
        .map(|e| e.message().to_string())
        .collect();
    let stopped = lines
        .iter()
        .filter(|l| l.contains("background loop stopped"))
        .count();
    let recovered = lines
        .iter()
        .filter(|l| l.contains("background loop recovered"))
        .count();
    assert_eq!((stopped, recovered), (1, 1), "{lines:#?}");
    assert!(supervisor.liveness().is_ok());
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn the_backoff_is_capped_at_a_minute() {
    let supervisor = Supervisor::new();
    let starts = Arc::new(std::sync::Mutex::new(Vec::<tokio::time::Instant>::new()));
    let s = starts.clone();
    supervisor.spawn_loop(LoopName::TelemetryGate, Duration::from_secs(1), move |_| {
        let s = s.clone();
        async move {
            s.lock().unwrap().push(tokio::time::Instant::now());
        }
    });
    advance(Duration::from_secs(400)).await;
    let starts = starts.lock().unwrap().clone();
    let last_gap = starts[starts.len() - 1] - starts[starts.len() - 2];
    assert!(
        last_gap >= Duration::from_secs(59) && last_gap <= Duration::from_secs(61),
        "{last_gap:?}"
    );
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn a_loop_without_a_heartbeat_past_its_stall_window_fails_liveness() {
    let supervisor = Supervisor::new();
    // Beats once, then hangs without beating.
    supervisor.spawn_loop(
        LoopName::DndbeyondWorker,
        Duration::from_secs(10),
        |heartbeat| async move {
            heartbeat.beat();
            std::future::pending::<()>().await;
        },
    );
    advance(Duration::from_secs(60)).await;
    assert!(supervisor.liveness().is_ok(), "inside stall_after (120 s)");
    advance(Duration::from_secs(70)).await;
    assert_eq!(supervisor.liveness(), Err(vec![LoopName::DndbeyondWorker]));
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn a_loop_restarting_inside_its_backoff_passes_liveness_until_the_window() {
    let supervisor = Supervisor::new();
    supervisor.spawn_loop(LoopName::EventDelivery, Duration::from_secs(1), |_| async {
    });
    advance(Duration::from_secs(30)).await;
    assert!(
        supervisor.liveness().is_ok(),
        "failing, but for less than stall_after"
    );
    advance(Duration::from_secs(100)).await;
    assert_eq!(supervisor.liveness(), Err(vec![LoopName::EventDelivery]));
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn a_finite_job_that_is_done_never_fails_liveness() {
    let supervisor = Supervisor::new();
    supervisor.spawn_finite(LoopName::ContentHashBackfill, async {});
    advance(Duration::from_secs(600)).await;
    assert!(supervisor.liveness().is_ok());
    assert_eq!(restart_count(LoopName::ContentHashBackfill), 0);
    supervisor.stop_all();
}

#[tokio::test(start_paused = true)]
async fn after_shutdown_nothing_restarts() {
    let supervisor = Supervisor::new();
    let starts = Arc::new(AtomicUsize::new(0));
    let s = starts.clone();
    supervisor.spawn_loop(LoopName::PresenceSweep, Duration::from_secs(1), move |_| {
        let s = s.clone();
        async move {
            s.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    advance(Duration::from_secs(1)).await;
    supervisor.stop_all();
    let at_stop = starts.load(Ordering::SeqCst);
    advance(Duration::from_secs(120)).await;
    assert_eq!(starts.load(Ordering::SeqCst), at_stop);
}

#[test]
fn every_loop_has_a_label() {
    let names: Vec<&str> = LoopName::ALL.iter().map(|l| l.as_str()).collect();
    assert_eq!(names.len(), 14);
    assert!(names.contains(&"event_delivery"));
    assert!(names.contains(&"content_hash_backfill"));
}
