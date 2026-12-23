//! Periodic background work: one loop shape for every schedule the server
//! keeps (mail, feedback, standing, lore sync, session cleanup).
//!
//! Each of those used to hand-roll the same `interval` + `tick` loop. Here it
//! is written once, so a change to how ticks are paced or traced lands
//! everywhere at once. Each pass runs inside a `debug`-level span named for
//! its task: silent at the default filter, and visible in the OpenTelemetry
//! pipeline when the level is raised to look at one.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tracing::Instrument;

use crate::resilience::supervisor::{LoopName, Supervisor};

/// Run `tick` every `period`, starting immediately, for as long as the
/// process lives, under the process's [`Supervisor`] (spec 127 US6): a pass
/// that panics is counted and the next runs on time, and a loop that stops
/// beating fails `/api/healthz`. `name` labels the span each pass runs in
/// and the loop's telemetry.
pub fn spawn_periodic<F, Fut>(name: LoopName, period: Duration, tick: F)
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    spawn_periodic_on(Supervisor::global(), name, period, tick);
}

/// [`spawn_periodic`] on a given supervisor (tests use their own).
pub fn spawn_periodic_on<F, Fut>(supervisor: &Supervisor, name: LoopName, period: Duration, tick: F)
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    // `FnMut`, as the loops it serves were written; only one pass runs at a
    // time, so the lock is never contended, and it is held only while the
    // pass's future is made, never across an await.
    let tick = Arc::new(Mutex::new(tick));
    supervisor.spawn_periodic(name, period, move || {
        let pass = (tick.lock().unwrap_or_else(PoisonError::into_inner))();
        pass.instrument(tracing::debug_span!(
            "background_tick",
            task = name.as_str()
        ))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(start_paused = true)]
    async fn ticks_at_once_then_once_per_period() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let supervisor = Supervisor::new();
        spawn_periodic_on(
            &supervisor,
            LoopName::SessionCleanup,
            Duration::from_secs(10),
            move || {
                let seen = seen.clone();
                async move {
                    seen.fetch_add(1, Ordering::SeqCst);
                }
            },
        );

        // The first tick fires immediately, like the loops this replaced.
        tokio::task::yield_now().await;
        assert_eq!(count.load(Ordering::SeqCst), 1);

        tokio::time::sleep(Duration::from_secs(25)).await;
        assert_eq!(count.load(Ordering::SeqCst), 3);

        supervisor.stop_all();
    }
}
