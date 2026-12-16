//! A token is its actor, or a copy of it (spec 046 FR-015–FR-017, ADR-102).
//!
//! Three things live here:
//!
//! - **Placement defaults** ([`placement_for`]), which `createToken` asks
//!   before it inserts: a character's token is linked, a unique NPC's token is
//!   linked, any other NPC's token is an unlinked copy seeded from the NPC's
//!   data at that moment, and a token with no actor is a marker.
//! - **`setTokenLink`**: a Game Master changes a placed token. Linking a copy
//!   discards its own record, and is not a merge (spec edge case "relinking a
//!   copy"); unlinking a linked token seeds a record from the actor.
//! - **`setActorUnique`**: a Game Master marks an NPC as a named individual
//!   ("Boblin the goblin"), whose tokens are then placed linked.
//!
//! The resolvers themselves sit on `TokenMutation` (`mutations_tokens.rs`)
//! beside the token's other Game Master writes; this module is what they do.
//!
//! Neither mutation touches tokens already placed beyond the one named:
//! marking an NPC unique changes where its *next* token starts, never what the
//! goblins already on the board are.

use async_graphql::{Error, Result as GraphQLResult};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use thunderforge_canvas_core::token_kind::TokenKind;

use crate::graphql::types_scene::{GraphQLToken, GraphQLWorldActor};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_ACTOR_SHEET_CHANGED, EVENT_CODE_TOKEN_CHANGED, record_world_event_pg,
};

/// What placement needs to know about the actor a token is placed for.
#[derive(Clone, Debug)]
pub(crate) struct PlacementActor {
    pub world_id: Uuid,
    pub actor_type: String,
    pub is_npc: bool,
    pub is_unique: bool,
}

/// How a new token starts.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placement {
    pub linked: bool,
    /// Whether the token needs its actor's data copied onto it.
    pub seeds_from_actor: bool,
}

/// Whether a token placed for this actor is linked, when nobody said.
///
/// `is_npc` decides NPC-ness rather than `actor_type`: the two disagree on
/// real rows (characters flagged NPC and the reverse), and `is_npc` is what the
/// staging roster, token status and bringing the party already read.
pub(crate) fn default_linked(actor: Option<&PlacementActor>) -> bool {
    match actor {
        None => false,
        Some(actor) => !actor.is_npc || actor.is_unique,
    }
}

/// The placement for an actor and an optional explicit choice.
///
/// A choice of "linked" for a token with no actor is refused: there is
/// nothing for it to be.
pub(crate) fn placement_for(
    actor: Option<&PlacementActor>,
    requested: Option<bool>,
) -> Result<Placement, String> {
    let linked = requested.unwrap_or_else(|| default_linked(actor));
    if linked && actor.is_none() {
        return Err("A token with no actor cannot be linked".to_string());
    }
    Ok(Placement {
        linked,
        seeds_from_actor: !linked && actor.is_some(),
    })
}

/// The kind of token an actor's token is, when the caller names none.
///
/// Fixes NPC tokens being written as `character` (research R4): the kind
/// used to be the column default whatever was placed.
pub(crate) fn token_kind_for_actor(actor: &PlacementActor) -> TokenKind {
    match actor.actor_type.as_str() {
        "vehicle" => TokenKind::Vehicle,
        "hazard" | "prop" | "light_source" => TokenKind::Object,
        _ if actor.is_npc => TokenKind::Npc,
        _ => TokenKind::Character,
    }
}

