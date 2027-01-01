//! Spec 132: turning a player character into an NPC and back (ADR-132).
//!
//! The kind of an actor decides who sees it and whether a player may take
//! it, so changing it is one locked step. The actor's row is locked first,
//! as every writer of a claim does, so a claim and a conversion of the same
//! actor happen one after the other and never past each other.
//!
//! Everything else about the actor stays: sheet, inventory, abilities,
//! images, links, tokens and permissions given by hand.

use async_graphql::{Context, Error, Result as GraphQLResult};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::auth::npc_visibility::require_actor_visible;
use crate::auth::viewer::Viewer;
use crate::auth::world_membership::is_dm_of_world;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::{GraphQLWorldActor, app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::WorldActor;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

pub(super) const ONLY_THE_GAME_MASTER: &str =
    "Only the Game Master can turn a character into an NPC or back";
const STILL_PLAYED: &str =
    "This character belongs to a player. Free it from its player first, then turn it into an NPC.";
const NOT_A_PERSON: &str = "Only characters and NPCs can be converted";

/// One actor, its row locked until the transaction ends.
pub(super) async fn lock_actor(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> GraphQLResult<WorldActor> {
    sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: ContentOrigin"
           FROM world_actors WHERE id = $1 FOR UPDATE"#,
        actor_id
    )
    .fetch_optional(conn)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?
    .ok_or_else(|| Error::new("Actor not found"))
}

/// Changes the kind of an actor whose row the caller has locked. The caller
/// has checked that whoever asks runs the world.
///
/// An NPC starts hidden and is not offered. A player character is offered
/// right away, unless a player already holds it.
pub(super) async fn convert_locked(
    conn: &mut PgConnection,
    actor: WorldActor,
    is_npc: bool,
) -> GraphQLResult<WorldActor> {
    if !matches!(actor.actor_type.as_str(), "character" | "npc") {
        return Err(Error::new(NOT_A_PERSON));
    }
    if actor.is_npc == is_npc {
        return Ok(actor);
    }
    let held = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM world_actor_claims WHERE actor_id = $1) AS "held!""#,
        actor.id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?;
    if is_npc && held {
        return Err(Error::new(STILL_PLAYED));
    }
    sqlx::query_as!(
        WorldActor,
        r#"UPDATE world_actors
           SET is_npc = $2, actor_type = $3, visible_to_players = $4,
               available_for_claim = $5, updated_at = $6
           WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        actor.id,
        is_npc,
        if is_npc { "npc" } else { "character" },
        !is_npc && actor.visible_to_players,
        !is_npc && !held,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(conn)
    .await
    .map_err(|_| Error::new("Failed to convert the actor"))
}

/// Tells every seat that an actor changed kind: its sheet, what its tokens
/// are called, and who may take it. Ids only. Call it after the commit.
pub(super) async fn announce_converted(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
    user_id: Uuid,
) {
    let _ = crate::world_events::record_world_event_pg(
        conn,
        world_id,
        crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "is_npc",
        })),
        user_id,
    )
    .await;
    super::mutations_actors::announce_names_changed(conn, world_id, actor_id, user_id).await;
    crate::world_events::announce_actor_access_changed_pg(conn, world_id, actor_id, user_id).await;
}

/// Testable core of `ActorConversionMutation::convert_actor`.
pub async fn convert_actor_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    is_npc: bool,
) -> GraphQLResult<WorldActor> {
    // First, so somebody who may not know a hidden NPC exists is told what
    // they would be told of one that doesn't.
    require_actor_visible(state, Viewer::caller(user_id, is_admin), actor_id).await?;
    let world_id = sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
        .fetch_optional(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to load actor"))?
        .ok_or_else(|| Error::new("Actor not found"))?;
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(ONLY_THE_GAME_MASTER));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let failed = |_: sqlx::Error| Error::new("Failed to convert the actor");
    let mut tx = conn.begin().await.map_err(failed)?;
    let before = lock_actor(&mut tx, actor_id).await?;
    refuse_if_paused_pg(&mut tx, world_id).await?;
    let was_npc = before.is_npc;
    let actor = convert_locked(&mut tx, before, is_npc).await?;
    tx.commit().await.map_err(failed)?;

    if was_npc != actor.is_npc {
        announce_converted(&mut conn, world_id, actor_id, user_id).await;
    }
    Ok(actor)
}

#[derive(Default)]
pub struct ActorConversionMutation;

#[async_graphql::Object]
impl ActorConversionMutation {
    /// Turn an unassigned player character into an NPC, or an NPC into a
    /// player character. Game Master only. The new NPC is hidden from
    /// players; the new character can be picked by them right away. A
    /// character a player holds has to be freed first.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn convert_actor(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        is_npc: bool,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        convert_actor_impl(state, user.user_id, user.is_admin, actor_id, is_npc)
            .await
            .map(GraphQLWorldActor::from)
    }
}

#[cfg(test)]
#[path = "mutations_actor_conversion_tests.rs"]
mod tests;
