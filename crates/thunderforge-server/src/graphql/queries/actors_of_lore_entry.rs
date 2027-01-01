//! `actorsOfLoreEntry(loreEntryId)` (spec 132): who lives in a place, or
//! belongs to a faction.

use async_graphql::{Context, Object, SimpleObject};
use uuid::Uuid;

use crate::actor_affiliations::AffiliationKind;
use crate::auth::lore_visibility::{is_lore_visible_pg, lore_not_found};
use crate::auth::npc_visibility::{Visibility, retain_visible_sync_pg};
use crate::auth::viewer::{Viewer, viewer_for};
use crate::auth::world_membership::require_world_member_pg;
use crate::graphql::*;
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// An actor whose home town or faction is a lore entry.
#[derive(SimpleObject, Clone, PartialEq, Debug)]
pub struct LoreEntryActor {
    pub actor_id: Uuid,
    pub label: String,
    pub is_npc: bool,
    /// How it belongs: it lives here, or it is a member.
    pub kind: AffiliationKind,
}

struct Row {
    id: Uuid,
    owned_by: Uuid,
    label: String,
    is_npc: bool,
    visible_to_players: bool,
    kind: String,
}

/// The world of an entry, or the refusal a hidden one meets.
async fn world_of(state: &AppState, entry_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_entries WHERE id = $1",
        entry_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load lore entry"))?
    .ok_or_else(lore_not_found)
}

/// Testable core of `actorsOfLoreEntry`.
pub async fn actors_of_lore_entry_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    entry_id: Uuid,
) -> GraphQLResult<Vec<LoreEntryActor>> {
    let failed = |_: sqlx::Error| Error::new("Failed to load who belongs here");
    let mut conn = crate::db::acquire(&state.pg).await.map_err(failed)?;
    let member = viewer.is_admin
        || require_world_member_pg(&mut conn, viewer.user_id, world_id)
            .await
            .is_ok();
    let readable = member
        && is_lore_visible_pg(&mut conn, viewer, entry_id)
            .await
            .map_err(failed)?
        && crate::moderation::taken_down_among_pg(&mut conn, "world_lore_entry", &[entry_id])
            .await
            .map_err(failed)?
            .is_empty();
    if !readable {
        return Err(lore_not_found());
    }

    let rows = sqlx::query_as!(
        Row,
        "SELECT a.id, a.owned_by, a.label, a.is_npc, a.visible_to_players, f.kind
         FROM world_actor_affiliations f
         JOIN world_actors a ON a.id = f.actor_id
         WHERE f.lore_entry_id = $1 AND a.world_id = $2
         ORDER BY lower(a.label), a.id",
        entry_id,
        world_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(failed)?;
    let rows = retain_visible_sync_pg(&mut conn, viewer, world_id, rows, |row| Visibility {
        id: row.id,
        owned_by: row.owned_by,
        is_npc: row.is_npc,
        visible_to_players: row.visible_to_players,
    })
    .await
    .map_err(failed)?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let taken_down = crate::moderation::taken_down_among_pg(&mut conn, "world_actor", &ids)
        .await
        .map_err(failed)?;
    Ok(rows
        .into_iter()
        .filter(|row| !taken_down.contains(&row.id))
        .filter_map(|row| {
            Some(LoreEntryActor {
                kind: AffiliationKind::from_db_str(&row.kind)?,
                actor_id: row.id,
                label: row.label,
                is_npc: row.is_npc,
            })
        })
        .collect())
}

#[derive(Default)]
pub struct ActorsOfLoreEntryQuery;

#[Object]
impl ActorsOfLoreEntryQuery {
    /// The actors you may see whose home town or faction is this lore entry.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn actors_of_lore_entry(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<LoreEntryActor>> {
        let state = app_state(ctx)?;
        authenticated_user(ctx)?;
        let world_id = world_of(state, lore_entry_id).await?;
        let viewer = viewer_for(ctx, world_id).await?;
        actors_of_lore_entry_impl(state, viewer, world_id, lore_entry_id).await
    }
}
