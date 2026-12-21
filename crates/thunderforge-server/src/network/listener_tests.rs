//! Spec 109 US5 (T047): the wake on commit, against a real database.
//!
//! - A committed event reaches a subscriber without waiting for the timer.
//! - With the listener gone, every event still arrives, in order, by the
//!   poll: whether it never connected or its connection is killed mid-stream.
//! - SC-008's measurement (ignored; run it by name, see `measure_sc008`).

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;
use std::time::Instant;
use thunderforge_pg_sockets::WorldRouter;
use uuid::Uuid;

/// Long enough that only a wake can deliver inside a test's deadline.
const SLOW_TIMER: Duration = Duration::from_secs(3);

struct Harness {
    pool: sqlx::PgPool,
    world_id: Uuid,
    owner_id: Uuid,
    rx: broadcast::Receiver<WorldEvent>,
    metrics: Arc<DeliveryMetrics>,
    delivery: Delivery,
}

impl Harness {
    /// A world, a subscriber to it, and a delivery loop polling every
    /// `interval`, woken through `wake` if given. Returns once the loop has
    /// polled, and, if `connects`, once the listener has connected.
    async fn start(interval: Duration, wake: Option<PgConnectOptions>, connects: bool) -> Self {
        let pool = test_app_state().pg;
        let mut setup = test_db();
        let owner_id = insert_test_user(&mut setup);
        let world_id = insert_test_world(&mut setup, owner_id);

        let router: SharedWorldRouter<WorldEvent> = Arc::new(WorldRouter::new());
        let rx = router.subscribe(world_id);
        let metrics = Arc::new(DeliveryMetrics::default());
        let cfg = DeliveryConfig {
            poll_interval: interval,
            ..DeliveryConfig::default()
        };
        let delivery = start_delivery(
            pool.clone(),
            router,
            metrics.clone(),
            cfg,
            wake,
            Arc::default(),
        );

        // The connect's own wake is the sign the listener is in place.
        let need_wakes = u64::from(connects);
        wait_until("the loop's first poll and the listener's connect", || {
            metrics.polls.load(Ordering::Relaxed) >= 1
                && metrics.wakes.load(Ordering::Relaxed) >= need_wakes
        })
        .await;

        Self {
            pool,
            world_id,
            owner_id,
            rx,
            metrics,
            delivery,
        }
    }

    /// Commit one event in this world (autocommit; the trigger notifies).
    async fn commit(&self, code: i32) -> i64 {
        sqlx::query_scalar!(
            "INSERT INTO world_events
             (world_id, event_code, schema_version, created_at, updated_at,
              created_by, updated_by)
             VALUES ($1, $2, 1, now(), now(), $3, $3)
             RETURNING id",
            self.world_id,
            code,
            self.owner_id,
        )
        .fetch_one(&self.pool)
        .await
        .expect("insert a world event")
    }

    /// The next event for this world, within `within`.
    async fn next(&mut self, within: Duration) -> Option<WorldEvent> {
        tokio::time::timeout(within, self.rx.recv())
            .await
            .ok()
            .map(|r| r.expect("the subscriber lagged or the router closed"))
    }

    /// Commit, then time until the subscriber has it.
    async fn round_trip(&mut self, code: i32) -> Duration {
        let started = Instant::now();
        let id = self.commit(code).await;
        let event = self
            .next(Duration::from_secs(10))
            .await
            .expect("the event never arrived");
        assert_eq!(event.id, id, "the event that arrived is the one committed");
        started.elapsed()
    }

    async fn stop(self) {
        let _ = self.delivery.stop.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), self.delivery.task).await;
        if let Some(listener) = self.delivery.listener {
            let _ = tokio::time::timeout(Duration::from_secs(5), listener).await;
        }
    }
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        sleep(Duration::from_millis(10)).await;
    }
}

/// The test database's connection, named so this test alone can find it.
fn named_options(pool: &sqlx::PgPool, name: &str) -> PgConnectOptions {
    (*pool.connect_options()).clone().application_name(name)
}

/// Options for a listener that can never connect: nothing listens on port 1.
fn unreachable_options() -> PgConnectOptions {
    PgConnectOptions::new()
        .host("127.0.0.1")
        .port(1)
        .username("nobody")
        .database("nothing")
}

async fn listener_pids(pool: &sqlx::PgPool, name: &str) -> Vec<i32> {
    sqlx::query_scalar!(
        "SELECT pid AS \"pid!\" FROM pg_stat_activity WHERE application_name = $1",
        name
    )
    .fetch_all(pool)
    .await
    .expect("read pg_stat_activity")
}

