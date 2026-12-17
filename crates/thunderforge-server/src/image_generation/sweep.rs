//! Every 5 s: jobs nobody is making end, candidates nobody used expire, old
//! rows go (data-model.md, States).
//!
//! - `waiting` unclaimed for 30 s, or `running` with no beat for 30 s →
//!   `interrupted` (not counted: the person's generator was gone).
//! - `running` past its deadline → `timed_out` (counted).
//! - `finished` past its 24 h → `expired`, its candidate deleted.
//! - Terminal rows never accepted, after 30 days → deleted.

use std::time::Duration;

use uuid::Uuid;

use super::{RETENTION, SILENCE, candidate};
use crate::state::AppState;

pub const PERIOD: Duration = Duration::from_secs(5);

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    crate::background::spawn_periodic("image_generation_sweep", PERIOD, move || {
        let state = state.clone();
        async move {
            if let Err(e) = run_once(&state).await {
                tracing::warn!(error = %e, "image generation sweep failed");
            }
        }
    })
}

/// What one sweep did, for tests.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Swept {
    pub interrupted: Vec<Uuid>,
    pub timed_out: Vec<Uuid>,
    pub expired: Vec<Uuid>,
    pub purged: u64,
}

/// One sweep. Takes one connection, and drops it before deleting objects.
pub async fn run_once(state: &AppState) -> Result<Swept, sqlx::Error> {
    let silence = SILENCE.num_seconds() as f64;
    let mut conn = crate::db::acquire(&state.pg).await?;
    let interrupted = sqlx::query_scalar!(
        "UPDATE image_generation_jobs
         SET state = 'interrupted', counts_against_limit = false,
             reason_code = CASE WHEN state = 'waiting' THEN 'not_claimed' ELSE 'worker_silent' END,
             reason_message = CASE WHEN state = 'waiting'
               THEN 'Your local AI suite did not pick this up. Check it is running.'
               ELSE 'Your local AI suite stopped answering.' END,
             finished_at = now(), updated_at = now()
         WHERE (state = 'waiting' AND created_at < now() - make_interval(secs => $1))
            OR (state = 'running' AND COALESCE(heartbeat_at, claimed_at, created_at)
                  < now() - make_interval(secs => $1))
         RETURNING id",
        silence
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut swept = Swept {
        interrupted,
        ..Swept::default()
    };
    swept.timed_out = sqlx::query_scalar!(
        "UPDATE image_generation_jobs
         SET state = 'timed_out', reason_code = 'timeout',
             reason_message = 'The picture took longer than this instance allows.',
             finished_at = now(), updated_at = now()
         WHERE state = 'running' AND deadline_at < now()
         RETURNING id"
    )
    .fetch_all(&mut *conn)
    .await?;
    let expired = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'expired', updated_at = now()
         WHERE state = 'finished' AND candidate_expires_at < now()
         RETURNING id, candidate_key"
    )
    .fetch_all(&mut *conn)
    .await?;
    let purged = sqlx::query!(
        "DELETE FROM image_generation_jobs
         WHERE state <> 'accepted'
           AND state IN ('discarded', 'expired', 'failed', 'timed_out', 'cancelled', 'interrupted')
           AND COALESCE(finished_at, created_at) < now() - make_interval(days => $1)",
        RETENTION.num_days() as i32
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    // The two gauges: jobs in the making, and generators heard from lately.
    let now = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM image_generation_jobs
               WHERE state IN ('waiting', 'running')) AS "in_flight!",
             (SELECT count(*) FROM local_ai_keys
               WHERE revoked_at IS NULL
                 AND last_seen_at > now() - make_interval(secs => $1)) AS "workers!""#,
        super::CONNECTED_WITHIN.num_seconds() as f64
    )
    .fetch_one(&mut *conn)
    .await?;
    drop(conn);
    super::metrics::set_in_flight(now.in_flight);
    super::metrics::set_workers_connected(now.workers);
    super::metrics::jobs(
        "interrupted",
        Some("worker_silent"),
        swept.interrupted.len() as u64,
    );
    super::metrics::jobs("timed_out", Some("timeout"), swept.timed_out.len() as u64);
    super::metrics::jobs("expired", None, expired.len() as u64);

    for row in &expired {
        candidate::delete(state, row.candidate_key.as_deref()).await;
    }
    swept.expired = expired.into_iter().map(|r| r.id).collect();
    swept.purged = purged;
    for id in swept
        .interrupted
        .iter()
        .chain(&swept.timed_out)
        .chain(&swept.expired)
    {
        state.image_generation.changed(*id);
    }
    state.image_generation.tidy();
    Ok(swept)
}
