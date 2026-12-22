//! `image_generation_jobs`: the row, and the moves between its states
//! (data-model.md, States). Each move is one conditional update, so two
//! racing moves cannot both happen.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

pub const WAITING: &str = "waiting";
pub const RUNNING: &str = "running";
pub const FINISHED: &str = "finished";
pub const ACCEPTED: &str = "accepted";
pub const DISCARDED: &str = "discarded";
pub const EXPIRED: &str = "expired";
pub const FAILED: &str = "failed";
pub const TIMED_OUT: &str = "timed_out";
pub const CANCELLED: &str = "cancelled";
pub const INTERRUPTED: &str = "interrupted";
/// Spec 125: the sharer declined the request (US2).
pub const DECLINED: &str = "declined";
/// Spec 125: the request waited 24 hours for the sharer's decision (US2).
pub const LAPSED: &str = "lapsed";

/// States a job never leaves.
pub const TERMINAL: &[&str] = &[
    ACCEPTED,
    DISCARDED,
    EXPIRED,
    FAILED,
    TIMED_OUT,
    CANCELLED,
    INTERRUPTED,
    DECLINED,
    LAPSED,
];

pub fn is_terminal(state: &str) -> bool {
    TERMINAL.contains(&state)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRow {
    pub id: Uuid,
    pub world_id: Uuid,
    pub target_kind: String,
    pub target_id: Uuid,
    pub target_role: Option<String>,
    pub requested_by: Option<Uuid>,
    pub requested_by_name: String,
    pub assistant_client: Option<String>,
    pub prompt: String,
    pub negative_prompt: String,
    pub shape: String,
    pub width: i32,
    pub height: i32,
    pub seed_requested: Option<i64>,
    pub seed_used: Option<i64>,
    pub local_ai_key_id: Option<Uuid>,
    pub worker_name: Option<String>,
    pub model_label: Option<String>,
    pub workflow_fingerprint: Option<String>,
    /// Spec 116: what the model expected to make it (then the one that
    /// took it) does with "leave out" text; NULL: not known or not recorded.
    pub negative_prompt_support: Option<String>,
    pub state: String,
    pub stage: Option<String>,
    pub cancel_requested: bool,
    pub reason_code: Option<String>,
    pub reason_message: Option<String>,
    pub deadline_at: DateTime<Utc>,
    pub candidate_key: Option<String>,
    pub candidate_content_type: Option<String>,
    pub candidate_expires_at: Option<DateTime<Utc>>,
    pub asset_kind: Option<String>,
    pub asset_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    /// Spec 125: the shared request it was admitted through; `None` for
    /// the requester's own generator.
    pub shared_request_id: Option<Uuid>,
    /// Spec 125 (D12): the sharer's name, kept for the picture's record.
    pub shared_by_name: Option<String>,
    /// Spec 125 (D7, D8): when it joined the queue (admission, or approval).
    pub queued_at: DateTime<Utc>,
}

/// One job by id.
pub async fn load(conn: &mut PgConnection, id: Uuid) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        "SELECT id, world_id, target_kind, target_id, target_role, requested_by,
                requested_by_name, assistant_client, prompt, negative_prompt, shape, width,
                height, seed_requested, seed_used, local_ai_key_id, worker_name, model_label,
                workflow_fingerprint, negative_prompt_support, state, stage,
                cancel_requested, reason_code,
                reason_message, deadline_at, candidate_key, candidate_content_type,
                candidate_expires_at, asset_kind, asset_id, created_at, finished_at,
                shared_request_id, shared_by_name, queued_at
         FROM image_generation_jobs WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The jobs of one person in one world that are still theirs to act on:
/// in the making, or finished and waiting to be used.
pub async fn open_for(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        "SELECT id, world_id, target_kind, target_id, target_role, requested_by,
                requested_by_name, assistant_client, prompt, negative_prompt, shape, width,
                height, seed_requested, seed_used, local_ai_key_id, worker_name, model_label,
                workflow_fingerprint, negative_prompt_support, state, stage,
                cancel_requested, reason_code,
                reason_message, deadline_at, candidate_key, candidate_content_type,
                candidate_expires_at, asset_kind, asset_id, created_at, finished_at,
                shared_request_id, shared_by_name, queued_at
         FROM image_generation_jobs
         WHERE requested_by = $1 AND world_id = $2
           AND state IN ('waiting', 'running', 'finished')
         ORDER BY created_at DESC",
        user_id,
        world_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// Ends a job that is in one of `from`, with a reason. `counts` says whether
/// it still counts against the day's limits. True when it moved.
pub async fn end(
    conn: &mut PgConnection,
    id: Uuid,
    from: &[&str],
    to: &str,
    reason_code: Option<&str>,
    reason_message: Option<&str>,
    counts: bool,
) -> Result<bool, sqlx::Error> {
    let from: Vec<String> = from.iter().map(|s| (*s).to_owned()).collect();
    let moved = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = $3, reason_code = $4, reason_message = $5,
             counts_against_limit = counts_against_limit AND $6,
             cancel_requested = cancel_requested OR $3 = 'cancelled',
             finished_at = COALESCE(finished_at, now()), updated_at = now()
         WHERE id = $1 AND state = ANY($2)",
        id,
        &from,
        to,
        reason_code,
        reason_message,
        counts,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if moved > 0 {
        super::metrics::job(to, reason_code);
        // Spec 125 (D9): a picture that no longer counts against the day's
        // limits no longer counts against its share's cap either.
        if !counts {
            sqlx::query!(
                "UPDATE shared_requests SET counts = false
                 WHERE id = (SELECT shared_request_id FROM image_generation_jobs WHERE id = $1)
                   AND counts",
                id
            )
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(moved > 0)
}

/// Asks a job to stop: a waiting one ends at once (not counted, nobody
/// started it); a running one is marked, and its worker is told at its next
/// beat. Returns the state it is in afterwards, or `None` if it was neither.
pub async fn cancel(conn: &mut PgConnection, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    if end(
        conn,
        id,
        &[WAITING],
        CANCELLED,
        Some("cancelled"),
        None,
        false,
    )
    .await?
    {
        return Ok(Some(CANCELLED.to_owned()));
    }
    // A running job ends now; the worker learns at its next beat, and a late
    // upload is refused because the job is no longer running.
    if end(
        conn,
        id,
        &[RUNNING],
        CANCELLED,
        Some("cancelled"),
        None,
        true,
    )
    .await?
    {
        return Ok(Some(CANCELLED.to_owned()));
    }
    Ok(None)
}
