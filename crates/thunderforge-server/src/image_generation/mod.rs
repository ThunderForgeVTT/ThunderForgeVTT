//! Spec 112: pictures made on each person's own GPU.
//!
//! The server never runs or calls a generator. A person runs ThunderForge's
//! local AI suite on their own machine; its worker connects out with a
//! worker key ([`worker_keys`]), long-polls for that person's jobs
//! ([`worker_routes`]) and returns each picture through a spec 111 upload
//! ticket of the `generation` kind ([`candidate`]). Whoever asked accepts
//! the candidate ([`accept`]), which runs the target's own upload as them.
//!
//! - [`admission`]: the flag, the target's own upload check, the prompt
//!   rules, a connected generator of the requester's, the limits, and one
//!   insert, in that order. Refusals store nothing.
//! - [`sweep`]: unclaimed or silent jobs are interrupted, late ones timed
//!   out, candidates expired, old rows purged.
//! - [`graphql`]: the person's and the assistant's operations; the admin's.
//! - [`provenance`]: `generated` and `generation` on each image type.
//!
//! Every function here takes one pool connection at a time (spec 109) and
//! none is held while a claim or a wait sleeps.

pub mod accept;
pub mod admission;
pub mod candidate;
pub mod candidate_link;
pub mod graphql;
pub mod graphql_input;
pub mod jobs;
pub mod metrics;
pub mod prompt_guidance;
pub mod provenance;
pub mod reference_support;
pub mod reports;
pub mod shared;
pub mod sweep;
pub mod targets;
pub mod worker_keys;
pub mod worker_routes;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, watch};
use uuid::Uuid;

use crate::settings::resolver::Settings;
use crate::state::AppState;

/// A key seen this recently is "connected".
pub const CONNECTED_WITHIN: chrono::Duration = chrono::Duration::seconds(45);
/// How long a claim waits for a job.
pub const CLAIM_WAIT: Duration = Duration::from_secs(25);
/// How often a running job's worker beats.
pub const HEARTBEAT: Duration = Duration::from_secs(3);
/// A waiting job nobody claims, or a running one whose worker is silent,
/// this long is interrupted.
pub const SILENCE: chrono::Duration = chrono::Duration::seconds(30);
/// How long a candidate waits to be used.
pub const CANDIDATE_LIFETIME: chrono::Duration = chrono::Duration::hours(24);
/// Terminal rows that were never accepted are kept this long.
pub const RETENTION: chrono::Duration = chrono::Duration::days(30);
/// Where candidates are stored until they are accepted or expire.
pub const CANDIDATE_PREFIX: &str = "generated/";

/// A candidate's object key.
pub fn candidate_key(job_id: Uuid) -> String {
    format!("{CANDIDATE_PREFIX}{job_id}")
}

/// What happens in this process: who is waiting for a job, and who is
/// watching one. Another replica's changes arrive through the once-a-second
/// look at the jobs table that every wait also makes.
#[derive(Default)]
pub struct Hub {
    /// Per person: woken when one of their jobs is admitted, so a waiting
    /// claim from any of their keys looks at once.
    wake: Mutex<HashMap<Uuid, Arc<Notify>>>,
    /// Per job: bumped on every change, for a following page or a waiting
    /// assistant.
    jobs: Mutex<HashMap<Uuid, watch::Sender<u64>>>,
    /// Keys with a claim waiting now: a second concurrent claim from one key
    /// is refused (`TOO_MANY_CLAIMS`).
    claiming: Mutex<HashSet<Uuid>>,
    /// Jobs being used now: a second concurrent "Use this" for one picture
    /// is refused rather than storing it twice.
    accepting: Mutex<HashSet<Uuid>>,
}

/// Held while a key's claim waits, or while a picture is being used; lets
/// it go again when dropped.
pub struct ClaimGuard<'a> {
    set: &'a Mutex<HashSet<Uuid>>,
    key_id: Uuid,
}

impl Drop for ClaimGuard<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key_id);
    }
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").finish_non_exhaustive()
    }
}

impl Hub {
    /// The notify a person's claims wait on.
    pub fn wake_for(&self, user_id: Uuid) -> Arc<Notify> {
        self.wake
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(user_id)
            .or_default()
            .clone()
    }

    /// Starts a key's claim, unless one is already waiting.
    pub fn start_claim(&self, key_id: Uuid) -> Option<ClaimGuard<'_>> {
        Self::start(&self.claiming, key_id)
    }

    /// Starts using a job's picture, unless that is already under way in
    /// this process.
    pub fn start_accept(&self, job_id: Uuid) -> Option<ClaimGuard<'_>> {
        Self::start(&self.accepting, job_id)
    }

    /// The lock is let go before a guard exists: a guard dropped while it
    /// is held would lock it again and never return.
    fn start(set: &Mutex<HashSet<Uuid>>, id: Uuid) -> Option<ClaimGuard<'_>> {
        let inserted = set.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
        inserted.then(|| ClaimGuard { set, key_id: id })
    }

    /// Wakes a person's waiting claims.
    pub fn wake(&self, user_id: Uuid) {
        let notify = self
            .wake
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&user_id)
            .cloned();
        if let Some(notify) = notify {
            notify.notify_waiters();
            notify.notify_one();
        }
    }

    /// Follows a job's changes made in this process.
    pub fn watch(&self, job_id: Uuid) -> watch::Receiver<u64> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(job_id)
            .or_insert_with(|| watch::channel(0).0)
            .subscribe()
    }

    /// Says a job changed.
    pub fn changed(&self, job_id: Uuid) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sender) = jobs.get(&job_id) {
            sender.send_modify(|v| *v += 1);
            if sender.receiver_count() == 0 {
                jobs.remove(&job_id);
            }
        }
    }

    /// Drops what nobody listens to any more.
    pub fn tidy(&self) {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, s| s.receiver_count() > 0);
        self.wake
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, n| Arc::strong_count(n) > 1);
    }
}

/// The operator's limits, as they resolve now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub timeout_seconds: i64,
    pub max_in_flight_per_user: i64,
    pub daily_per_user: i64,
    pub daily_per_instance: i64,
    pub refused_terms: Vec<String>,
}

impl Limits {
    pub fn from_settings(settings: &Settings) -> Self {
        let int = |key: &str, default: i64| {
            settings
                .value(key)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(default)
        };
        Self {
            timeout_seconds: int("imagegen.timeout_seconds", 180).clamp(10, 600),
            max_in_flight_per_user: int("imagegen.max_in_flight_per_user", 1).clamp(1, 4),
            daily_per_user: int("imagegen.daily_per_user", 40).max(0),
            daily_per_instance: int("imagegen.daily_per_instance", 300).max(0),
            refused_terms: settings
                .value("imagegen.refused_terms")
                .map(|v| {
                    v.lines()
                        .map(|l| l.trim().to_lowercase())
                        .filter(|l| !l.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// The flag and the limits, from one resolution.
pub async fn resolve(state: &AppState) -> Result<(bool, Limits), String> {
    let settings = crate::settings::resolver::resolve_all(state).await?;
    Ok((
        crate::settings::features::is_on(&settings, crate::settings::features::IMAGE_GENERATION),
        Limits::from_settings(&settings),
    ))
}

/// Starts the sweep. Called once by the server binary.
pub fn spawn_background(state: AppState) {
    sweep::spawn(state);
}

#[cfg(test)]
pub(crate) mod tests;
