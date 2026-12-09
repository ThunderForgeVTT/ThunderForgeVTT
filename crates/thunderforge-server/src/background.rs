//! Periodic background work: one loop shape for every schedule the server
//! keeps (mail, feedback, standing, lore sync, session cleanup).
//!
//! Each of those used to hand-roll the same `interval` + `tick` loop. Here it
//! is written once, so a change to how ticks are paced or traced lands
//! everywhere at once. Each pass runs inside a `debug`-level span named for
//! its task: silent at the default filter, and visible in the OpenTelemetry
//! pipeline when the level is raised to look at one.

use std::future::Future;
use std::time::Duration;

use tokio::task::JoinHandle;
use tracing::Instrument;

/// Run `tick` every `period`, starting immediately, for as long as the
/// runtime lives. `name` labels the span each pass runs in.
pub fn spawn_periodic<F, Fut>(name: &'static str, period: Duration, mut tick: F) -> JoinHandle<()>
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(period);
        loop {
            interval.tick().await;
            tick()
                .instrument(tracing::debug_span!("background_tick", task = name))
                .await;
        }
    })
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
        let handle = spawn_periodic("test", Duration::from_secs(10), move || {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
            }
        });

        // The first tick fires immediately, like the loops this replaced.
        tokio::task::yield_now().await;
        assert_eq!(count.load(Ordering::SeqCst), 1);

        tokio::time::sleep(Duration::from_secs(25)).await;
        assert_eq!(count.load(Ordering::SeqCst), 3);

        handle.abort();
    }
}
