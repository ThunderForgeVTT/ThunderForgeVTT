//! Spec 048 FR-038, FR-038a, FR-038b: a refused use of content the world has
//! not adopted is reported to the Game Master, as facts, and never when the
//! client was only stale.
//!
//! The guard refuses (`guard.rs`), and the refusal carries the piece and the
//! character in its extensions. Each resolver hands its result to
//! [`on_refusal`], which reads them back and records the attempt.
//!
//! - **Stale** (FR-038b): the client sends `x-tf-last-event`, the newest world
//!   event it has applied. If the piece has a decision (event 41) newer than
//!   that, or the header is missing, the client may just not have caught up:
//!   nothing is stored, and the suppression is logged on the
//!   `thunderforge.unadopted_use_attempts` target. A piece with no decision
//!   at all was never delivered to anyone, so no client is stale about it,
//!   and it is always reported.
//! - **Window**: one report per (character, piece) per ten minutes. A later
//!   attempt in the window is counted on the row and posts nothing.
//! - **The report** is a GM-only chat message that says what happened and not
//!   why (FR-038a).

use async_graphql::{Context, Error, Result as GraphQLResult, Value as GqlValue};
use chrono::{Duration, NaiveDateTime, Utc};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::guard::NOT_ADOPTED_CODE;
use super::{StagedContent, StagedState};
use crate::compendium::origin::ContentOrigin;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_CHAT_MESSAGE, EVENT_CODE_STAGED_CONTENT_DECIDED, record_world_event_pg,
};

/// The header the web client sends with every GraphQL request.
pub const LAST_EVENT_HEADER: &str = "x-tf-last-event";

/// The newest world event the caller's client has applied, from
/// `x-tf-last-event`. Put into the request's data by the HTTP handler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastEvent(pub Option<i64>);

impl LastEvent {
    /// Read from the header's value; anything unreadable counts as missing.
    pub fn from_header(value: Option<&str>) -> Self {
        Self(
            value
                .and_then(|v| v.trim().parse::<i64>().ok())
                .filter(|id| *id >= 0),
        )
    }
}

/// How long one report covers.
pub const WINDOW_MINUTES: i64 = 10;

/// The log target for an attempt that could not be recorded (research R16).
const TARGET: &str = crate::sheet_import::telemetry::UNADOPTED_USE_ATTEMPTS;

/// What became of an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The first in its window: recorded and posted to the GM.
    Reported { chat_message_id: Uuid },
    /// Within a window already reported: counted only.
    Counted,
    /// The client may only have been stale: nothing stored.
    SuppressedStale,
}

impl Outcome {
    /// The `result` attribute: one of `telemetry::ATTEMPT_RESULTS`. A
    /// counted attempt is the window's rate limit at work.
    pub fn result(&self) -> &'static str {
        match self {
            Self::Reported { .. } => "reported",
            Self::Counted => "rate_limited",
            Self::SuppressedStale => "suppressed_stale",
        }
    }
}

/// The facts, in the order FR-038a names them.
pub fn report_sentence(player: &str, piece: &str, character: &str, at: NaiveDateTime) -> String {
    format!(
        "{player} tried to use {piece} on {character} at {}. It came in with the character and has not been adopted.",
        at.format("%Y-%m-%d %H:%M UTC")
    )
}

/// The newest decision on a piece, if it has one.
async fn latest_decision(
    conn: &mut PgConnection,
    piece: &StagedContent,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT max(id) FROM world_events
         WHERE world_id = $1 AND event_code = $2 AND token_event->>'stagedId' = $3",
        piece.world_id,
        EVENT_CODE_STAGED_CONTENT_DECIDED,
        piece.id.to_string(),
    )
    .fetch_one(&mut *conn)
    .await
}

