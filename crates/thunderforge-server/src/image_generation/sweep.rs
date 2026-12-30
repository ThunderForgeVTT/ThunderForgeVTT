//! Every 5 s: jobs nobody is making end, candidates nobody used expire, old
//! rows go (data-model.md, States).
//!
//! - `waiting` unclaimed for 30 s, or `running` with no beat for 30 s →
//!   `interrupted` (not counted: the person's generator was gone). Spec 125
//!   (D8): a job may queue for a generator that is alive and busy. An own
//!   job waits while one of its owner's live generators runs a shared
//!   picture; a shared job waits while the shared generator is seen. Either
//!   way, an hour unclaimed ends it. A shared job awaiting approval is not
//!   the generator's to take yet, and waits for its decision.
//! - Spec 125 (D6): a shared request awaiting its sharer's decision for a
//!   day → `lapsed` (not counted).
//! - `running` past its deadline → `timed_out` (counted).
//! - `finished` past its 24 h → `expired`, its candidate deleted.
//! - Terminal rows never accepted, after 30 days → deleted.

use std::time::Duration;

use uuid::Uuid;

use super::{RETENTION, SILENCE, candidate};
use crate::state::AppState;

pub const PERIOD: Duration = Duration::from_secs(5);

pub fn spawn(state: AppState) {
    crate::background::spawn_periodic(
        crate::resilience::supervisor::LoopName::ImageGenerationSweep,
        PERIOD,
        move || {
            let state = state.clone();
            async move {
                if let Err(e) = run_once(&state).await {
                    tracing::warn!(error = %e, "image generation sweep failed");
                }
            }
        },
    )
}

/// What one sweep did, for tests.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Swept {
    pub interrupted: Vec<Uuid>,
    pub timed_out: Vec<Uuid>,
    pub expired: Vec<Uuid>,
    /// Spec 125 (D6): requests through a share that waited a day for their
    /// sharer's decision.
    pub lapsed: Vec<Uuid>,
    pub purged: u64,
}

/// One sweep. Takes one connection, and drops it before deleting objects.
pub async fn run_once(state: &AppState) -> Result<Swept, sqlx::Error> {
    let silence = SILENCE.num_seconds() as f64;
    let mut conn = crate::db::acquire(&state.pg).await?;
    let interrupted = sqlx::query_scalar!(
        "UPDATE image_generation_jobs j
         SET state = 'interrupted', counts_against_limit = false,
             reason_code = CASE WHEN j.state = 'waiting' THEN 'not_claimed' ELSE 'worker_silent' END,
             reason_message = CASE
               WHEN j.state = 'waiting' AND j.shared_request_id IS NOT NULL
                 THEN 'The shared generator did not get to this picture. Ask again later.'
               WHEN j.state = 'waiting' AND j.queued_at < now() - interval '1 hour'
                 THEN 'The generator did not get to this within an hour.'
               WHEN j.state = 'waiting'
                 THEN 'Your local AI suite did not pick this up. Check it is running.'
               WHEN j.shared_request_id IS NOT NULL
                 THEN 'The shared generator stopped answering.'
               ELSE 'Your local AI suite stopped answering.' END,
             finished_at = now(), updated_at = now()
         WHERE (j.state = 'waiting' AND j.shared_request_id IS NULL
                AND j.created_at < now() - make_interval(secs => $1)
                AND (j.queued_at < now() - interval '1 hour' OR NOT EXISTS (
                  SELECT 1 FROM image_generation_jobs r
                  JOIN local_ai_keys k ON k.id = r.local_ai_key_id
                  WHERE k.user_id = j.requested_by AND r.state = 'running'
                    AND r.shared_request_id IS NOT NULL AND k.revoked_at IS NULL
                    AND k.last_seen_at > now() - make_interval(secs => $1))))
            OR (j.state = 'waiting' AND j.shared_request_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM shared_requests sr
                                WHERE sr.id = j.shared_request_id AND sr.approval = 'awaiting')
                AND (j.queued_at < now() - interval '1 hour'
                     OR (j.queued_at < now() - make_interval(secs => $1) AND NOT EXISTS (
                       SELECT 1 FROM shared_requests sr
                       JOIN connection_shares s ON s.id = sr.share_id
                       JOIN local_ai_keys k ON k.id = s.connection_id
                       WHERE sr.id = j.shared_request_id AND k.revoked_at IS NULL
                         AND k.last_seen_at > now() - make_interval(secs => $1)))))
            OR (j.state = 'running' AND COALESCE(j.heartbeat_at, j.claimed_at, j.created_at)
                  < now() - make_interval(secs => $1))
         RETURNING j.id",
        silence
    )
    .fetch_all(&mut *conn)
    .await?;
    // A shared picture that never got made does not count against the
    // share's daily cap either.
    if !interrupted.is_empty() {
        sqlx::query!(
            "UPDATE shared_requests SET counts = false
             WHERE id IN (SELECT shared_request_id FROM image_generation_jobs
                          WHERE id = ANY($1) AND shared_request_id IS NOT NULL)",
            &interrupted
        )
        .execute(&mut *conn)
        .await?;
    }
    let mut swept = Swept {
        interrupted,
        ..Swept::default()
    };
    swept.lapsed = crate::sharing::approval::lapse_due(&mut conn).await?;
    crate::sharing::metrics::count_ended_by_triggers(&mut conn).await?;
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
           AND state IN ('discarded', 'expired', 'failed', 'timed_out', 'cancelled', 'interrupted',
                         'declined', 'lapsed')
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
        .chain(&swept.lapsed)
    {
        state.image_generation.changed(*id);
    }
    state.image_generation.tidy();
    // Spec 129 (R9): replaced reference pictures no waiting job needs.
    crate::picture_references::store::sweep(state).await?;
    Ok(swept)
}
