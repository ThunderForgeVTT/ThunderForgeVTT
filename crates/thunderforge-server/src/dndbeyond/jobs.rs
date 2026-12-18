//! Import job rows and their moves (spec 118 FR-040 to FR-046, research R4).
//!
//! The queue is the table: the in-process worker claims a row with
//! `FOR UPDATE SKIP LOCKED`, as spec 112's image jobs are claimed (ADR-123).
//! Every move is conditional on the state it leaves, so two hands on one job
//! (the worker and a cancel, say) cannot both win.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub const QUEUED: &str = "queued";
pub const DOWNLOADING: &str = "downloading";
pub const PARSING: &str = "parsing";
pub const READY_FOR_REVIEW: &str = "ready_for_review";
pub const IMPORTING: &str = "importing";
pub const DONE: &str = "done";
pub const FAILED: &str = "failed";
pub const CANCELLED: &str = "cancelled";
pub const EXPIRED: &str = "expired";

pub const TERMINAL: &[&str] = &[DONE, FAILED, CANCELLED, EXPIRED];

pub fn is_terminal(state: &str) -> bool {
    TERMINAL.contains(&state)
}

/// Open jobs one person may have at once (research R4).
pub const MAX_OPEN_PER_USER: i64 = 3;
/// Jobs one person may start in an hour (FR-016).
pub const MAX_PER_HOUR: i64 = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct JobRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub world_id: Uuid,
    pub actor_id: Option<Uuid>,
    pub new_actor_label: Option<String>,
    pub character_id: i64,
    pub sheet_owner: String,
    pub assistant_connection_id: Option<Uuid>,
    pub assistant_client: Option<String>,
    pub state: String,
    pub reason_code: Option<String>,
    pub reason_message: Option<String>,
    pub file_sha256: Option<String>,
    pub reading: Option<Value>,
    pub plan_hash: Option<String>,
    pub apply_input: Option<Value>,
    pub import_id: Option<Uuid>,
    pub used_session: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub state_at: DateTime<Utc>,
    pub review_expires_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

/// What starting a job needs.
#[derive(Debug, Clone)]
pub struct NewJob {
    pub user_id: Uuid,
    pub world_id: Uuid,
    pub actor_id: Option<Uuid>,
    pub new_actor_label: Option<String>,
    pub character_id: i64,
    pub sheet_owner: String,
    pub assistant_connection_id: Option<Uuid>,
    pub assistant_client: Option<String>,
}

#[derive(Debug)]
pub enum InsertError {
    TooManyOpen,
    TooManyThisHour,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for InsertError {
    fn from(e: sqlx::Error) -> Self {
        InsertError::Db(e)
    }
}

/// Queue a job, inside the caller's transaction, after the per-person limits.
/// A transaction-scoped advisory lock on the person makes the count and the
/// insert one step.
pub async fn insert(conn: &mut PgConnection, job: &NewJob) -> Result<Uuid, InsertError> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended('dndbeyond_import:' || $1::text, 0))",
        job.user_id.to_string()
    )
    .execute(&mut *conn)
    .await?;
    let counts = sqlx::query!(
        r#"SELECT
             count(*) FILTER (WHERE state NOT IN ('done', 'failed', 'cancelled', 'expired')) AS "open!",
             count(*) FILTER (WHERE created_at > now() - interval '1 hour') AS "hour!"
           FROM dndbeyond_import_jobs WHERE user_id = $1"#,
        job.user_id
    )
    .fetch_one(&mut *conn)
    .await?;
    if counts.open >= MAX_OPEN_PER_USER {
        return Err(InsertError::TooManyOpen);
    }
    if counts.hour >= MAX_PER_HOUR {
        return Err(InsertError::TooManyThisHour);
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO dndbeyond_import_jobs
           (id, user_id, world_id, actor_id, new_actor_label, character_id, sheet_owner,
            assistant_connection_id, assistant_client)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        id,
        job.user_id,
        job.world_id,
        job.actor_id,
        job.new_actor_label,
        job.character_id,
        job.sheet_owner,
        job.assistant_connection_id,
        job.assistant_client,
    )
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

pub async fn load(conn: &mut PgConnection, id: Uuid) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        r#"SELECT id, user_id, world_id, actor_id, new_actor_label, character_id, sheet_owner,
                  assistant_connection_id, assistant_client, state, reason_code, reason_message,
                  file_sha256, reading, plan_hash, apply_input, import_id, used_session,
                  created_at, updated_at, state_at, review_expires_at, finished_at
           FROM dndbeyond_import_jobs WHERE id = $1"#,
        id
    )
    .fetch_optional(conn)
    .await
}