/// Record one refused attempt by `user_id` to use `staged_id` on `actor_id`.
pub async fn record_attempt(
    conn: &mut PgConnection,
    user_id: Uuid,
    staged_id: Uuid,
    actor_id: Option<Uuid>,
    operation: &str,
    last_event: LastEvent,
    now: NaiveDateTime,
) -> Result<Option<Outcome>, sqlx::Error> {
    let piece = sqlx::query_as!(
        StagedContent,
        r#"SELECT id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                  field_values, origin AS "origin: ContentOrigin", state AS "state: StagedState",
                  differs_from, first_actor_id, adopted_ability_id, adopted_item_id,
                  decided_by, decided_at, created_at, created_by, updated_by
           FROM world_staged_content WHERE id = $1 LIMIT 1"#,
        staged_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    // A share names no character; the one it came in with stands in.
    let Some(actor_id) = actor_id.or(piece.first_actor_id) else {
        return Ok(None);
    };

    if let Some(decided) = latest_decision(conn, &piece).await?
        && last_event.0.is_none_or(|seen| seen < decided)
    {
        crate::sheet_import::telemetry::record_attempt(Outcome::SuppressedStale.result());
        return Ok(Some(Outcome::SuppressedStale));
    }

    let mut tx = conn.begin().await?;
    let since = now - Duration::minutes(WINDOW_MINUTES);
    let open = sqlx::query_scalar!(
        "SELECT id FROM world_unadopted_use_attempts
         WHERE actor_id = $1 AND staged_id = $2 AND first_at > $3
         ORDER BY first_at DESC
         LIMIT 1
         FOR UPDATE",
        actor_id,
        staged_id,
        since,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = open {
        sqlx::query!(
            "UPDATE world_unadopted_use_attempts
             SET attempts = attempts + 1, last_at = $2, updated_by = $3
             WHERE id = $1",
            id,
            now,
            user_id,
        )
        .execute(&mut *tx)
        .await?;
        crate::sheet_import::telemetry::record_attempt(Outcome::Counted.result());
        tx.commit().await?;
        return Ok(Some(Outcome::Counted));
    }

    let player = sqlx::query_scalar!("SELECT username FROM users WHERE id = $1 LIMIT 1", user_id)
        .fetch_one(&mut *tx)
        .await?;
    let character = sqlx::query_scalar!(
        "SELECT label FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    let message_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_chat_messages (id, world_id, scene_id, author_user_id, author_label,
             body, gm_only, speaker_token_id, speaker_label)
         VALUES ($1, $2, NULL, $3, 'ThunderForge', $4, true, NULL, NULL)",
        message_id,
        piece.world_id,
        user_id,
        report_sentence(&player, &piece.name, &character, now),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO world_unadopted_use_attempts (world_id, actor_id, staged_id, user_id,
             operation, reported, chat_message_id, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, true, $6, $4, $4)",
        piece.world_id,
        actor_id,
        staged_id,
        user_id,
        operation,
        message_id,
    )
    .execute(&mut *tx)
    .await?;
    // Id only, as every chat message: the body never rides the bus.
    let _ = record_world_event_pg(
        &mut tx,
        piece.world_id,
        EVENT_CODE_CHAT_MESSAGE,
        Some(serde_json::json!({ "messageId": message_id })),
        user_id,
    )
    .await;
    let outcome = Outcome::Reported {
        chat_message_id: message_id,
    };
    crate::sheet_import::telemetry::record_attempt(outcome.result());
    tx.commit().await?;
    Ok(Some(outcome))
}

fn uuid_extension(error: &Error, key: &str) -> Option<Uuid> {
    match error.extensions.as_ref()?.get(key)? {
        GqlValue::String(value) => value.parse().ok(),
        _ => None,
    }
}

fn is_not_adopted(error: &Error) -> bool {
    matches!(
        error.extensions.as_ref().and_then(|ext| ext.get("code")),
        Some(GqlValue::String(code)) if code == NOT_ADOPTED_CODE
    )
}

/// Report a `CONTENT_NOT_ADOPTED` refusal, then return the result as it was.
/// Reporting never changes what the caller is told: a failure to record is
/// logged, and the refusal stands.
pub async fn on_refusal<T>(
    ctx: &Context<'_>,
    state: &AppState,
    user_id: Uuid,
    operation: &'static str,
    result: GraphQLResult<T>,
) -> GraphQLResult<T> {
    let Err(error) = &result else {
        return result;
    };
    if !is_not_adopted(error) {
        return result;
    }
    let Some(staged_id) = uuid_extension(error, "stagedId") else {
        return result;
    };
    let actor_id = uuid_extension(error, "actorId");
    let last_event = ctx.data_opt::<LastEvent>().copied().unwrap_or_default();
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        tracing::warn!(target: TARGET, "no connection to record an attempt");
        return result;
    };
    let recorded = record_attempt(
        &mut conn,
        user_id,
        staged_id,
        actor_id,
        operation,
        last_event,
        Utc::now().naive_utc(),
    )
    .await;
    if recorded.is_err() {
        tracing::warn!(target: TARGET, operation, %staged_id, "failed to record an attempt");
    }
    result
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
