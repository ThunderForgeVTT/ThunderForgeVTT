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
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::{Viewer, viewer_for};
use crate::auth::world_membership::{is_dm_of_world, require_world_member};
use crate::graphql::types::GraphQLWorld;
use crate::graphql::{GraphQLWorldActor, app_state, authenticated_user};
use crate::models::{World, WorldActor};
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{
    world_actor_claims, world_actor_permissions, world_actors, world_members, worlds,
};
use crate::state::AppState;

/// The characters `viewer` holds in `world_id`: the claimed one first, then
/// the player characters they own, by name. Empty for a non-member.
pub fn my_characters_sync(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
) -> QueryResult<Vec<WorldActor>> {
    if !viewer.is_admin && require_world_member(conn, viewer.user_id, world_id).is_err() {
        return Ok(Vec::new());
    }

    let claimed: Option<WorldActor> = world_actor_claims::table
        .inner_join(world_actors::table)
        .inner_join(world_members::table)
        .filter(world_members::world_id.eq(world_id))
        .filter(world_members::user_id.eq(viewer.user_id))
        .select(WorldActor::as_select())
        .first(conn)
        .optional()?;

    // Owned either way the app records it: made by the player (`owned_by`),
    // or granted Owner on the actor.
    let granted = world_actor_permissions::table
        .filter(world_actor_permissions::user_id.eq(viewer.user_id))
        .filter(world_actor_permissions::level.eq("Owner"))
        .select(world_actor_permissions::actor_id);
    let mut owned: Vec<WorldActor> = world_actors::table
        .filter(world_actors::world_id.eq(world_id))
        .filter(world_actors::is_npc.eq(false))
        .filter(
            world_actors::owned_by
                .eq(viewer.user_id)
                .or(world_actors::id.eq_any(granted)),
        )
        .select(WorldActor::as_select())
        .load(conn)?;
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
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let rows = tokio::task::spawn_blocking(move || my_characters_sync(&mut conn, viewer, world_id))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|e| Error::new(format!("Failed to load characters: {e}")))?;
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
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let recap = (!recap.trim().is_empty()).then_some(recap);
    tokio::task::spawn_blocking(move || -> GraphQLResult<World> {
        refuse_if_paused(&mut conn, world_id).map_err(Error::from)?;
        diesel::update(worlds::table.find(world_id))
            .set((
                worlds::players_recap_updated_at.eq(recap.as_ref().map(|_| Utc::now())),
                worlds::players_recap.eq(recap),
            ))
            .returning(World::as_returning())
            .get_result::<World>(&mut conn)
            .map_err(|e| Error::new(format!("Failed to save the recap: {e}")))
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