/// An actor's jobs, newest first (the import page's history).
pub async fn for_actor(
    conn: &mut PgConnection,
    actor_id: Uuid,
    limit: i64,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        r#"SELECT id, user_id, world_id, actor_id, new_actor_label, character_id, sheet_owner,
                  assistant_connection_id, assistant_client, state, reason_code, reason_message,
                  file_sha256, reading, plan_hash, apply_input, import_id, used_session,
                  created_at, updated_at, state_at, review_expires_at, finished_at
           FROM dndbeyond_import_jobs WHERE actor_id = $1
           ORDER BY created_at DESC LIMIT $2"#,
        actor_id,
        limit
    )
    .fetch_all(conn)
    .await
}

/// Take the oldest job with work to do: a queued one (moved to
/// `downloading`) or an accepted one (`importing`). `None` when there is none
/// or every one is held by another worker.
///
/// `only_user` limits the claim to one person's jobs: tests share a database,
/// and production passes `None`.
pub async fn claim(
    conn: &mut PgConnection,
    only_user: Option<Uuid>,
) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as!(
        JobRow,
        r#"UPDATE dndbeyond_import_jobs j
           SET claimed_at = now(), heartbeat_at = now(), updated_at = now(),
               state = CASE WHEN j.state = 'queued' THEN 'downloading' ELSE j.state END,
               state_at = CASE WHEN j.state = 'queued' THEN now() ELSE j.state_at END
           WHERE j.id = (
             SELECT id FROM dndbeyond_import_jobs
             WHERE state IN ('queued', 'importing') AND claimed_at IS NULL
               AND ($1::uuid IS NULL OR user_id = $1)
             ORDER BY created_at
             FOR UPDATE SKIP LOCKED
             LIMIT 1
           )
           RETURNING j.id, j.user_id, j.world_id, j.actor_id, j.new_actor_label, j.character_id,
                     j.sheet_owner, j.assistant_connection_id, j.assistant_client, j.state,
                     j.reason_code, j.reason_message, j.file_sha256, j.reading,
                     j.plan_hash, j.apply_input, j.import_id, j.used_session, j.created_at,
                     j.updated_at, j.state_at, j.review_expires_at, j.finished_at"#,
        only_user
    )
    .fetch_optional(conn)
    .await
}

