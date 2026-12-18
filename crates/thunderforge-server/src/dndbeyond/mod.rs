//! Bringing a character in from its D&D Beyond link (spec 118).
//!
//! The server fetches the character's exported sheet PDF from D&D Beyond
//! (one exact host, one path shape) in a background job, reads it with spec
//! 048's pipeline, and waits for a person to accept the review. Everything
//! here is behind `feature.dndbeyond_import`.

pub mod fetch;
pub mod graphql;
pub mod jobs;
pub mod link;
pub mod sweep;
pub mod telemetry;
pub mod worker;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, watch};
use uuid::Uuid;

use crate::secret_sealer::SecretSealer;
use crate::state::AppState;

/// How long a review waits for a person (research R4).
pub const REVIEW_LIFETIME: chrono::Duration = chrono::Duration::minutes(30);
/// A working job whose worker is silent this long has failed (research R4).
pub const SILENCE_SECS: i64 = 120;
/// Ended jobs are forgotten after this many days (research R4).
pub const RETENTION_DAYS: i64 = 30;
/// Jobs one process works on at once (research R4).
pub const WORKERS: usize = 2;
/// How often an idle worker looks for work without being woken.
pub const IDLE_POLL: Duration = Duration::from_secs(1);

/// What one process shares about import jobs: who is following which job,
/// the worker's wake-up, where sheets come from, and the sealer for sessions.
pub struct Hub {
    jobs: Mutex<HashMap<Uuid, watch::Sender<u64>>>,
    wake: Notify,
    pub origin: fetch::Origin,
    pub limits: fetch::Limits,
    /// `None` when no master key is configured: sessions cannot be stored
    /// (research R8).
    pub sealer: Option<Arc<dyn SecretSealer>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            jobs: Mutex::default(),
            wake: Notify::new(),
            origin: fetch::Origin::from_env(),
            limits: fetch::Limits::standard(),
            sealer: None,
        }
    }
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("origin", &self.origin)
            .field("sealer", &self.sealer.is_some())
            .finish_non_exhaustive()
    }
}

impl Hub {
    pub fn with_sealer(mut self, sealer: Option<Arc<dyn SecretSealer>>) -> Self {
        self.sealer = sealer;
        self
    }

    /// Follow one job: the value moves on every change.
    pub fn watch(&self, job_id: Uuid) -> watch::Receiver<u64> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(job_id)
            .or_insert_with(|| watch::channel(0).0)
            .subscribe()
    }

    /// A job changed: tell whoever follows it.
    pub fn changed(&self, job_id: Uuid) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sender) = jobs.get(&job_id) {
            sender.send_modify(|v| *v += 1);
            if sender.receiver_count() == 0 {
                jobs.remove(&job_id);
            }
        }
    }

    /// There is work: wake the worker.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub async fn woken(&self) {
        self.wake.notified().await;
    }

    pub fn tidy(&self) {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, s| s.receiver_count() > 0);
    }
}

/// Whether the feature is on.
pub async fn enabled(state: &AppState) -> Result<bool, String> {
    crate::settings::flag_on(state, crate::settings::features::DNDBEYOND_IMPORT).await
}

/// Starts the worker and the sweep. Called once by the server binary.
pub fn spawn_background(state: AppState) {
    worker::spawn(state.clone());
    sweep::spawn(state);
}