/// Acceptance scenario 1: with the wake, a committed event reaches the
/// subscriber well before the timer would have polled for it.
///
/// The timer is 3 s here, so an arrival inside 1 s can only be the wake. The
/// same commit with no listener takes the timer's wait, which the second half
/// shows, so the bound is measuring the wake and not a fast machine.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_committed_event_arrives_before_the_timer_would_deliver_it() {
    let pool = test_app_state().pg;
    let mut woken = Harness::start(SLOW_TIMER, Some(wake_options(&pool)), true).await;
    let mut times = Vec::new();
    for code in 0..5 {
        times.push(woken.round_trip(7000 + code).await);
    }
    assert!(
        woken.metrics.wakes.load(Ordering::Relaxed) >= 5,
        "every commit woke the loop"
    );
    woken.stop().await;
    times.sort();
    let median = times[times.len() / 2];
    assert!(
        median < Duration::from_secs(1),
        "with the wake a commit should arrive well inside the 3 s timer; \
         median {median:?} of {times:?}"
    );

    // The control: no listener, so the commit waits for the timer.
    let mut timed = Harness::start(SLOW_TIMER, None, false).await;
    // Line up just after a poll so the wait is most of the interval.
    let polls = timed.metrics.polls.load(Ordering::Relaxed);
    wait_until("a fresh poll", || {
        timed.metrics.polls.load(Ordering::Relaxed) > polls
    })
    .await;
    let slow = timed.round_trip(7100).await;
    timed.stop().await;
    assert!(
        slow > Duration::from_secs(1),
        "without a listener the event should wait for the timer, but arrived in {slow:?}: \
         something other than the wake is delivering early"
    );
}

/// Acceptance scenario 2, the listener never connects: the server keeps
/// delivering every event, in order, on the timer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_listener_every_event_still_arrives_in_order() {
    let mut h = Harness::start(
        Duration::from_millis(100),
        Some(unreachable_options()),
        false,
    )
    .await;

    let mut committed = Vec::new();
    for code in 0..20 {
        committed.push(h.commit(7200 + code).await);
    }
    let mut seen = Vec::new();
    while seen.len() < committed.len() {
        match h.next(Duration::from_secs(5)).await {
            Some(event) => seen.push(event.id),
            None => break,
        }
    }

    assert_eq!(seen, committed, "every event, once, in commit order");
    assert_eq!(
        h.metrics.wakes.load(Ordering::Relaxed),
        0,
        "nothing woke the loop: the timer delivered all of it"
    );
    assert!(
        !h.delivery.listener.as_ref().unwrap().is_finished(),
        "a listener that cannot connect keeps retrying; it neither panics nor gives up"
    );
    h.stop().await;
}

/// Acceptance scenario 2, the listener's connection is killed mid-stream:
/// events committed before, during and after the drop all arrive, in order,
/// and the listener reconnects and wakes the loop again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_listener_misses_nothing_and_reconnects() {
    let pool = test_app_state().pg;
    let name = format!("tf-wake-test-{}", Uuid::new_v4().simple());
    let mut h = Harness::start(
        Duration::from_millis(100),
        Some(named_options(&pool, &name)),
        true,
    )
    .await;

    let before = listener_pids(&pool, &name).await;
    assert_eq!(before.len(), 1, "one listening connection: {before:?}");

    let mut committed = Vec::new();
    for code in 0..5 {
        committed.push(h.commit(7300 + code).await);
    }

    sqlx::query_scalar!("SELECT pg_terminate_backend($1)", before[0])
        .fetch_one(&pool)
        .await
        .expect("terminate the listener's backend");
    for code in 5..15 {
        committed.push(h.commit(7300 + code).await);
    }

    // The listener comes back on a new backend.
    let deadline = Instant::now() + Duration::from_secs(15);
    let after = loop {
        let pids = listener_pids(&pool, &name).await;
        if pids.len() == 1 && pids[0] != before[0] {
            break pids;
        }
        assert!(
            Instant::now() < deadline,
            "the listener did not reconnect: {pids:?}"
        );
        sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(after.len(), 1, "still one listening connection");

    for code in 15..20 {
        committed.push(h.commit(7300 + code).await);
    }

    let mut seen = Vec::new();
    while seen.len() < committed.len() {
        match h.next(Duration::from_secs(5)).await {
            Some(event) => seen.push(event.id),
            None => break,
        }
    }
    assert_eq!(seen, committed, "every event, once, in commit order");

    // Woken again after the reconnect, not only by the timer.
    let wakes = h.metrics.wakes.load(Ordering::Relaxed);
    h.round_trip(7400).await;
    assert!(
        h.metrics.wakes.load(Ordering::Relaxed) > wakes,
        "a commit after the reconnect woke the loop"
    );
    h.stop().await;
}