/// Move `from` → `to`. Whether it moved.
pub async fn advance(
    conn: &mut PgConnection,
    id: Uuid,
    from: &str,
    to: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = $3, state_at = now(), updated_at = now(), heartbeat_at = now()
         WHERE id = $1 AND state = $2",
        id,
        from,
        to
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn heartbeat(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE dndbeyond_import_jobs SET heartbeat_at = now() WHERE id = $1",
        id
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn mark_used_session(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE dndbeyond_import_jobs SET used_session = true WHERE id = $1",
        id
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// The sheet is read and planned: `parsing` → `ready_for_review`, released
/// by the worker, waiting for a person until `review_until`.
pub async fn ready_for_review(
    conn: &mut PgConnection,
    id: Uuid,
    pdf: &[u8],
    file_sha256: &str,
    reading: &Value,
    plan_hash: &str,
    review_until: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = 'ready_for_review', state_at = now(), updated_at = now(),
             pdf = $2, file_sha256 = $3, reading = $4, plan_hash = $5,
             review_expires_at = $6, claimed_at = NULL, heartbeat_at = NULL
         WHERE id = $1 AND state = 'parsing'",
        id,
        pdf,
        file_sha256,
        reading,
        plan_hash,
        review_until
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// A person (or their assistant) accepted the review: `ready_for_review` →
/// `importing`, unclaimed, for the worker to apply.
pub async fn accept(
    conn: &mut PgConnection,
    id: Uuid,
    apply_input: &Value,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = 'importing', state_at = now(), updated_at = now(),
             apply_input = $2, claimed_at = NULL, heartbeat_at = NULL
         WHERE id = $1 AND state = 'ready_for_review'",
        id,
        apply_input
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// `importing` → `done`, recording the import it made.
pub async fn finish(
    conn: &mut PgConnection,
    id: Uuid,
    import_id: Uuid,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = 'done', state_at = now(), updated_at = now(), finished_at = now(),
             import_id = $2, actor_id = $3, pdf = NULL, reading = NULL,
             claimed_at = NULL, heartbeat_at = NULL
         WHERE id = $1 AND state = 'importing'",
        id,
        import_id,
        actor_id
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// End an open job as failed, with a reason a person can act on. Whether it
/// ended here.
pub async fn fail(
    conn: &mut PgConnection,
    id: Uuid,
    code: &str,
    message: &str,
) -> Result<bool, sqlx::Error> {
    end(conn, id, FAILED, Some(code), Some(message)).await
}

/// Cancel an open job. Whether it was cancelled: not when it had already
/// ended or was being applied.
pub async fn cancel(conn: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = 'cancelled', state_at = now(), updated_at = now(), finished_at = now(),
             pdf = NULL, reading = NULL, claimed_at = NULL, heartbeat_at = NULL
         WHERE id = $1 AND state IN ('queued', 'downloading', 'parsing', 'ready_for_review')",
        id
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

async fn end(
    conn: &mut PgConnection,
    id: Uuid,
    state: &str,
    code: Option<&str>,
    message: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE dndbeyond_import_jobs
         SET state = $2, state_at = now(), updated_at = now(), finished_at = now(),
             reason_code = $3, reason_message = $4,
             pdf = NULL, reading = NULL, claimed_at = NULL, heartbeat_at = NULL
         WHERE id = $1 AND state NOT IN ('done', 'failed', 'cancelled', 'expired')",
        id,
        state,
        code,
        message
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The downloaded sheet a job holds, for the apply.
pub async fn pdf_of(conn: &mut PgConnection, id: Uuid) -> Result<Option<Vec<u8>>, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT pdf FROM dndbeyond_import_jobs WHERE id = $1", id)
            .fetch_optional(conn)
            .await?
            .flatten(),
    )
}

/// A job that ended, and the file it held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub id: Uuid,
}

/// Reviews nobody answered in time end as `expired` (research R4).
pub async fn expire_reviews(
    conn: &mut PgConnection,
    only_user: Option<Uuid>,
) -> Result<Vec<Ended>, sqlx::Error> {
    sqlx::query_as!(
        Ended,
        r#"WITH old AS (
             SELECT id FROM dndbeyond_import_jobs
             WHERE state = 'ready_for_review' AND review_expires_at < now()
               AND ($1::uuid IS NULL OR user_id = $1)
             FOR UPDATE SKIP LOCKED
           )
           UPDATE dndbeyond_import_jobs j
           SET state = 'expired', state_at = now(), updated_at = now(), finished_at = now(),
               reason_code = 'REVIEW_EXPIRED',
               reason_message = 'Nobody accepted the review in time. Start the import again.',
               pdf = NULL, reading = NULL
           FROM old WHERE j.id = old.id
           RETURNING j.id AS "id!""#,
        only_user
    )
    .fetch_all(conn)
    .await
}

/// Working jobs whose worker went quiet end as failed (research R4).
pub async fn fail_silent(
    conn: &mut PgConnection,
    silence_secs: i64,
    only_user: Option<Uuid>,
) -> Result<Vec<Ended>, sqlx::Error> {
    sqlx::query_as!(
        Ended,
        r#"WITH old AS (
             SELECT id FROM dndbeyond_import_jobs
             WHERE state IN ('downloading', 'parsing', 'importing')
               AND claimed_at IS NOT NULL
               AND heartbeat_at < now() - make_interval(secs => $1::bigint::double precision)
               AND ($2::uuid IS NULL OR user_id = $2)
             FOR UPDATE SKIP LOCKED
           )
           UPDATE dndbeyond_import_jobs j
           SET state = 'failed', state_at = now(), updated_at = now(), finished_at = now(),
               reason_code = 'INTERRUPTED',
               reason_message = 'The server stopped while importing. Start the import again.',
               pdf = NULL, reading = NULL, claimed_at = NULL, heartbeat_at = NULL
           FROM old WHERE j.id = old.id
           RETURNING j.id AS "id!""#,
        silence_secs,
        only_user
    )
    .fetch_all(conn)
    .await
}

/// Jobs that ended more than `days` ago are forgotten (research R4).
pub async fn purge_ended(conn: &mut PgConnection, days: i64) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM dndbeyond_import_jobs
         WHERE state IN ('done', 'failed', 'cancelled', 'expired')
           AND finished_at < now() - make_interval(days => $1::bigint::int)",
        days
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected())
}

/// Cancel every open job (the flag was switched off, FR-020).
pub async fn cancel_all_open(
    conn: &mut PgConnection,
    only_user: Option<Uuid>,
) -> Result<Vec<Ended>, sqlx::Error> {
    sqlx::query_as!(
        Ended,
        r#"WITH old AS (
             SELECT id FROM dndbeyond_import_jobs
             WHERE state IN ('queued', 'downloading', 'parsing', 'ready_for_review')
               AND ($1::uuid IS NULL OR user_id = $1)
             FOR UPDATE SKIP LOCKED
           )
           UPDATE dndbeyond_import_jobs j
           SET state = 'cancelled', state_at = now(), updated_at = now(), finished_at = now(),
               reason_code = 'SWITCHED_OFF',
               reason_message = 'D&D Beyond import was switched off on this server.',
               pdf = NULL, reading = NULL, claimed_at = NULL, heartbeat_at = NULL
           FROM old WHERE j.id = old.id
           RETURNING j.id AS "id!""#,
        only_user
    )
    .fetch_all(conn)
    .await
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
