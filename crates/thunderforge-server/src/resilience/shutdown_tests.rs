//! Spec 127 T062: the startup wait for the database, and the shutdown token
//! that cuts it short.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use super::shutdown::{ShutdownToken, WaitError, wait_for_database};

fn tenths(d: Duration) -> u64 {
    (d.as_millis() as u64 + 50) / 100
}

#[tokio::test(start_paused = true)]
async fn a_database_that_answers_on_the_fourth_try_is_waited_for_with_backoff() {
    let token = ShutdownToken::new();
    let tries = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let t = tries.clone();
    let result = wait_for_database(Duration::from_secs(60), &token, move || {
        let t = t.clone();
        async move {
            let n = {
                let mut tries = t.lock().unwrap();
                tries.push(Instant::now());
                tries.len()
            };
            if n <= 3 {
                Err(format!("refused {n}"))
            } else {
                Ok(n)
            }
        }
    })
    .await;
    assert_eq!(result.ok(), Some(4));
    let tries = tries.lock().unwrap().clone();
    let gaps: Vec<u64> = tries.windows(2).map(|w| tenths(w[1] - w[0])).collect();
    assert_eq!(gaps, vec![5, 10, 20]);
}

#[tokio::test(start_paused = true)]
async fn a_database_that_never_answers_ends_the_wait_with_the_last_error() {
    let token = ShutdownToken::new();
    let started = Instant::now();
    let tries = Arc::new(Mutex::new(0u32));
    let t = tries.clone();
    let result: Result<(), _> = wait_for_database(Duration::from_secs(60), &token, move || {
        let t = t.clone();
        async move {
            let mut n = t.lock().unwrap();
            *n += 1;
            Err(format!("connection refused (try {})", *n))
        }
    })
    .await;
    let waited = started.elapsed();
    let tries = *tries.lock().unwrap();
    match result {
        Err(WaitError::TimedOut(last)) => {
            assert_eq!(last, format!("connection refused (try {tries})"));
        }
        other => panic!("expected a timeout, got {other:?}"),
    }
    assert!(
        waited >= Duration::from_secs(60) && waited <= Duration::from_secs(66),
        "{waited:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_signal_during_the_wait_ends_it_at_once() {
    let token = ShutdownToken::new();
    let cancel = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        cancel.cancel();
    });
    let started = Instant::now();
    let result: Result<(), WaitError<String>> =
        wait_for_database(Duration::from_secs(60), &token, || async {
            Err("refused".to_string())
        })
        .await;
    assert!(matches!(result, Err(WaitError::Cancelled)), "{result:?}");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_cancelled_token_is_seen_by_every_clone() {
    let token = ShutdownToken::new();
    let other = token.clone();
    assert!(!other.is_cancelled());
    token.cancel();
    assert!(other.is_cancelled());
    tokio::time::timeout(Duration::from_millis(100), other.cancelled())
        .await
        .expect("resolves at once");
}

#[test]
fn the_window_reads_the_environment() {
    assert_eq!(
        super::shutdown::startup_wait_from(|_| None),
        Duration::from_secs(60)
    );
    assert_eq!(
        super::shutdown::startup_wait_from(|_| Some("5".into())),
        Duration::from_secs(5)
    );
}
