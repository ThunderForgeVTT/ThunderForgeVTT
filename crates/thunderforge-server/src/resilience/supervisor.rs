//! Spec 127 US6 (research R10): background loops that cannot quietly die.
//!
//! Before this, each background task was a bare `tokio::spawn`: a panic or
//! an early return ended it for the life of the process, with nothing in
//! the log after the first line and a liveness probe that answered 200
//! regardless. Now every loop runs under a [`Supervisor`]:
//!
//! - a periodic pass ([`Supervisor::spawn_periodic`]) runs inside
//!   [`Contained`]; a pass that panics is counted (`panics{background}`)
//!   and the next pass runs on time;
//! - a long-running loop ([`Supervisor::spawn_loop`]) that ends or panics
//!   is restarted after 1 s, 2 s, 4 s … capped at 60 s, logged once when it
//!   stops and once when it recovers, and counted
//!   (`thunderforge.loop.restarts{loop}`);
//! - each loop stamps a [`Heartbeat`]; [`Supervisor::liveness`] names any
//!   loop without one for longer than its `stall_after`
//!   (`max(3 x period, 120 s)`), and `/api/healthz` answers 503 with them;
//! - a finite job ([`Supervisor::spawn_finite`]) ends `Done` and is never
//!   restarted or held against liveness;
//! - [`Supervisor::stop_all`] stops every loop; nothing restarts after it.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::panic::{Contained, Surface};

/// Every supervised loop. Its string is the `loop` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LoopName {
    SessionCleanup,
    LoreSync,
    FeedbackSchedule,
    ModerationStanding,
    ImageGenerationSweep,
    DndbeyondSweep,
    McpEnding,
    MailSchedule,
    PresenceSweep,
    DiscordAdjudicator,
    DndbeyondWorker,
    EventDelivery,
    TelemetryGate,
    ContentHashBackfill,
}

impl LoopName {
    pub const ALL: [LoopName; 14] = [
        Self::SessionCleanup,
        Self::LoreSync,
        Self::FeedbackSchedule,
        Self::ModerationStanding,
        Self::ImageGenerationSweep,
        Self::DndbeyondSweep,
        Self::McpEnding,
        Self::MailSchedule,
        Self::PresenceSweep,
        Self::DiscordAdjudicator,
        Self::DndbeyondWorker,
        Self::EventDelivery,
        Self::TelemetryGate,
        Self::ContentHashBackfill,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionCleanup => "session_cleanup",
            Self::LoreSync => "lore_sync",
            Self::FeedbackSchedule => "feedback_schedule",
            Self::ModerationStanding => "moderation_standing",
            Self::ImageGenerationSweep => "image_generation_sweep",
            Self::DndbeyondSweep => "dndbeyond_sweep",
            Self::McpEnding => "mcp_ending",
            Self::MailSchedule => "mail_schedule",
            Self::PresenceSweep => "presence_sweep",
            Self::DiscordAdjudicator => "discord_adjudicator",
            Self::DndbeyondWorker => "dndbeyond_worker",
            Self::EventDelivery => "event_delivery",
            Self::TelemetryGate => "telemetry_gate",
            Self::ContentHashBackfill => "content_hash_backfill",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }
}

static RESTARTS: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];

/// How many times `name` has been restarted in this process.
pub fn restart_count(name: LoopName) -> u64 {
    RESTARTS[name.index()].load(Ordering::Relaxed)
}

fn count_restart(name: LoopName) {
    RESTARTS[name.index()].fetch_add(1, Ordering::Relaxed);
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.loop_restarts
            .add(1, &[opentelemetry::KeyValue::new("loop", name.as_str())]);
    }
}

const MIN_STALL: Duration = Duration::from_secs(120);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Restarting,
    Done,
}

#[derive(Debug)]
struct LoopState {
    stall_after: Duration,
    last_heartbeat: Instant,
    state: State,
    failed_since: Option<Instant>,
    logged_failure: bool,
    attempt: u32,
}

#[derive(Default)]
struct Inner {
    loops: Mutex<BTreeMap<LoopName, LoopState>>,
}

