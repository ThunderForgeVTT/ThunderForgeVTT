//! Spec 113 (research R1): lore changes reach the world's other members.
//!
//! Before this, a lore entry saved in the app recorded no world event, so
//! nobody else saw it until they reloaded. Every lore write now announces
//! [`EVENT_CODE_LORE_CHANGED`] after it commits. The payload names ids and a
//! `gmOnly` flag, never words (FR-030), and [`reaches_player`] decides, per
//! watcher, who hears of it; each client then reads again through the
//! ordinary reads, which the server filters for that reader.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::state::AppState;
use crate::world_events::{EVENT_CODE_LORE_CHANGED, record_world_event_pg};

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoreChange {
    /// An entry was created, saved, restored, moved, hidden or shown,
    /// deleted, or had its aliases, tags, imagery or kind changed. `gm_only`
    /// is whether the entry is hidden (before a delete, after anything else).
    Entry { id: Uuid, gm_only: bool },
    /// A relationship between two entries was added, changed or removed.
    /// `gm_only` when it is the Game Master's alone or either end is hidden.
    Relationship { ids: [Uuid; 2], gm_only: bool },
    /// Something about the whole world's lore: its relationship types
    /// (`gm_only: false`) or its linking setting (`gm_only: true`).
    World { gm_only: bool },
}

impl LoreChange {
    /// The event's payload: ids and the flag, nothing else.
    pub fn payload(&self) -> Value {
        match *self {
            LoreChange::Entry { id, gm_only } => {
                json!({ "scope": "entry", "loreEntryId": id, "gmOnly": gm_only })
            }
            LoreChange::Relationship { ids, gm_only } => {
                json!({ "scope": "relationship", "loreEntryIds": ids, "gmOnly": gm_only })
            }
            LoreChange::World { gm_only } => json!({ "scope": "world", "gmOnly": gm_only }),
        }
    }
}

/// Announce `change`, after the write has committed. Best-effort, as every
/// announcement is: `record_world_event_pg` logs a failure, and the write
/// stands.
pub async fn announce_lore_changed_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    change: LoreChange,
    caller: Uuid,
) {
    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_LORE_CHANGED,
        Some(change.payload()),
        caller,
    )
    .await;
}

/// Announce a change to the entry `id`, reading whether it is hidden now.
/// Does nothing for an entry that is gone (use [`announce_lore_changed_pg`]
/// with what was known before a delete).
pub async fn announce_entry_pg(conn: &mut sqlx::PgConnection, id: Uuid, caller: Uuid) {
    let row = sqlx::query!(
        "SELECT world_id, hidden FROM world_lore_entries WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await;
    if let Ok(Some(row)) = row {
        announce_lore_changed_pg(
            conn,
            row.world_id,
            LoreChange::Entry {
                id,
                gm_only: row.hidden,
            },
            caller,
        )
        .await;
    }
}

/// [`announce_entry_pg`] on a connection of its own, for callers that hold
/// none (taken after theirs was released, never beside it).
pub async fn announce_entry(state: &AppState, id: Uuid, caller: Uuid) {
    if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
        announce_entry_pg(&mut conn, id, caller).await;
    }
}

/// [`announce_lore_changed_pg`] on a connection of its own.
pub async fn announce(state: &AppState, world_id: Uuid, change: LoreChange, caller: Uuid) {
    if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
        announce_lore_changed_pg(&mut conn, world_id, change, caller).await;
    }
}

/// Whether the payload says only whoever runs the world may hear of it
/// without a further check. Unreadable payloads are treated as GM-only.
pub fn is_gm_only(payload: Option<&Value>) -> bool {
    payload
        .and_then(|p| p.get("gmOnly"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// The entry ids a payload names.
fn named_ids(payload: &Value) -> Vec<Uuid> {
    let one = payload
        .get("loreEntryId")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok());
    let many = payload
        .get("loreEntryIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter_map(|s| Uuid::parse_str(s).ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    one.into_iter().chain(many).collect()
}

/// Whether a watcher who does **not** run the world may receive a lore event
/// with this payload: any event that is not GM-only; a GM-only one only when
/// they may see every entry it names (a hidden entry shown to them); a
/// GM-only world-scope event never.
pub async fn reaches_player(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    payload: Option<&Value>,
) -> bool {
    if !is_gm_only(payload) {
        return true;
    }
    let Some(payload) = payload else {
        return false;
    };
    let ids = named_ids(payload);
    if ids.is_empty() {
        return false;
    }
    for id in ids {
        let seen = crate::auth::lore_visibility::is_lore_visible_pg(
            conn,
            Viewer::caller(user_id, is_admin),
            id,
        )
        .await
        .unwrap_or(false);
        if !seen {
            return false;
        }
    }
    true
}

/// When the current request is an assistant's tool call, tag each entry it
/// wrote as AI-assisted (spec 107), marking the revision it made since
/// `since`. For writes that touch several entries at once, which the MCP
/// executor's one-content tagging cannot name. Takes its own connection;
/// call it holding none.
pub async fn mark_assistant_lore_writes(
    ctx: &async_graphql::Context<'_>,
    state: &AppState,
    world_id: Uuid,
    entry_ids: &[Uuid],
    since: chrono::NaiveDateTime,
) {
    let Some(call) = ctx.data_opt::<crate::mcp::grant::McpCall>() else {
        return;
    };
    if entry_ids.is_empty() {
        return;
    }
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return;
    };
    for id in entry_ids {
        let _ = crate::mcp::provenance::record_assistant_write_pg(
            &mut conn,
            &crate::mcp::provenance::AssistantWrite {
                kind: crate::mcp::provenance::Kind::LoreEntry,
                content_id: *id,
                world_id: Some(world_id),
                connection_id: Some(call.connection_id),
                user_id: call.user_id,
                client_name: &call.client_name,
                tool: &call.tool,
                bytes: 0,
                since,
            },
        )
        .await;
    }
}

#[cfg(test)]
#[path = "lore_events_tests.rs"]
mod tests;
