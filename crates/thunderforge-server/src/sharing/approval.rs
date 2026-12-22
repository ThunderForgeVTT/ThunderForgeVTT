//! Spec 125 (research D6): the sharer's decision on a request that waits
//! for it. Only the share's sharer decides; anyone else's attempt, and an
//! unknown id, read alike ("No such request") and are recorded (D3). A
//! request already decided reads the same to its sharer, unrecorded.
//!
//! Approving puts the request back in the queue (`queued_at`, D7) and wakes
//! the sharer's generator; declining ends it with the sharer's reason;
//! a request awaiting a day lapses in the sweep. Neither a declined nor a
//! lapsed request counts against any limit. The kind does its part through
//! [`super::kinds::ShareableKind::on_decided`].

use async_graphql::Result as GraphQLResult;
use sqlx::PgConnection;
use uuid::Uuid;

use super::kinds::{self, Decision};
use super::{SharedRequestRow, metrics, refusal};
use crate::connection_refusals::{self, Kind};
use crate::state::AppState;

/// The refusal for a request the caller cannot decide.
pub const NO_SUCH_REQUEST: &str = "No such request";

/// A decline's reason, at most.
pub const REASON_MAX: usize = 300;

/// How long a request waits for a decision before it lapses.
pub const LAPSE_AFTER_HOURS: i64 = 24;

fn db(_: sqlx::Error) -> async_graphql::Error {
    async_graphql::Error::new("Failed to reach the database")
}

/// One shared request by id.
pub async fn load_request(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<SharedRequestRow>, sqlx::Error> {
    sqlx::query_as!(
        SharedRequestRow,
        "SELECT id, share_id, world_id, asker_id, asker_name, kind, subject_id, approval,
                decided_at, decline_reason, counts, created_at
         FROM shared_requests WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The request, if it awaits `user`'s decision; else the refusal, recorded
/// when it was not the caller's to decide.
async fn awaiting_for(
    conn: &mut PgConnection,
    user: Uuid,
    id: Uuid,
    path: &'static str,
) -> GraphQLResult<(SharedRequestRow, String)> {
    connection_refusals::admit(conn, user).await.map_err(db)??;
    let found = sqlx::query!(
        "SELECT r.approval, s.sharer_name FROM shared_requests r
         JOIN connection_shares s ON s.id = r.share_id
         WHERE r.id = $1 AND s.sharer_id = $2",
        id,
        user
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    let Some(found) = found else {
        let _ = connection_refusals::record(conn, Some(user), Kind::LocalAi, path).await;
        return Err(refusal("NOT_FOUND", NO_SUCH_REQUEST));
    };
    if found.approval != super::Approval::Awaiting.as_str() {
        return Err(refusal("NOT_FOUND", NO_SUCH_REQUEST));
    }
    let row = load_request(conn, id)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", NO_SUCH_REQUEST))?;
    Ok((row, found.sharer_name))
}

/// The sharer approves: the request joins the queue now.
pub async fn approve(
    state: &AppState,
    user: Uuid,
    request_id: Uuid,
) -> GraphQLResult<SharedRequestRow> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let (row, sharer_name) =
        awaiting_for(&mut conn, user, request_id, "graphql.approveSharedRequest").await?;
    // Approving starts work in the world: a paused world waits (spec 051).
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, row.world_id).await?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(db)?;
    let moved = sqlx::query!(
        "UPDATE shared_requests SET approval = 'approved', decided_at = now(), updated_by = $2
         WHERE id = $1 AND approval = 'awaiting'",
        request_id,
        user
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?
    .rows_affected();
    if moved == 0 {
        return Err(refusal("NOT_FOUND", NO_SUCH_REQUEST));
    }
    let changed = match kinds::kind(&row.kind) {
        Some(kind) => kind
            .on_decided(&mut tx, row.subject_id, &Decision::Approved, &sharer_name)
            .await
            .map_err(db)?,
        None => Vec::new(),
    };
    tx.commit().await.map_err(db)?;
    let row = load_request(&mut conn, request_id)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", NO_SUCH_REQUEST))?;
    drop(conn);
    metrics::request("approved");
    for id in changed {
        state.image_generation.changed(id);
    }
    state.image_generation.wake(user);
    Ok(row)
}

/// The sharer declines, with an optional reason the asker sees.
pub async fn decline(
    state: &AppState,
    user: Uuid,
    request_id: Uuid,
    reason: Option<String>,
) -> GraphQLResult<SharedRequestRow> {
    let reason = reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    if reason
        .as_deref()
        .is_some_and(|r| r.chars().count() > REASON_MAX)
    {
        return Err(refusal(
            "REASON_TOO_LONG",
            format!("A reason is at most {REASON_MAX} characters."),
        ));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let (row, sharer_name) =
        awaiting_for(&mut conn, user, request_id, "graphql.declineSharedRequest").await?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(db)?;
    let moved = sqlx::query!(
        "UPDATE shared_requests
         SET approval = 'declined', counts = false, decided_at = now(), decline_reason = $3,
             updated_by = $2
         WHERE id = $1 AND approval = 'awaiting'",
        request_id,
        user,
        reason
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?
    .rows_affected();
    if moved == 0 {
        return Err(refusal("NOT_FOUND", NO_SUCH_REQUEST));
    }
    let changed = match kinds::kind(&row.kind) {
        Some(kind) => kind
            .on_decided(
                &mut tx,
                row.subject_id,
                &Decision::Declined(reason),
                &sharer_name,
            )
            .await
            .map_err(db)?,
        None => Vec::new(),
    };
    tx.commit().await.map_err(db)?;
    let row = load_request(&mut conn, request_id)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", NO_SUCH_REQUEST))?;
    drop(conn);
    metrics::request("declined");
    for id in changed {
        state.image_generation.changed(id);
    }
    Ok(row)
}

/// The sweep's part: every request awaiting a decision for a day lapses.
/// The subjects that changed, for their followers.
pub async fn lapse_due(conn: &mut PgConnection) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let lapsed = sqlx::query!(
        "UPDATE shared_requests r
         SET approval = 'lapsed', counts = false, decided_at = now()
         FROM connection_shares s
         WHERE s.id = r.share_id AND r.approval = 'awaiting'
           AND r.created_at < now() - make_interval(hours => $1)
         RETURNING r.kind, r.subject_id, s.sharer_name",
        LAPSE_AFTER_HOURS as i32
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut changed = Vec::new();
    for row in &lapsed {
        if let Some(kind) = kinds::kind(&row.kind) {
            changed.extend(
                kind.on_decided(&mut tx, row.subject_id, &Decision::Lapsed, &row.sharer_name)
                    .await?,
            );
        }
    }
    tx.commit().await?;
    for _ in &lapsed {
        metrics::request("lapsed");
    }
    Ok(changed)
}
