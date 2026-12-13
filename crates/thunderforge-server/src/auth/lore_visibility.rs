//! Who may see a lore entry (spec 105, research R4).
//!
//! # The rule, stated once
//!
//! - An entry that is not **hidden** is seen by every member of its world,
//!   as every entry was before spec 105.
//! - A **hidden** entry (a draft, or a secret) is seen by whoever runs the
//!   world, and by a member who:
//!   - was shown it, through the party or a character they hold
//!     (`reveals`); or
//!   - holds an explicit `world_lore_permissions` row on it, which a Game
//!     Master grants to let a player edit or read one entry.
//!
//! Hidden answers exactly like missing: a by-id or by-slug read of a hidden
//! entry finds nothing, so probing addresses tells a player nothing.
//!
//! Every read of lore goes through here: lists, single reads, search,
//! "linked from", link rendering, and the image route. That is what makes
//! FR-027 hold: there is no second path to forget.
//!
//! # Why this is not a permission level
//!
//! For the reason `npc_visibility` gives: `Viewer`, the ladder's floor, is
//! also every member's default, so the ladder cannot say "hidden".

use std::collections::HashSet;

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::npc_visibility::held_in_world;
use crate::auth::reveals::{RevealTarget, is_revealed, revealed_in_world};
use crate::auth::viewer::Viewer;
use crate::models::LoreEntry;
use crate::schema::{world_lore_entries, world_lore_permissions};
use crate::state::AppState;

/// What the rule needs to know about an entry.
#[derive(Clone, Copy, Debug)]
pub struct LoreVisibility {
    pub id: Uuid,
    pub hidden: bool,
}

impl From<&LoreEntry> for LoreVisibility {
    fn from(entry: &LoreEntry) -> Self {
        LoreVisibility {
            id: entry.id,
            hidden: entry.hidden,
        }
    }
}

/// The hidden entries of `world_id` this viewer was granted outright.
fn granted_in_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> QueryResult<HashSet<Uuid>> {
    Ok(world_lore_permissions::table
        .inner_join(world_lore_entries::table)
        .filter(world_lore_permissions::world_member_user_id.eq(user_id))
        .filter(world_lore_entries::world_id.eq(world_id))
        .select(world_lore_permissions::lore_entry_id)
        .load::<Uuid>(conn)?
        .into_iter()
        .collect())
}

/// The entries of one world a viewer may see, from a list already loaded.
/// Every row must belong to `world_id`.
pub fn retain_visible_sync<T>(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    rows: Vec<T>,
    visibility: impl Fn(&T) -> LoreVisibility,
) -> QueryResult<Vec<T>> {
    if rows.iter().all(|row| !visibility(row).hidden) || viewer.runs_world(conn, world_id) {
        return Ok(rows);
    }
    let held = held_in_world(conn, viewer.user_id, world_id)?;
    let shown = revealed_in_world(conn, world_id, RevealTarget::LoreEntry, &held)?;
    let granted = granted_in_world(conn, viewer.user_id, world_id)?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let v = visibility(row);
            !v.hidden || shown.contains(&v.id) || granted.contains(&v.id)
        })
        .collect())
}

/// [`retain_visible_sync`] for loaded entries, off the async runtime.
pub async fn retain_visible_lore(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    rows: Vec<LoreEntry>,
) -> GraphQLResult<Vec<LoreEntry>> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || {
        retain_visible_sync(&mut conn, viewer, world_id, rows, |entry| {
            LoreVisibility::from(entry)
        })
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Failed to load lore entries"))
}

/// Whether this viewer may see this entry. `false` for an entry that does not
/// exist, so the two cannot be told apart.
pub fn is_lore_visible_sync(
    conn: &mut PgConnection,
    viewer: Viewer,
    entry_id: Uuid,
) -> QueryResult<bool> {
    let Some((world_id, hidden)) = world_lore_entries::table
        .filter(world_lore_entries::id.eq(entry_id))
        .select((world_lore_entries::world_id, world_lore_entries::hidden))
        .first::<(Uuid, bool)>(conn)
        .optional()?
    else {
        return Ok(false);
    };
    if !hidden || viewer.runs_world(conn, world_id) {
        return Ok(true);
    }
    let granted = diesel::select(diesel::dsl::exists(
        world_lore_permissions::table
            .filter(world_lore_permissions::lore_entry_id.eq(entry_id))
            .filter(world_lore_permissions::world_member_user_id.eq(viewer.user_id)),
    ))
    .get_result::<bool>(conn)?;
    if granted {
        return Ok(true);
    }
    let held = held_in_world(conn, viewer.user_id, world_id)?;
    is_revealed(conn, RevealTarget::LoreEntry, entry_id, &held)
}

/// The refusal a hidden entry meets, in the words a missing one gets.
pub fn lore_not_found() -> Error {
    Error::new("Lore entry not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

/// Refuses a read of an entry this viewer may not see, as if it did not exist.
pub async fn require_lore_visible(
    state: &AppState,
    viewer: Viewer,
    entry_id: Uuid,
) -> GraphQLResult<()> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let visible =
        tokio::task::spawn_blocking(move || is_lore_visible_sync(&mut conn, viewer, entry_id))
            .await
            .map_err(|_| Error::new("Failed to spawn blocking task"))?
            .map_err(|_| Error::new("Failed to load lore entry"))?;
    if visible {
        Ok(())
    } else {
        Err(lore_not_found())
    }
}

#[cfg(test)]
#[path = "lore_visibility_tests.rs"]
mod tests;