/// The listener holds its connection outside the request pool: on a request
/// pool of one, with the listener connected, requests still get that one
/// connection, and the database sees exactly one listening backend.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_listener_takes_no_connection_from_the_request_pool() {
    let pool = crate::test_support::test_pool_of(1);
    let name = format!("tf-wake-test-{}", Uuid::new_v4().simple());
    let router: SharedWorldRouter<WorldEvent> = Arc::new(WorldRouter::new());
    let metrics = Arc::new(DeliveryMetrics::default());
    let delivery = start_delivery(
        pool.clone(),
        router,
        metrics.clone(),
        DeliveryConfig::default(),
        Some(named_options(&pool, &name)),
        Arc::default(),
    );
    wait_until("the listener's connect", || {
        metrics.wakes.load(Ordering::Relaxed) >= 1
    })
    .await;

    for _ in 0..10 {
        let conn = tokio::time::timeout(Duration::from_secs(2), pool.acquire())
            .await
            .expect("the request pool's only connection is not the listener's")
            .expect("acquire");
        drop(conn);
        sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(listener_pids(&pool, &name).await.len(), 1);

    let _ = delivery.stop.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(5), delivery.task).await;
    if let Some(listener) = delivery.listener {
        let _ = tokio::time::timeout(Duration::from_secs(5), listener).await;
    }
}

/// Spec 123 T009: the Discord companion's requests wake the adjudication
/// loop through the same listening connection, not a second one, and a world
/// event does not wake it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_one_listener_also_wakes_the_discord_requests_loop() {
    let pool = test_app_state().pg;
    let name = format!("tf-wake-test-{}", Uuid::new_v4().simple());
    let router: SharedWorldRouter<WorldEvent> = Arc::new(WorldRouter::new());
    let metrics = Arc::new(DeliveryMetrics::default());
    let discord = Arc::new(Notify::new());
    let delivery = start_delivery_waking(
        pool.clone(),
        router,
        metrics.clone(),
        DeliveryConfig {
            poll_interval: SLOW_TIMER,
            ..DeliveryConfig::default()
        },
        Some(named_options(&pool, &name)),
        Arc::default(),
        Some(discord.clone()),
    );
    let within = |d: u64| tokio::time::timeout(Duration::from_millis(d), discord.notified());

    // The connect wakes both loops: whatever was asked meanwhile is decided.
    assert!(
        within(10_000).await.is_ok(),
        "the connect wakes the Discord loop"
    );
    assert_eq!(
        listener_pids(&pool, &name).await.len(),
        1,
        "one listening connection"
    );

    // A world event wakes delivery, not the Discord loop.
    let mut setup = test_db();
    let owner = insert_test_user(&mut setup);
    let world = insert_test_world(&mut setup, owner);
    sqlx::query!(
        "INSERT INTO world_events (world_id, event_code, schema_version, created_at, updated_at,
                                   created_by, updated_by)
         VALUES ($1, 7500, 1, now(), now(), $2, $2)",
        world,
        owner,
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        within(500).await.is_err(),
        "a world event must not wake the Discord loop"
    );

    sqlx::query!("SELECT pg_notify($1, 'x')", DISCORD_REQUESTS_CHANNEL)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        within(5_000).await.is_ok(),
        "a request's notification wakes the Discord loop"
    );
    assert_eq!(listener_pids(&pool, &name).await.len(), 1, "still one");

    let _ = delivery.stop.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(5), delivery.task).await;
    if let Some(listener) = delivery.listener {
        let _ = tokio::time::timeout(Duration::from_secs(5), listener).await;
    }
}

/// SC-008: the median commit → receipt time, with the wake and with the timer
/// alone, at the production 100 ms interval. Ignored because it measures
/// rather than asserts; run it with
/// `cargo test -p thunderforge-server --lib measure_sc008 -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a measurement (spec 109 T049), not a check"]
async fn measure_sc008() {
    const SAMPLES: usize = 200;
    let pool = test_app_state().pg;

    async fn sample(h: &mut Harness, base: i32) -> Vec<Duration> {
        let mut times = Vec::with_capacity(SAMPLES);
        for i in 0..SAMPLES {
            times.push(h.round_trip(base + i as i32).await);
            // Spread the commits across the timer's phase. A fixed pause
            // would lock each commit to the same point after a poll (each
            // sample ends just after one), so step it through 0-99 ms.
            sleep(Duration::from_millis((i as u64 * 37) % 100)).await;
        }
        times.sort();
        times
    }
    fn report(label: &str, times: &[Duration]) {
        let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
        eprintln!(
            "SC-008 {label}: n={} median={:.1}ms p90={:.1}ms p99={:.1}ms max={:.1}ms",
            times.len(),
            at(0.5).as_secs_f64() * 1000.0,
            at(0.9).as_secs_f64() * 1000.0,
            at(0.99).as_secs_f64() * 1000.0,
            times[times.len() - 1].as_secs_f64() * 1000.0,
        );
    }

    let mut woken =
        Harness::start(Duration::from_millis(100), Some(wake_options(&pool)), true).await;
    let with_wake = sample(&mut woken, 8000).await;
    woken.stop().await;

    let mut timed = Harness::start(Duration::from_millis(100), None, false).await;
    let timer_only = sample(&mut timed, 9000).await;
    timed.stop().await;

    report("with the wake", &with_wake);
    report("timer only", &timer_only);
    assert!(with_wake[SAMPLES / 2] < Duration::from_millis(100));
}
