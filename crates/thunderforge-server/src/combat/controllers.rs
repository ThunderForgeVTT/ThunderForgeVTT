//! Who acts for a creature (spec 046 research R7).
//!
//! The codebase has four signals that could mean "this player's creature":
//! the token's owner, Owner permission on its actor, a claim, and the actor's
//! `owned_by`. Movement already answers the question that matters on a board —
//! who may move this token — with the first two, so the player who can move a
//! token is the player who takes its hits and swings its sword. One rule, used
//! by `moveOwnToken`, `makeAttack` and `resolveOffer`, rather than three
//! copies of it that could drift.
//!
//! A token no player controls is the Game Masters'. That is what makes an NPC
//! an NPC for auto-apply (research R15), and it is decided here, never from a
//! token's type: a goblin a Game Master handed to a player is that player's.

use uuid::Uuid;

use crate::graphql::types::ActorPermissionLevel;

/// The rows of a token this module reads.
#[derive(Clone, Copy, Debug)]
pub struct TokenControl {
    pub token_id: Uuid,
    pub world_id: Uuid,
    pub owner_user_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
}

fn is_owner_level(level: &str) -> bool {
    ActorPermissionLevel::from_db_str(level)
        .is_some_and(|level| level.rank() >= ActorPermissionLevel::Owner.rank())
}

/// Load what control is decided from. `None` when the token is not there.
pub async fn token_control_pg(
    conn: &mut sqlx::PgConnection,
    token_id: Uuid,
) -> Result<Option<TokenControl>, sqlx::Error> {
    sqlx::query_as!(
        TokenControl,
        "SELECT t.token_id, s.world_id, t.owner_user_id, t.actor_id
         FROM tokens t JOIN scenes s ON s.scene_id = t.scene_id
         WHERE t.token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await
}

async fn runs_the_world_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> bool {
    crate::auth::world_membership::actor_in_world_pg(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
}

async fn holds_owner_grant_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let level = sqlx::query_scalar!(
        "SELECT level FROM world_actor_permissions
         WHERE actor_id = $1 AND user_id = $2 LIMIT 1",
        actor_id,
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(level.as_deref().is_some_and(is_owner_level))
}

/// The rule `moveOwnToken` has always applied: the token's owner, or Owner on
/// its actor — which a Game Master of the actor's world holds implicitly
/// (spec 010), exactly as `effective_actor_permission` resolves it.
///
/// A Game Master is *not* granted an actorless token they do not own here;
/// they move those with `updateToken`. [`may_act_for_pg`] is the rule for
/// everything a Game Master may do for any creature.
pub async fn may_move_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    token: &TokenControl,
) -> Result<bool, sqlx::Error> {
    if token.owner_user_id == Some(user_id) {
        return Ok(true);
    }
    let Some(actor_id) = token.actor_id else {
        return Ok(false);
    };
    let Some(actor_world) = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    if runs_the_world_pg(conn, user_id, is_admin, actor_world).await {
        return Ok(true);
    }
    holds_owner_grant_pg(conn, user_id, actor_id).await
}

/// Whether `user_id` may act for the creature: a controller of it (C2), or a
/// Game Master of its world, who may act for anything (FR-009, FR-061).
pub async fn may_act_for_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    token: &TokenControl,
) -> Result<bool, sqlx::Error> {
    if runs_the_world_pg(conn, user_id, is_admin, token.world_id).await {
        return Ok(true);
    }
    may_move_pg(conn, user_id, is_admin, token).await
}

/// The players who control a token: its owner and every explicit Owner on its
/// actor, less anyone who runs the world.
///
/// Empty means the Game Masters run it. That is the whole of "an NPC the Game
/// Master runs" for auto-apply (R15): not the token's type, not `is_npc`.
pub async fn player_controllers_pg(
    conn: &mut sqlx::PgConnection,
    token: &TokenControl,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut users: Vec<Uuid> = token.owner_user_id.into_iter().collect();
    if let Some(actor_id) = token.actor_id {
        let granted = sqlx::query!(
            "SELECT user_id, level FROM world_actor_permissions WHERE actor_id = $1",
            actor_id
        )
        .fetch_all(&mut *conn)
        .await?;
        users.extend(
            granted
                .into_iter()
                .filter(|row| is_owner_level(&row.level))
                .map(|row| row.user_id),
        );
    }
    users.sort();
    users.dedup();
    let mut players = Vec::with_capacity(users.len());
    for user in users {
        if !runs_the_world_pg(conn, user, false, token.world_id).await {
            players.push(user);
        }
    }
    Ok(players)
}

/// The tokens in a scene `user_id` controls as a player: the eyes a viewer sees
/// an attack through (contract §3). A Game Master's own tokens count as theirs
/// only by ownership or grant — a Game Master is never redacted anyway.
pub async fn controlled_tokens_in_scene_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    scene_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let granted_actors: Vec<Uuid> = sqlx::query!(
        "SELECT actor_id, level FROM world_actor_permissions WHERE user_id = $1",
        user_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter(|row| is_owner_level(&row.level))
    .map(|row| row.actor_id)
    .collect();
    sqlx::query_scalar!(
        "SELECT token_id FROM tokens
         WHERE scene_id = $1 AND (owner_user_id = $2 OR actor_id = ANY($3))",
        scene_id,
        user_id,
        &granted_actors,
    )
    .fetch_all(&mut *conn)
    .await
}

#[cfg(test)]
#[path = "controllers_tests.rs"]
mod tests;
