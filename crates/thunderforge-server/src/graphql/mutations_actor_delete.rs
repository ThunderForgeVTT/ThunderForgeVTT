//! Spec 118 US6 (FR-070 to FR-071): deleting an actor.
//!
//! A Game Master deletes an actor of their world; nobody else does. An
//! assistant connected as a Game Master may delete one under
//! `content:delete`, but only an actor no player claims or holds (an Editor
//! or Owner grant); a player's assistant, or one connected as a character,
//! never. The actor's tokens go with it and are announced as `deleteToken`
//! announces them; its import records and everything else keyed on it go by
//! the foreign keys. The sheet versions stay on the player's account (spec
//! 048 FR-030b).

use async_graphql::{Context, Error, ErrorExtensions as _, Object, Result as GraphQLResult};
use uuid::Uuid;

use crate::graphql::helpers::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::scene_fingerprint::refresh_scene_fingerprint_pg;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_ACTOR_ACCESS_CHANGED, EVENT_CODE_TOKEN_CHANGED, record_world_event_pg,
};

fn refusal(code: &'static str, message: &str) -> Error {
    Error::new(message).extend_with(move |_, ext| ext.set("code", code))
}

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to delete the character")
}

/// The testable core. `by_assistant` is whether an assistant asked.
pub async fn delete_actor_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    by_assistant: bool,
    actor_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let Some(world_id) =
        sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db)?
    else {
        return Err(refusal("NOT_FOUND", "No such character."));
    };
    drop(conn);
    // `is_dm_of_world` also answers "no" to an assistant connected as a
    // character (spec 107 R6).
    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(refusal(
            "FORBIDDEN",
            "Only the world's Game Master may delete a character.",
        ));
    }

    let mut tx = state.pg.begin().await.map_err(db)?;
    refuse_if_paused_pg(&mut tx, world_id).await?;
    if by_assistant {
        let taken = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_actor_claims WHERE actor_id = $1)
                   OR EXISTS (SELECT 1 FROM world_actor_permissions
                              WHERE actor_id = $1 AND level IN ('Editor', 'Owner'))
                   AS "taken!""#,
            actor_id
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
        if taken {
            return Err(refusal(
                "HELD",
                "A player holds or has claimed this character: an assistant may not delete it.",
            ));
        }
    }

    let tokens = sqlx::query!(
        "DELETE FROM tokens WHERE actor_id = $1 RETURNING token_id, scene_id",
        actor_id
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let gone = sqlx::query!("DELETE FROM world_actors WHERE id = $1", actor_id)
        .execute(&mut *tx)
        .await
        .map_err(db)?
        .rows_affected();
    tx.commit().await.map_err(db)?;
    if gone == 0 {
        return Ok(false);
    }

    // Announced after the commit, best-effort like every announcement.
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let mut scenes: Vec<Uuid> = Vec::new();
    for token in &tokens {
        let _ = record_world_event_pg(
            &mut conn,
            world_id,
            EVENT_CODE_TOKEN_CHANGED,
            Some(serde_json::json!({
                "action": "deleted",
                "token_id": token.token_id,
                "scene_id": token.scene_id,
            })),
            user_id,
        )
        .await;
        if !scenes.contains(&token.scene_id) {
            scenes.push(token.scene_id);
        }
    }
    for scene_id in scenes {
        refresh_scene_fingerprint_pg(&mut conn, scene_id, user_id).await;
    }
    let _ = record_world_event_pg(
        &mut conn,
        world_id,
        EVENT_CODE_ACTOR_ACCESS_CHANGED,
        Some(serde_json::json!({ "action": "deleted", "actorId": actor_id })),
        user_id,
    )
    .await;
    Ok(true)
}

#[derive(Default)]
pub struct ActorDeleteMutation;

#[Object]
impl ActorDeleteMutation {
    /// Delete a character and its tokens: the world's Game Master only. An
    /// assistant may delete only a character no player holds or claims.
    #[graphql(directive = mcp::apply("content:delete".to_owned(), None))]
    async fn delete_actor(&self, ctx: &Context<'_>, actor_id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let by_assistant = ctx.data_opt::<crate::mcp::grant::McpCall>().is_some();
        delete_actor_impl(state, user.user_id, user.is_admin, by_assistant, actor_id).await
    }
}

#[cfg(test)]
#[path = "mutations_actor_delete_tests.rs"]
mod tests;
