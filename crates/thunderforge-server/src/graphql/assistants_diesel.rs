//! What `graphql/assistants.rs` keeps on Diesel for a caller outside the
//! assistants area: `graphql::types`'s `assistantCapabilities` calls
//! [`blocking`] with [`capabilities_for`]. It switches to
//! [`super::capabilities_for_pg`] and this file goes in Phase 5 (spec 109).

use async_graphql::Result;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use super::WorldAssistantCapabilities;
use crate::mcp::grant::world_capabilities;
use crate::schema::world_assistant_capabilities;
use crate::state::AppState;

/// Who changed a world's capabilities last, and when. On Diesel for
/// [`capabilities_for`] (spec 109).
fn capabilities_changed(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> QueryResult<Option<(Uuid, DateTime<Utc>)>> {
    world_assistant_capabilities::table
        .find(world_id)
        .select((
            world_assistant_capabilities::updated_by,
            world_assistant_capabilities::updated_at,
        ))
        .first(conn)
        .optional()
}

/// A world's capabilities as `viewer` may see them. On Diesel for
/// `graphql::types`'s `assistantCapabilities` until it moves to
/// [`super::capabilities_for_pg`] (spec 109).
pub fn capabilities_for(
    conn: &mut PgConnection,
    world_id: Uuid,
    runs: bool,
) -> QueryResult<WorldAssistantCapabilities> {
    let caps = world_capabilities(conn, world_id)?;
    let (updated_by, updated_at) = match (runs, capabilities_changed(conn, world_id)?) {
        (true, Some((by, at))) => (
            Some(crate::sheet_import::records::person(conn, by)?.into()),
            Some(at),
        ),
        _ => (None, None),
    };
    Ok(WorldAssistantCapabilities {
        players_connect: caps.players_connect,
        players_write: caps.players_write,
        game_masters_connect: caps.game_masters_connect,
        gm_character_write: caps.gm_character_write,
        updated_by,
        updated_at,
    })
}

/// Runs Diesel work off the runtime. Kept for `graphql::types`'s
/// `assistantCapabilities` until it moves to [`super::capabilities_for_pg`]
/// (spec 109).
pub(crate) async fn blocking<T: Send + 'static, E: std::fmt::Display + Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&mut PgConnection) -> std::result::Result<T, E> + Send + 'static,
) -> Result<T> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || work(&mut conn))
        .await
        .map_err(|_| async_graphql::Error::new("Failed to spawn blocking task"))?
        .map_err(|e| async_graphql::Error::new(e.to_string()))
}
