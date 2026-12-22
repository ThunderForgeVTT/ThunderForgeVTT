//! What a person has been told about their own account.
//!
//! Spec 039 FR-028, data-model.md § 6.
//!
//! # The durable half, not the delivery
//!
//! There is no mailer behind this. Spec 040 owns delivery; what this module
//! owns is the fact that the telling happened — a row written in the same
//! breath as the thing it is about, readable by the person it is addressed to
//! whenever they look. When mail arrives, it delivers these rows.
//!
//! # Why the words are not stored
//!
//! A notice is `kind` plus `payload`, rendered by the client. The opposite of
//! `attestation`, on purpose: an agreement's value is that its exact words are
//! fixed, and a notice's value is that it was produced — so a wording fix
//! should reach every notice ever written, not require rewriting them.

use crate::models::AccountNotice;
use crate::state::AppState;

/// `kind`, mirrored by the migration's CHECK constraint.
pub mod kind {
    /// A strike was recorded: what it was for, that it counts, how many remain,
    /// when it stops counting (FR-028).
    pub const STRIKE_RECORDED: &str = "strike_recorded";
    /// The strike that reached the suspension rung (FR-018).
    pub const PUBLISHING_SUSPENDED: &str = "publishing_suspended";
    /// The third strike: disabled, the window's end date, and — in the first
    /// sentence — that deletion is irreversible (FR-030, FR-036).
    pub const ACCOUNT_DISABLED: &str = "account_disabled";
    /// An appeal was decided, either way (FR-033).
    pub const APPEAL_RESOLVED: &str = "appeal_resolved";
    /// Restored without anybody asking — a strike aged out, or a case was
    /// resolved in the person's favour (FR-035).
    pub const ACCOUNT_RESTORED: &str = "account_restored";
    /// To a player: the world their character lived in was deleted with its
    /// creator's account, and the character was moved to them first.
    pub const ACTOR_RESCUED: &str = "actor_rescued";
    /// To a sharer: a takedown against what they shared reached the copies
    /// people had taken of it (FR-024).
    pub const SHARE_TAKEN_DOWN: &str = "share_taken_down";
    /// To an adopter: a copy they took was disabled because its source was
    /// taken down. Worded so it is plain they are accused of nothing
    /// (FR-023b), and naming neither the claimant nor the source.
    pub const ADOPTED_COPY_DISABLED: &str = "adopted_copy_disabled";
    /// To an adopter: the copy came back with its source, without their
    /// asking (FR-023d).
    pub const ADOPTED_COPY_RESTORED: &str = "adopted_copy_restored";
    /// To whoever asked for a generated picture: an administrator read its
    /// description while handling a report about it (spec 124 FR-010).
    pub const PROMPT_VIEWED: &str = "prompt_viewed";
    /// To a sharer: someone asked their shared generator for something that
    /// waits for their approval (spec 125 D16).
    pub const SHARED_REQUEST_WAITING: &str = "shared_request_waiting";
    /// To a sharer: the Game Master stopped their share, or turned sharing
    /// off in its world (spec 125 D16).
    pub const SHARE_STOPPED: &str = "share_stopped";
}

/// Write one notice, on a connection the caller already holds — so it lands
/// with the event it describes rather than after it.
pub async fn record(
    conn: &mut sqlx::PgConnection,
    account_id: uuid::Uuid,
    kind: &str,
    subject_ref: Option<serde_json::Value>,
    payload: Option<serde_json::Value>,
) -> Result<uuid::Uuid, sqlx::Error> {
    let id = uuid::Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO account_notices (id, account_id, kind, subject_ref, payload)
         VALUES ($1, $2, $3, $4, $5)",
        id,
        account_id,
        kind,
        subject_ref,
        payload,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// One account's notices, newest first.
pub async fn for_account(
    state: &AppState,
    account_id: uuid::Uuid,
    limit: i64,
) -> Result<Vec<AccountNotice>, String> {
    sqlx::query_as!(
        AccountNotice,
        "SELECT id, account_id, kind, subject_ref, payload, created_at, read_at
         FROM account_notices
         WHERE account_id = $1
         ORDER BY created_at DESC
         LIMIT $2",
        account_id,
        limit,
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| "Failed to read the notices".to_string())
}
