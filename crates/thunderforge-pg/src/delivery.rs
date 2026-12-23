//! Keep asking the database what is new, forever, and never die quietly.
//!
//! The loop itself is three lines of logic. Everything interesting here is
//! about what happens when the thing it calls misbehaves, because that is the
//! part that had no tests and the part that broke.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use thunderforge_pg_sockets::{Relay, Stamped};

/// Where rows come from.
///
/// Deliberately **blocking**: the server's implementation blocks its thread
/// on the pool's runtime. Saying so in the type is what stops the loop from
/// calling it on an async worker thread by accident — which is exactly what
/// the server used to do.
pub trait EventSource: Send + Sync + 'static {
    type Row: Stamped + Send + 'static;

    /// Rows with `id > after`, ascending, bounded by some batch limit, and
    /// the source's own clock as of that read.
    fn poll(&self, after: i64) -> Result<Polled<Self::Row>, String>;

    /// The newest id that exists, or `None` if that cannot be read right now.
    fn high_water(&self) -> Option<i64>;
}

/// One poll's rows, and the time *by the clock that stamped them* at which
/// they were read.
///
/// The cursor may pass a row only once it is older than
/// [`thunderforge_pg_sockets::COMMIT_GRACE`]. A row's age is "now" minus its
/// `created_at`, and the two must come from the same clock: `created_at` is
/// written by the database, so "now" is read from the database too, in the
/// query that fetched the rows. Taking it from this host's clock instead let
/// skew between the two hosts eat the grace window (or stretch it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Polled<R> {
    pub rows: Vec<R>,
    /// The source's clock when the rows were read. Must not be later than the
    /// moment the read's snapshot was taken, or a row could look settled
    /// before it is.
    pub now: chrono::NaiveDateTime,
}

/// Where rows go.
pub trait EventSink: Send + Sync + 'static {
    type Row;

    /// Deliver one row; return how many subscribers it reached.
    fn publish(&self, row: Self::Row) -> usize;

    /// Drop any fan-out state nobody is listening to. Called once per pass.
    fn reap(&self) -> usize {
        0
    }
}

/// Counters that make a stall visible from outside the process.
///
/// `sent` alone is ambiguous when it stops: either nothing is being written,
/// or the loop reading it has died. Those are opposite faults in opposite
/// halves of the system. [`DeliveryMetrics::polls`] is what separates them,
/// and it exists because telling them apart once required attaching to a
/// frozen process.
#[derive(Debug, Default)]
pub struct DeliveryMetrics {
    /// Completed poll attempts, successful or not. Liveness of the loop.
    pub polls: AtomicU64,
    /// Rows handed to the sink.
    pub sent: AtomicU64,
    /// Rows that reached nobody. Ordinary, not a fault.
    pub dropped: AtomicU64,
    /// Polls that returned an error.
    pub errors: AtomicU64,
    /// Polls that panicked. Any non-zero value is a bug worth chasing.
    pub panics: AtomicU64,
    /// Polls abandoned for exceeding [`DeliveryConfig::poll_timeout`].
    pub timeouts: AtomicU64,
    /// Where the cursor has settled.
    pub cursor: AtomicI64,
    /// Polls started early by a wake rather than by the timer.
    pub wakes: AtomicU64,
}

/// Timings for the loop.
#[derive(Debug, Clone, Copy)]
pub struct DeliveryConfig {
    /// How long to wait between polls.
    pub poll_interval: Duration,
    /// How long a single poll may take before it is abandoned.
    ///
    /// A blocking query has no deadline of its own: a connection whose peer
    /// has vanished can leave a read outstanding indefinitely, and a loop that
    /// waits on it stops forever without logging anything. Abandoning the wait
    /// keeps delivery alive at the cost of leaking the blocking thread the
    /// stuck query is on — a trade worth making, because a leaked thread is
    /// visible and recoverable and a silently dead backplane is neither.
    pub poll_timeout: Duration,
    /// The least time between two polls, however often the loop is woken.
    ///
    /// A wake ([`run_delivery_woken`]) skips the rest of `poll_interval`, so
    /// without a floor a storm of commits would turn into back-to-back polls,
    /// each holding a pooled connection. Wakes that land inside the gap
    /// coalesce into the one poll that follows it.
    pub wake_gap: Duration,
}