/// Load the facts placement needs, or `None` when the actor does not exist.
pub(crate) async fn load_placement_actor(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> Result<Option<PlacementActor>, sqlx::Error> {
    sqlx::query_as!(
        PlacementActor,
        "SELECT world_id, actor_type, is_npc, is_unique FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// An actor's `resource_data` as it stands, which is what a copy starts from.
///
/// `None` when the actor has no system data: the copy is then a marker until
/// it is relinked or given data.
pub(crate) async fn actor_resource_data(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT resource_data FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// Change whether a token is its actor. Game Master only.
pub async fn set_token_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    token_id: Uuid,
    linked: bool,
) -> GraphQLResult<GraphQLToken> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let mut tx = conn
        .begin()
        .await
        .map_err(|e| Error::new(format!("Failed to load token: {e}")))?;
    // Locked: a hit landing on this token while it is relinked waits,
    // and then writes to whichever record the token has by then.
    let row = sqlx::query!(
        "SELECT scene_id, actor_id, linked FROM tokens WHERE token_id = $1 LIMIT 1 FOR UPDATE",
        token_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| Error::new(format!("Failed to load token: {e}")))?
    .ok_or_else(|| Error::new("Token not found"))?;
    let (scene_id, actor_id, was_linked) = (row.scene_id, row.actor_id, row.linked);
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| Error::new(format!("Failed to load scene: {e}")))?;

    if !crate::world::twins::is_dm_of_scene(&mut tx, user_id, is_admin, scene_id)
        .await
        .map_err(|e| Error::new(format!("Failed to check authority: {e}")))?
    {
        return Err(Error::new(
            "Only the Game Master may change whether a token is linked",
        ));
    }
    refuse_if_paused_pg(&mut tx, world_id).await?;

    // Asking for what the token already is changes nothing. Above all,
    // "unlink" on a copy must not re-seed it from its actor and quietly
    // heal a goblin somebody has just hit.
    let token = if was_linked == linked {
        sqlx::query_as!(
            crate::models::Token,
            "SELECT token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                    updated_at, owner_user_id, is_primary, photo_url, token_type,
                    name_visible_to_players, linked, system_data, level_id FROM tokens WHERE token_id = $1 LIMIT 1",
            token_id
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| Error::new(format!("Failed to load token: {e}")))?
    } else {
        let system_data = match (linked, actor_id) {
            (true, None) => return Err(Error::new("A token with no actor cannot be linked")),
            // Linking discards the copy's own record; the actor's is the
            // one that counts from now on.
            (true, Some(_)) => None,
            // Unlinking starts the copy from the actor as it stands.
            (false, Some(actor_id)) => actor_resource_data(&mut tx, actor_id)
                .await
                .map_err(|e| Error::new(format!("Failed to read the actor: {e}")))?,
            // A linked token with no actor (its actor was deleted) has
            // nothing to copy: it becomes a marker.
            (false, None) => None,
        };

        let now = chrono::Utc::now().naive_utc();
        let token = sqlx::query_as!(
            crate::models::Token,
            "UPDATE tokens SET linked = $2, system_data = $3, updated_at = $4
             WHERE token_id = $1 RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                    updated_at, owner_user_id, is_primary, photo_url, token_type,
                    name_visible_to_players, linked, system_data, level_id",
            token_id,
            linked,
            system_data,
            now,
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| Error::new(format!("Failed to change the token: {e}")))?;

        crate::scene_fingerprint::refresh_scene_fingerprint_pg(&mut tx, scene_id, user_id).await;
        // 14: the token changed, and every client re-reads its bars on it.
        let _ = record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_TOKEN_CHANGED,
            Some(serde_json::json!({
                "action": "updated",
                "token_id": token_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
        token
    };
    tx.commit().await?;
    drop(conn);

    crate::graphql::token_art::token_with_art(state, token, user_id, is_admin).await
}

/// Mark an NPC as a named individual, or not. Game Master only.
pub async fn set_actor_unique_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    unique: bool,
) -> GraphQLResult<GraphQLWorldActor> {
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?
    .ok_or_else(|| Error::new("Actor not found"))?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the Game Master may mark a creature unique",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let actor = sqlx::query_as!(
        crate::models::WorldActor,
        r#"UPDATE world_actors SET is_unique = $2, updated_at = $3 WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: crate::compendium::origin::ContentOrigin""#,
        actor_id,
        unique,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to change the actor: {e}")))?;
    // 26: the actor's sheet moved. Its NPC editor re-reads on it.
    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "is_unique",
        })),
        user_id,
    )
    .await;

    Ok(actor.into())
}

#[cfg(test)]
#[path = "mutations_token_links_tests.rs"]
mod tests;