impl Inner {
    fn with<R>(&self, f: impl FnOnce(&mut BTreeMap<LoopName, LoopState>) -> R) -> R {
        // A panic never happens while this is held (plain map updates), and
        // a poisoned map is still the right map.
        f(&mut self.loops.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What a loop stamps after each pass or wake.
#[derive(Clone)]
pub struct Heartbeat {
    name: LoopName,
    inner: Arc<Inner>,
}

impl Heartbeat {
    /// The loop is alive: a pass completed or a wake was handled.
    pub fn beat(&self) {
        let recovered = self.inner.with(|loops| {
            let Some(l) = loops.get_mut(&self.name) else {
                return false;
            };
            l.last_heartbeat = Instant::now();
            let recovered = l.state == State::Restarting || l.failed_since.is_some();
            if l.state != State::Done {
                l.state = State::Running;
            }
            l.failed_since = None;
            l.attempt = 0;
            let logged = std::mem::take(&mut l.logged_failure);
            recovered && logged
        });
        if recovered {
            tracing::info!(loop = self.name.as_str(), "background loop recovered");
        }
    }
}

/// The loops of one process (or one test).
#[derive(Clone)]
pub struct Supervisor {
    inner: Arc<Inner>,
    stop: Arc<watch::Sender<bool>>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self::new()
    }
}

static GLOBAL: LazyLock<Supervisor> = LazyLock::new(Supervisor::new);

impl Supervisor {
    pub fn new() -> Self {
        let (stop, _) = watch::channel(false);
        Self {
            inner: Arc::new(Inner::default()),
            stop: Arc::new(stop),
        }
    }

    /// The process's supervisor: what the app registers its loops with
    /// and `/api/healthz` reads.
    pub fn global() -> &'static Supervisor {
        &GLOBAL
    }

    fn register(&self, name: LoopName, period: Duration) -> Heartbeat {
        let stall_after = (period * 3).max(MIN_STALL);
        self.inner.with(|loops| {
            loops.insert(
                name,
                LoopState {
                    stall_after,
                    last_heartbeat: Instant::now(),
                    state: State::Running,
                    failed_since: None,
                    logged_failure: false,
                    attempt: 0,
                },
            );
        });
        Heartbeat {
            name,
            inner: self.inner.clone(),
        }
    }

    fn stopped(&self) -> bool {
        *self.stop.borrow()
    }

    /// Run `pass` every `period`, the first at once, each pass
    /// contained: a pass that panics is counted and the next runs on time.
    pub fn spawn_periodic<F, Fut>(&self, name: LoopName, period: Duration, pass: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let pass = Arc::new(pass);
        self.spawn_loop(name, period, move |heartbeat| {
            let pass = pass.clone();
            async move {
                let mut ticks = tokio::time::interval(period);
                ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    ticks.tick().await;
                    if Contained::new(Surface::Background, pass()).await.is_ok() {
                        heartbeat.beat();
                    }
                }
            }
        });
    }

    /// Run `run` until it ends; restart it with backoff whenever it ends or
    /// panics, until [`stop_all`](Self::stop_all). `period` is how often it
    /// is expected to call [`Heartbeat::beat`].
    pub fn spawn_loop<F, Fut>(&self, name: LoopName, period: Duration, run: F)
    where
        F: Fn(Heartbeat) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let heartbeat = self.register(name, period);
        let supervisor = self.clone();
        let mut stop = self.stop.subscribe();
        tokio::spawn(async move {
            loop {
                if supervisor.stopped() {
                    return;
                }
                let ran = Contained::new(Surface::Background, run(heartbeat.clone()));
                tokio::select! {
                    _ = ran => {}
                    _ = stop.wait_for(|s| *s) => return,
                }
                if supervisor.stopped() {
                    return;
                }
                let backoff = supervisor.failed(name);
                tokio::select! {
                    () = tokio::time::sleep(backoff) => {}
                    _ = stop.wait_for(|s| *s) => return,
                }
            }
        });
    }

    /// Note that `name` stopped; log once; count; the backoff to wait.
    fn failed(&self, name: LoopName) -> Duration {
        let (log, attempt) = self.inner.with(|loops| {
            let Some(l) = loops.get_mut(&name) else {
                return (false, 0);
            };
            l.state = State::Restarting;
            l.failed_since.get_or_insert_with(Instant::now);
            let log = !l.logged_failure;
            l.logged_failure = true;
            let attempt = l.attempt;
            l.attempt = l.attempt.saturating_add(1);
            (log, attempt)
        });
        if log {
            tracing::error!(
                loop = name.as_str(),
                "background loop stopped; restarting it with backoff"
            );
        }
        count_restart(name);
        Duration::from_secs(1)
            .checked_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX))
            .unwrap_or(MAX_BACKOFF)
            .min(MAX_BACKOFF)
    }

    /// A job that runs once to the end. Contained; never restarted; done
    /// (or failed) it never fails liveness.
    pub fn spawn_finite<Fut>(&self, name: LoopName, job: Fut)
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        let heartbeat = self.register(name, MIN_STALL);
        let mut stop = self.stop.subscribe();
        tokio::spawn(async move {
            tokio::select! {
                _ = Contained::new(Surface::Background, job) => {}
                _ = stop.wait_for(|s| *s) => {}
            }
            heartbeat.inner.with(|loops| {
                if let Some(l) = loops.get_mut(&heartbeat.name) {
                    l.state = State::Done;
                    l.failed_since = None;
                }
            });
        });
    }

    /// `Ok` while every loop has beaten within its `stall_after` and none
    /// has been failing for longer; otherwise the stalled loops, by name.
    ///
    /// # Errors
    ///
    /// The loops that are stalled.
    pub fn liveness(&self) -> Result<(), Vec<LoopName>> {
        let now = Instant::now();
        let stalled: Vec<LoopName> = self.inner.with(|loops| {
            loops
                .iter()
                .filter(|(_, l)| l.state != State::Done)
                .filter(|(_, l)| {
                    now.duration_since(l.last_heartbeat) > l.stall_after
                        || l.failed_since
                            .is_some_and(|since| now.duration_since(since) > l.stall_after)
                })
                .map(|(name, _)| *name)
                .collect()
        });
        if stalled.is_empty() {
            Ok(())
        } else {
            Err(stalled)
        }
    }

    /// Stop every loop; nothing restarts afterwards.
    pub fn stop_all(&self) {
        self.stop.send_replace(true);
    }
}