impl Default for DeliveryConfig {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_millis(100),
            poll_timeout: Duration::from_secs(15),
            wake_gap: Duration::from_millis(10),
        }
    }
}

/// Establish the starting cursor, waiting for the database if it is not ready.
///
/// Never guesses. Starting from 0 replays the whole table to every client;
/// starting from `i64::MAX` delivers nothing ever, which is a real bug this
/// codebase has already shipped once.
async fn wait_for_high_water<S: EventSource>(source: &Arc<S>, cfg: &DeliveryConfig) -> i64 {
    loop {
        let probe = source.clone();
        let result = tokio::task::spawn_blocking(move || probe.high_water())
            .await
            .unwrap_or(None);
        if let Some(id) = result {
            return id;
        }
        tokio::time::sleep(cfg.poll_interval.max(Duration::from_millis(500))).await;
    }
}

/// Run the delivery loop until the task is dropped, polling on the timer only.
///
/// Returns only if `stop` is signalled, which exists for tests; in the server
/// this never returns.
pub async fn run_delivery<S, K>(
    source: Arc<S>,
    sink: Arc<K>,
    metrics: Arc<DeliveryMetrics>,
    cfg: DeliveryConfig,
    stop: tokio::sync::watch::Receiver<bool>,
) where
    S: EventSource,
    K: EventSink<Row = S::Row>,
{
    // Nobody holds this, so nothing ever wakes the loop: the timer alone.
    let never = Arc::new(tokio::sync::Notify::new());
    run_delivery_woken(source, sink, metrics, cfg, stop, never).await;
}

