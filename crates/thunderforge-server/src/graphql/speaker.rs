//! Spec 103: a chat line or a roll said as a token.
//!
//! One rule for both (research R4): the world's Game Master may speak as any
//! token of the world, a player only as a token they may move
//! (`controllers::may_move`). Anything else is refused, not downgraded, as a
//! player asking for `gmOnly` is. A token that is not there is refused the
//! same way, so the answer never tells a player which ids exist.
//!
//! The stored label is the token's real name. A player reads it only where
//! they may read that token's name on the board (R5), else "Someone".

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use diesel::PgConnection;
use diesel::prelude::*;
use std::collections::HashSet;
use uuid::Uuid;

use crate::auth::npc_visibility::{readable_token_names_sync, token_name_readable_sync};
use crate::auth::world_membership::actor_in_world;
use crate::combat::attack::token_label;
use crate::combat::controllers::{TokenControl, may_move};
use crate::schema::{scenes, tokens};

pub const REFUSED: &str = "You can't speak as that token";

/// What a player reads for a token whose name they may not read.
pub const SOMEONE: &str = "Someone";

fn refused() -> Error {
    Error::new(REFUSED).extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

fn db(e: diesel::result::Error) -> Error {
    Error::new(format!("Failed to load the speaker: {e}"))
}

/// The token `user_id` speaks as, and its name now, or FORBIDDEN.
///
/// The token must stand in `world_id`, and on `scene_id` when one is given.
pub fn resolve_speaker(
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Option<Uuid>,
    user_id: Uuid,
    is_admin: bool,
    token_id: Uuid,
) -> GraphQLResult<(Uuid, String)> {
    let Some((token_scene, token_world, owner_user_id, actor_id)) = tokens::table
        .inner_join(scenes::table.on(scenes::scene_id.eq(tokens::scene_id)))
        .filter(tokens::token_id.eq(token_id))
        .select((
            tokens::scene_id,
            scenes::world_id,
            tokens::owner_user_id,
            tokens::actor_id,
        ))
        .first::<(Uuid, Uuid, Option<Uuid>, Option<Uuid>)>(conn)
        .optional()
        .map_err(db)?
    else {
        return Err(refused());
    };
    if token_world != world_id || scene_id.is_some_and(|scene| scene != token_scene) {
        return Err(refused());
    }
    let control = TokenControl {
        token_id,
        world_id,
        owner_user_id,
        actor_id,
    };
    let allowed = actor_in_world(conn, user_id, is_admin, world_id).runs_the_world()
        || may_move(conn, user_id, is_admin, &control).map_err(db)?;
    if !allowed {
        return Err(refused());
    }
    Ok((token_id, token_label(conn, token_id).map_err(db)?))
}

/// The label `stored` as this viewer reads it, given the speaker tokens whose
/// names players may read. A token since deleted reads as "Someone".
pub fn speaker_label(
    is_gm: bool,
    readable: &HashSet<Uuid>,
    token_id: Option<Uuid>,
    stored: Option<String>,
) -> Option<String> {
    let stored = stored?;
    if is_gm || token_id.is_some_and(|id| readable.contains(&id)) {
        Some(stored)
    } else {
        Some(SOMEONE.to_string())
    }
}

/// Of these speaker tokens, the ones whose names players may read: one query
/// for a whole page of lines. Empty for a Game Master, who reads them all.
pub fn readable_speakers(
    conn: &mut PgConnection,
    is_gm: bool,
    token_ids: impl IntoIterator<Item = Option<Uuid>>,
) -> QueryResult<HashSet<Uuid>> {
    if is_gm {
        return Ok(HashSet::new());
    }
    let ids: Vec<Uuid> = token_ids.into_iter().flatten().collect();
    readable_token_names_sync(conn, &ids)
}

/// [`speaker_label`] for one line.
pub fn speaker_label_for(
    conn: &mut PgConnection,
    is_gm: bool,
    token_id: Option<Uuid>,
    stored: Option<String>,
) -> QueryResult<Option<String>> {
    let readable = match token_id {
        Some(id) if !is_gm && stored.is_some() && token_name_readable_sync(conn, id)? => {
            HashSet::from([id])
        }
        _ => HashSet::new(),
    };
    Ok(speaker_label(is_gm, &readable, token_id, stored))
}

// ---------------------------------------------------------------------------
// Spec 109: the same rules through sqlx. The Diesel versions above stay for
// `speaker_tests.rs` and for `RollContext::offer`'s Diesel original, which
// `graphql::mutations_reroll` still calls (Phase 5 removes them).
// ---------------------------------------------------------------------------

fn db_pg(e: sqlx::Error) -> Error {
    Error::new(format!("Failed to load the speaker: {e}"))
}

/// [`resolve_speaker`] through sqlx.
pub async fn resolve_speaker_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    scene_id: Option<Uuid>,
    user_id: Uuid,
    is_admin: bool,
    token_id: Uuid,
) -> GraphQLResult<(Uuid, String)> {
    let Some(row) = sqlx::query!(
        "SELECT t.scene_id, s.world_id, t.owner_user_id, t.actor_id
         FROM tokens t JOIN scenes s ON s.scene_id = t.scene_id
         WHERE t.token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_pg)?
    else {
        return Err(refused());
    };
    if row.world_id != world_id || scene_id.is_some_and(|scene| scene != row.scene_id) {
        return Err(refused());
    }
    let control = TokenControl {
        token_id,
        world_id,
        owner_user_id: row.owner_user_id,
        actor_id: row.actor_id,
    };
    let allowed = crate::world::twins::actor_in_world(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
        || crate::world::twins::may_move(conn, user_id, is_admin, &control)
            .await
            .map_err(db_pg)?;
    if !allowed {
        return Err(refused());
    }
    Ok((
        token_id,
        token_label_pg(conn, token_id).await.map_err(db_pg)?,
    ))
}

/// [`readable_speakers`] through sqlx.
pub async fn readable_speakers_pg(
    conn: &mut sqlx::PgConnection,
    is_gm: bool,
    token_ids: impl IntoIterator<Item = Option<Uuid>>,
) -> Result<HashSet<Uuid>, sqlx::Error> {
    if is_gm {
        return Ok(HashSet::new());
    }
    let ids: Vec<Uuid> = token_ids.into_iter().flatten().collect();
    readable_token_names_pg(conn, &ids).await
}

/// Twin of `auth::npc_visibility::readable_token_names_sync` (Area A): of
/// `token_ids`, the ones whose names players may read, in one query.
async fn readable_token_names_pg(
    conn: &mut sqlx::PgConnection,
    token_ids: &[Uuid],
) -> Result<HashSet<Uuid>, sqlx::Error> {
    use crate::auth::npc_visibility::{SeenActor, player_may_read_token_name};

    if token_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = sqlx::query!(
        r#"SELECT t.token_id AS "token_id!", t.name_visible_to_players AS "name_visible_to_players!",
                  a.is_npc AS "is_npc?", a.visible_to_players AS "visible_to_players?"
           FROM tokens t LEFT JOIN world_actors a ON a.id = t.actor_id
           WHERE t.token_id = ANY($1)"#,
        token_ids
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let actor = match (row.is_npc, row.visible_to_players) {
                (Some(is_npc), Some(visible_to_players)) => Some(SeenActor {
                    is_npc,
                    visible_to_players,
                }),
                _ => None,
            };
            player_may_read_token_name(row.name_visible_to_players, actor)
        })
        .map(|row| row.token_id)
        .collect())
}

/// Twin of `combat::attack::token_label` (Area D): the name a token is shown
/// by — its own written label, else its actor's, else "Unnamed creature".
async fn token_label_pg(
    conn: &mut sqlx::PgConnection,
    token_id: Uuid,
) -> Result<String, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT metadata, actor_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_one(&mut *conn)
    .await?;
    if let Some(label) = crate::graphql::types_scene::written_label(row.metadata.as_ref()) {
        return Ok(label);
    }
    let actor_label = match row.actor_id {
        Some(actor_id) => {
            sqlx::query_scalar!(
                "SELECT label FROM world_actors WHERE id = $1 LIMIT 1",
                actor_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        None => None,
    };
    Ok(actor_label
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| "Unnamed creature".to_string()))
}

#[cfg(test)]
#[path = "speaker_tests.rs"]
mod tests;
