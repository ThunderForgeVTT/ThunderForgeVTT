//! Spec 105 US3 (FR-016, FR-018): what the player's home is built from.
//!
//! `myCharacters(worldId)` is the characters the reader holds in a world:
//! the one they claimed first, then any other player character they own.
//! It answers for the `Viewer`, so a Game Master seeing the world as a
//! player gets that player's characters.
//!
//! `updateWorldPlayersRecap` is the Game Master's "last time", written for
//! the players and read by every member, separate from their own notes.

use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::viewer::{Viewer, viewer_for};
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::GraphQLWorld;
use crate::graphql::{GraphQLWorldActor, app_state, authenticated_user};
use crate::models::{World, WorldActor};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// The characters `viewer` holds in `world_id`: the claimed one first, then
/// the player characters they own, by name. Empty for a non-member.
pub async fn my_characters(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
) -> Result<Vec<WorldActor>, sqlx::Error> {
    if !viewer.is_admin
        && crate::world::twins::require_world_member(conn, viewer.user_id, world_id)
            .await
            .is_err()
    {
        return Ok(Vec::new());
    }

    let claimed: Option<WorldActor> = sqlx::query_as!(
        WorldActor,
        r#"SELECT a.id, a.world_id, a.scene_id, a.actor_type, a.game_system_id, a.label,
                  a.created_by, a.owned_by, a.is_public, a.is_npc, a.created_at, a.updated_at,
                  a.description, a.available_for_claim, a.is_unique, a.visible_to_players,
                  a.art_locked, a.origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actor_claims c
           JOIN world_actors a ON a.id = c.actor_id
           JOIN world_members m ON m.id = c.world_member_id
           WHERE m.world_id = $1 AND m.user_id = $2
           LIMIT 1"#,
        world_id,
        viewer.user_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    // Owned either way the app records it: made by the player (`owned_by`),
    // or granted Owner on the actor.
    let mut owned: Vec<WorldActor> = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors
           WHERE world_id = $1 AND is_npc = false
             AND (owned_by = $2 OR id IN (
                 SELECT actor_id FROM world_actor_permissions
                 WHERE user_id = $2 AND level = 'Owner'))"#,
        world_id,
        viewer.user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    owned.sort_by_key(|actor| actor.label.to_lowercase());

    let mut out = Vec::with_capacity(owned.len() + 1);
    if let Some(claimed) = claimed {
        owned.retain(|actor| actor.id != claimed.id);
        out.push(claimed);
    }
    out.extend(owned);
    Ok(out)
}

pub async fn my_characters_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<WorldActor>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let rows = my_characters(&mut conn, viewer, world_id)
        .await
        .map_err(|e| Error::new(format!("Failed to load characters: {e}")))?;
    drop(conn);
    // A moderation-disabled actor is out of every list, as everywhere.
    crate::moderation::filter_visible(state, "world_actor", rows, |a| a.id).await
}

/// The Game Master's recap for players. Saving an empty recap clears it.
pub async fn update_world_players_recap_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    recap: String,
) -> GraphQLResult<World> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the Game Master writes the players' recap"));
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let recap = (!recap.trim().is_empty()).then_some(recap);
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)?;
    let recap_updated_at = recap.as_ref().map(|_| Utc::now());
    sqlx::query_as!(
        World,
        "UPDATE worlds SET players_recap_updated_at = $1, players_recap = $2 WHERE id = $3
         RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                   updated_by, created_at, updated_at, session_notes,
                   allow_player_created_actors, genie_resource_carryover_enabled,
                   default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                   allow_player_actor_art, rolls_cleared_at, players_recap,
                   players_recap_updated_at, link_previews",
        recap_updated_at,
        recap,
        world_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to save the recap: {e}")))
}

#[derive(Default)]
pub struct WorldViewsQuery;

#[async_graphql::Object]
impl WorldViewsQuery {
    /// Spec 105 (FR-016): the characters the reader holds in this world, the
    /// claimed one first.
    async fn my_characters(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLWorldActor>> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        Ok(my_characters_impl(state, viewer, world_id)
            .await?
            .into_iter()
            .map(GraphQLWorldActor::from)
            .collect())
    }
}

#[derive(Default)]
pub struct WorldViewsMutation;

#[async_graphql::Object]
impl WorldViewsMutation {
    /// Spec 105 (FR-018): what the Game Master tells the players about last
    /// time. Every member reads it; an empty recap clears it.
    async fn update_world_players_recap(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        recap: String,
    ) -> GraphQLResult<GraphQLWorld> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let world =
            update_world_players_recap_impl(state, user.user_id, user.is_admin, world_id, recap)
                .await?;
        Ok(world.into())
    }
}

#[cfg(test)]
#[path = "world_views_tests.rs"]
mod tests;