/// Run the delivery loop, polling on the timer and whenever `wake` is
/// notified (spec 109 US5).
///
/// A wake only shortens the wait before the next poll. What is delivered, in
/// what order and from which cursor is exactly what the timer would have
/// delivered, so a wake that never comes costs latency and nothing else.
/// `Notify` keeps one permit, so a wake that lands while a poll is running is
/// not lost: the next wait returns at once (after [`DeliveryConfig::wake_gap`]).
pub async fn run_delivery_woken<S, K>(
    source: Arc<S>,
    sink: Arc<K>,
    metrics: Arc<DeliveryMetrics>,
    cfg: DeliveryConfig,
    mut stop: tokio::sync::watch::Receiver<bool>,
    wake: Arc<tokio::sync::Notify>,
) where
    S: EventSource,
    K: EventSink<Row = S::Row>,
{
    let start_after = wait_for_high_water(&source, &cfg).await;
    let mut relay = Relay::new(start_after);
    metrics.cursor.store(relay.cursor(), Ordering::Relaxed);
    let mut error_log = ErrorLog::default();

    loop {
        if *stop.borrow_and_update() {
            return;
        }

        let cursor = relay.cursor();
        let polling = source.clone();
        // On a blocking thread, always. The call blocks on a connection
        // checkout and then on a socket, and doing that on a runtime worker
        // stalls every other task scheduled there.
        let handle = tokio::task::spawn_blocking(move || polling.poll(cursor));

        let outcome = tokio::time::timeout(cfg.poll_timeout, handle).await;

        // Counted before interpreting the result: this number answers "is the
        // loop still running", which is a different question from "did the
        // query work".
        metrics.polls.fetch_add(1, Ordering::Relaxed);

        match outcome {
            Ok(Ok(Ok(polled))) => {
                error_log.clear();
                // Aged by the clock that stamped the rows, never this host's
                // (see [`Polled`]).
                let publish = relay.absorb(polled.rows, polled.now);
                metrics.cursor.store(relay.cursor(), Ordering::Relaxed);

                for row in publish {
                    let reached = sink.publish(row);
                    metrics.sent.fetch_add(1, Ordering::Relaxed);
                    if reached == 0 {
                        // Nobody has this world open. The row is already
                        // durable; this was the live nudge, not the record.
                        metrics.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }

                sink.reap();
            }
            Ok(Ok(Err(message))) => {
                metrics.errors.fetch_add(1, Ordering::Relaxed);
                // Spec 127 T061: why, once a minute at most.
                error_log.record(tokio::time::Instant::now(), &message);
            }
            Ok(Err(_join_error)) => {
                // The poll panicked. Before this loop existed as its own
                // thing, a panic on the polling path ended the delivery task
                // outright: no restart, no error, the backplane simply gone
                // while the process stayed up and healthy-looking.
                metrics.panics.fetch_add(1, Ordering::Relaxed);
            }
            Err(_elapsed) => {
                // The poll is still running and may never finish. We stop
                // waiting on it rather than letting one stuck query end live
                // delivery for every player on the server.
                metrics.timeouts.fetch_add(1, Ordering::Relaxed);
            }
        }

        // The gap first, then whichever comes sooner: the rest of the
        // interval, or a wake. The timer stays the net: with no wakes at all
        // the loop polls every `poll_interval`, exactly as before.
        let gap = cfg.wake_gap.min(cfg.poll_interval);
        tokio::time::sleep(gap).await;
        tokio::select! {
            _ = tokio::time::sleep(cfg.poll_interval - gap) => {}
            _ = wake.notified() => {
                metrics.wakes.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Spec 127 T061: a failing poll's message, logged at most once a minute.
///
/// A poll that fails fails on every pass (ten a second), so logging each
/// would bury the log; logging none (as before) left an operator a rising
/// error count and no reason. The first failure is logged with its message;
/// later ones inside the minute are only counted, and the first failure
/// after the minute logs a summary with how many went unsaid.
/// `DeliveryMetrics::errors` still counts every one.
#[derive(Debug, Default)]
pub struct ErrorLog {
    window_start: Option<tokio::time::Instant>,
    suppressed: u64,
}

impl ErrorLog {
    const WINDOW: Duration = Duration::from_secs(60);

    /// Note one failed poll at `now`.
    pub fn record(&mut self, now: tokio::time::Instant, message: &str) {
        match self.window_start {
            Some(start) if now.duration_since(start) < Self::WINDOW => {
                self.suppressed += 1;
            }
            Some(_) => {
                tracing::warn!(
                    suppressed = self.suppressed,
                    "event delivery poll still failing: {message} ({} more in the last minute)",
                    self.suppressed
                );
                self.window_start = Some(now);
                self.suppressed = 0;
            }
            None => {
                tracing::warn!("event delivery poll failed: {message}");
                self.window_start = Some(now);
                self.suppressed = 0;
            }
        }
    }

    /// A poll succeeded: the next failure is news again.
    pub fn clear(&mut self) {
        self.window_start = None;
        self.suppressed = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use thunderforge_pg_sockets::RowStamp;

    /// A source whose behaviour each test dictates.
    struct Scripted {
        /// What `poll` should do, consumed one entry per call; the last entry
        /// repeats once exhausted.
        script: Mutex<Vec<Behaviour>>,
        calls: AtomicU64,
    }

    #[derive(Clone)]
    enum Behaviour {
        Rows(Vec<RowStamp>),
        /// Rows, read at this time by the source's clock.
        RowsAt(Vec<RowStamp>, chrono::NaiveDateTime),
        Fail,
        Panic,
        Hang,
    }

    impl Scripted {
        fn new(script: Vec<Behaviour>) -> Arc<Self> {
            Arc::new(Self {
                script: Mutex::new(script),
                calls: AtomicU64::new(0),
            })
        }
    }

    impl EventSource for Scripted {
        type Row = RowStamp;

        fn poll(&self, after: i64) -> Result<Polled<Self::Row>, String> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) as usize;
            let script = self.script.lock().unwrap();
            let behaviour = script
                .get(n)
                .or_else(|| script.last())
                .cloned()
                .unwrap_or(Behaviour::Rows(Vec::new()));
            drop(script);

            let window = |rows: Vec<RowStamp>| -> Vec<RowStamp> {
                rows.into_iter().filter(|r| r.id > after).take(8).collect()
            };
            match behaviour {
                Behaviour::Rows(rows) => Ok(Polled {
                    rows: window(rows),
                    now: chrono::Utc::now().naive_utc(),
                }),
                Behaviour::RowsAt(rows, now) => Ok(Polled {
                    rows: window(rows),
                    now,
                }),
                Behaviour::Fail => Err("database went away".into()),
                Behaviour::Panic => panic!("the poll panicked"),
                Behaviour::Hang => {
                    // Long enough to blow well past `poll_timeout` (50ms in
                    // these tests), short enough that the test binary exits.
                    //
                    // Deliberately not an unbounded sleep. Abandoning the
                    // *wait* does not cancel the blocking task — nothing can —
                    // and tokio joins outstanding blocking tasks at shutdown,
                    // so `sleep(an hour)` here hangs the entire test run
                    // rather than failing it. That is the same property the
                    // production loop documents when it trades a leaked
                    // thread for a live backplane; in a test it buys a hung
                    // CI job instead of an outage.
                    std::thread::sleep(Duration::from_millis(400));
                    Ok(Polled {
                        rows: Vec::new(),
                        now: chrono::Utc::now().naive_utc(),
                    })
                }
            }
        }

        fn high_water(&self) -> Option<i64> {
            Some(0)
        }
    }

    #[derive(Default)]
    struct Collecting {
        seen: Mutex<Vec<i64>>,
    }

    impl EventSink for Collecting {
        type Row = RowStamp;

        fn publish(&self, row: Self::Row) -> usize {
            self.seen.lock().unwrap().push(row.id);
            1
        }
    }

    fn settled(id: i64) -> RowStamp {
        RowStamp {
            id,
            created_at: chrono::Utc::now().naive_utc() - chrono::Duration::seconds(60),
        }
    }

    /// Drive the loop for a bounded number of passes, then stop it.
    async fn run_for(
        source: Arc<Scripted>,
        sink: Arc<Collecting>,
        passes: u64,
    ) -> Arc<DeliveryMetrics> {
        let metrics = Arc::new(DeliveryMetrics::default());
        let (tx, rx) = tokio::sync::watch::channel(false);
        let cfg = DeliveryConfig {
            poll_interval: Duration::from_millis(10),
            poll_timeout: Duration::from_millis(50),
            wake_gap: Duration::from_millis(1),
        };

        let task = tokio::spawn(run_delivery(source, sink, metrics.clone(), cfg, rx));

        // Wait for the loop to make the requested progress rather than
        // sleeping a guessed duration.
        // Never wait indefinitely: a delivery loop that has stopped is exactly
        // what these tests exist to catch, and catching it as a hung test
        // binary would tell a reader nothing about what broke.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while metrics.polls.load(Ordering::Relaxed) < passes {
            assert!(
                std::time::Instant::now() < deadline,
                "the delivery loop stopped: only {} of {passes} polls completed",
                metrics.polls.load(Ordering::Relaxed)
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let _ = tx.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        metrics
    }

    /// Spec 127 T056: what the server's log captures, as text.
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Captured {
        fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync + use<> {
            let out = self.clone();
            tracing_subscriber::fmt()
                .with_writer(move || out.clone())
                .with_ansi(false)
                .finish()
        }
        fn lines(&self) -> Vec<String> {
            String::from_utf8_lossy(&self.0.lock().unwrap())
                .lines()
                .map(str::to_string)
                .collect()
        }
    }

    /// Spec 127 T056: a poll that keeps failing says why once, not 100 times,
    /// and the count still sees every failure.
    #[test]
    fn repeated_poll_errors_are_logged_once_and_all_counted() {
        let captured = Captured::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let metrics = tracing::subscriber::with_default(captured.subscriber(), || {
            rt.block_on(run_for(
                Scripted::new(vec![Behaviour::Fail]),
                Arc::new(Collecting::default()),
                100,
            ))
        });
        assert!(metrics.errors.load(Ordering::Relaxed) >= 100);
        let lines: Vec<String> = captured
            .lines()
            .into_iter()
            .filter(|l| l.contains("database went away"))
            .collect();
        assert_eq!(lines.len(), 1, "logged once within the minute: {lines:?}");
        assert!(lines[0].contains("WARN"), "{lines:?}");
    }

    /// Spec 127 T056: after a minute, one summary line with how many were
    /// left unsaid.
    #[test]
    fn a_minute_later_one_summary_line_carries_the_suppressed_count() {
        let captured = Captured::default();
        tracing::subscriber::with_default(captured.subscriber(), || {
            let mut log = ErrorLog::default();
            let t0 = tokio::time::Instant::now();
            for i in 0..100 {
                log.record(t0 + Duration::from_millis(i * 10), "database went away");
            }
            log.record(t0 + Duration::from_secs(61), "database went away");
        });
        let lines: Vec<String> = captured
            .lines()
            .into_iter()
            .filter(|l| l.contains("database went away"))
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("99"), "the suppressed count: {lines:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rows_are_published_once_each() {
        let source = Scripted::new(vec![Behaviour::Rows(vec![
            settled(1),
            settled(2),
            settled(3),
        ])]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 4).await;

        assert_eq!(*sink.seen.lock().unwrap(), vec![1, 2, 3]);
        assert_eq!(metrics.sent.load(Ordering::Relaxed), 3);
        assert_eq!(metrics.cursor.load(Ordering::Relaxed), 3);
    }

    /// A panicking poll must cost one pass, not the entire backplane.
    ///
    /// This is the failure that motivated the whole crate. A panic on the
    /// polling path ended the delivery task with no log and no restart: rows
    /// kept committing, HTTP kept answering, and every client silently stopped
    /// receiving anything for the life of the process.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_panicking_poll_does_not_stop_delivery() {
        let source = Scripted::new(vec![
            Behaviour::Panic,
            Behaviour::Rows(vec![settled(1), settled(2)]),
        ]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 5).await;

        assert_eq!(
            metrics.panics.load(Ordering::Relaxed),
            1,
            "the panic was seen"
        );
        assert!(
            metrics.polls.load(Ordering::Relaxed) >= 5,
            "the loop kept polling after the panic"
        );
        assert_eq!(
            *sink.seen.lock().unwrap(),
            vec![1, 2],
            "delivery resumed on the next pass"
        );
    }

    /// A poll that never returns must not become a permanent outage.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_hanging_poll_is_abandoned_and_the_loop_continues() {
        let source = Scripted::new(vec![Behaviour::Hang, Behaviour::Rows(vec![settled(1)])]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 4).await;

        assert!(
            metrics.timeouts.load(Ordering::Relaxed) >= 1,
            "the stuck poll was abandoned rather than waited on forever"
        );
        assert_eq!(
            *sink.seen.lock().unwrap(),
            vec![1],
            "the next poll delivered normally"
        );
    }

    /// An unreachable database is a condition to survive, not to die of.
    #[tokio::test(flavor = "multi_thread")]
    async fn polls_that_error_are_counted_and_retried() {
        let source = Scripted::new(vec![
            Behaviour::Fail,
            Behaviour::Fail,
            Behaviour::Rows(vec![settled(7)]),
        ]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 5).await;

        assert_eq!(metrics.errors.load(Ordering::Relaxed), 2);
        assert_eq!(*sink.seen.lock().unwrap(), vec![7]);
    }

    /// The liveness counter must keep moving even when nothing is happening,
    /// because that is the whole point of it.
    #[tokio::test(flavor = "multi_thread")]
    async fn polls_advance_even_when_there_is_nothing_to_deliver() {
        let source = Scripted::new(vec![Behaviour::Rows(Vec::new())]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 6).await;

        assert!(metrics.polls.load(Ordering::Relaxed) >= 6);
        assert_eq!(metrics.sent.load(Ordering::Relaxed), 0);
        assert!(sink.seen.lock().unwrap().is_empty());
    }

    /// A wake starts the next poll without waiting out the interval, and a
    /// wake sent while nothing is waiting is kept for the next wait.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_wake_polls_before_the_timer_would() {
        let source = Scripted::new(vec![
            Behaviour::Rows(Vec::new()),
            Behaviour::Rows(vec![settled(1)]),
        ]);
        let sink = Arc::new(Collecting::default());
        let metrics = Arc::new(DeliveryMetrics::default());
        let wake = Arc::new(tokio::sync::Notify::new());
        let (tx, rx) = tokio::sync::watch::channel(false);
        let cfg = DeliveryConfig {
            // Far longer than the test may take: only a wake can deliver.
            poll_interval: Duration::from_secs(30),
            poll_timeout: Duration::from_secs(5),
            wake_gap: Duration::from_millis(1),
        };
        let task = tokio::spawn(run_delivery_woken(
            source,
            sink.clone(),
            metrics.clone(),
            cfg,
            rx,
            wake.clone(),
        ));

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while metrics.polls.load(Ordering::Relaxed) < 1 {
            assert!(std::time::Instant::now() < deadline, "no first poll");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        wake.notify_one();
        while sink.seen.lock().unwrap().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "the wake did not start a poll; the row waits for the 30s timer"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        assert_eq!(*sink.seen.lock().unwrap(), vec![1]);
        assert_eq!(metrics.wakes.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.polls.load(Ordering::Relaxed), 2);
        let _ = tx.send(true);
        wake.notify_one();
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    }

    /// With no wakes the timer alone keeps delivering, and nothing counts as
    /// woken.
    #[tokio::test(flavor = "multi_thread")]
    async fn without_wakes_the_timer_still_delivers() {
        let source = Scripted::new(vec![
            Behaviour::Rows(Vec::new()),
            Behaviour::Rows(vec![settled(1), settled(2)]),
        ]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 4).await;

        assert_eq!(*sink.seen.lock().unwrap(), vec![1, 2]);
        assert_eq!(metrics.wakes.load(Ordering::Relaxed), 0);
    }

    /// A backlog deeper than one batch has to drain across passes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_burst_larger_than_one_batch_drains_over_successive_polls() {
        let rows: Vec<RowStamp> = (1..=20).map(settled).collect();
        let source = Scripted::new(vec![Behaviour::Rows(rows)]);
        let sink = Arc::new(Collecting::default());

        // The scripted source caps each poll at 8 rows, so 20 needs 3 passes.
        let metrics = run_for(source, sink.clone(), 6).await;

        assert_eq!(*sink.seen.lock().unwrap(), (1..=20).collect::<Vec<_>>());
        assert_eq!(metrics.cursor.load(Ordering::Relaxed), 20);
    }

    /// The cursor judges a row's age by the source's clock, not this host's.
    ///
    /// `created_at` is stamped by the database. If this host's clock runs
    /// ahead of the database's, a row the database wrote a moment ago looks
    /// old here, the cursor passes it at once, and a lower id still being
    /// committed is stranded behind it. Here the database's clock reads one
    /// second after the rows were stamped, while this host's says a minute:
    /// the rows are young, so the cursor must stay put.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_cursor_ages_rows_by_the_sources_clock_not_the_hosts() {
        let stamped = chrono::Utc::now().naive_utc() - chrono::Duration::seconds(60);
        let db_now = stamped + chrono::Duration::seconds(1);
        let rows = vec![
            RowStamp {
                id: 1,
                created_at: stamped,
            },
            RowStamp {
                id: 2,
                created_at: stamped,
            },
        ];
        let source = Scripted::new(vec![Behaviour::RowsAt(rows, db_now)]);
        let sink = Arc::new(Collecting::default());

        let metrics = run_for(source, sink.clone(), 3).await;

        assert_eq!(
            *sink.seen.lock().unwrap(),
            vec![1, 2],
            "young rows are still broadcast at once"
        );
        assert_eq!(
            metrics.cursor.load(Ordering::Relaxed),
            0,
            "by the database's clock the rows are 1s old, inside the grace: \
             the cursor may not pass them"
        );
    }
}
