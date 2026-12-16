//! Who may see an NPC (owner decision 2026-09-15).
//!
//! # The rule, stated once
//!
//! - A **player character** is seen by every member of its world, as before.
//! - An **NPC** is seen by everyone in its world when its Game Master has made
//!   it `visible_to_players`, and it is hidden until they do.
//! - A hidden NPC is still seen by whoever **runs the world** (Owner, GM, or a
//!   site admin), and by a player who **holds** it: an explicit Editor or
//!   Owner grant on it, a claim on it, a token of it they own, or the actor's
//!   `owned_by`. A Game Master who hands a goblin to a player has made it that
//!   player's creature (spec 046 research R7), and a player who cannot read
//!   the sheet of the creature they control cannot play it.
//!
//! Hidden answers exactly like missing: a by-id read of a hidden NPC says
//! "Actor not found", so probing ids tells a player nothing about which ones
//! exist.
//!
//! # Why this is not a permission level
//!
//! For the reason `permissioned_entities` gives at length: the ladder's floor,
//! `Viewer`, is also its default, so it cannot express "hidden". Visibility is
//! a separate axis, as `world_abilities.gm_only` is for abilities.
//!
//! # And its tokens' names (owner decision 2026-09-15)
//!
//! One switch, not two. A player may read a token's name when the token's own
//! `name_visible_to_players` says so **and** the creature it stands for is one
//! the player may see — so hiding an NPC hides its tokens' names too, on the
//! board and in the combat tracker, without a Game Master having to hide each
//! token separately. [`player_may_read_token_name`] states that rule once and
//! every serving path asks it.
//!
//! **Precedence:** the actor wins. A Game Master who has named a particular
//! token of a hidden NPC still shows nothing to players until they show the
//! NPC: the token's switch is kept, waiting, and takes effect the moment the
//! creature is revealed. The other way round — a token's name leaking the
//! creature a player is not supposed to know exists — is the leak this
//! decision closes, so the token's switch cannot override the actor's.
//!
//! The board sends every token, and a token carries its `actor_id`; the
//! world-event nudge for a sheet change carries the actor's id too. Neither
//! carries the name.

use crate::auth::viewer::Viewer;
use std::collections::HashSet;

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use diesel::prelude::*;
use uuid::Uuid;

use crate::graphql::types::ActorPermissionLevel;
use crate::models::WorldActor;
use crate::schema::{
    tokens, world_actor_claims, world_actor_permissions, world_actors, world_members,
};
use crate::state::AppState;

/// What the rule needs to know about an actor.
#[derive(Clone, Copy, Debug)]
pub struct Visibility {
    pub id: Uuid,
    pub is_npc: bool,
    pub visible_to_players: bool,
    pub owned_by: Uuid,
}

impl From<&WorldActor> for Visibility {
    fn from(actor: &WorldActor) -> Self {
        Visibility {
            id: actor.id,
            is_npc: actor.is_npc,
            visible_to_players: actor.visible_to_players,
            owned_by: actor.owned_by,
        }
    }
}

impl Visibility {
    /// Seen by every member of the world, whoever they are.
    pub fn seen_by_everyone(&self) -> bool {
        !self.is_npc || self.visible_to_players
    }
}

fn runs_the_world(conn: &mut PgConnection, viewer: Viewer, world_id: Uuid) -> bool {
    viewer.runs_world(conn, world_id)
}

fn holding_levels() -> Vec<&'static str> {
    [ActorPermissionLevel::Editor, ActorPermissionLevel::Owner]
        .into_iter()
        .map(ActorPermissionLevel::as_db_str)
        .collect()
}

/// Every actor in `world_id` that `user_id` holds by a grant, a claim or a
/// token, whatever the actor is. Three indexed reads, not one per actor.
pub(crate) fn held_in_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> QueryResult<HashSet<Uuid>> {
    let in_world = world_actors::table
        .filter(world_actors::world_id.eq(world_id))
        .select(world_actors::id);

    let mut held: HashSet<Uuid> = world_actor_permissions::table
        .filter(world_actor_permissions::user_id.eq(user_id))
        .filter(world_actor_permissions::level.eq_any(holding_levels()))
        .filter(world_actor_permissions::actor_id.eq_any(in_world))
        .select(world_actor_permissions::actor_id)
        .load::<Uuid>(conn)?
        .into_iter()
        .collect();

    held.extend(
        world_actor_claims::table
            .inner_join(world_members::table)
            .filter(world_members::user_id.eq(user_id))
            .filter(world_members::world_id.eq(world_id))
            .select(world_actor_claims::actor_id)
            .load::<Uuid>(conn)?,
    );

    held.extend(
        tokens::table
            .filter(tokens::owner_user_id.eq(user_id))
            .filter(tokens::actor_id.eq_any(in_world.nullable()))
            .select(tokens::actor_id.assume_not_null())
            .load::<Uuid>(conn)?,
    );

    Ok(held)
}

/// Whether `user_id` holds this one actor.
fn holds(conn: &mut PgConnection, user_id: Uuid, actor_id: Uuid) -> QueryResult<bool> {
    let granted = diesel::select(diesel::dsl::exists(
        world_actor_permissions::table
            .filter(world_actor_permissions::actor_id.eq(actor_id))
            .filter(world_actor_permissions::user_id.eq(user_id))
            .filter(world_actor_permissions::level.eq_any(holding_levels())),
    ))
    .get_result::<bool>(conn)?;
    if granted {
        return Ok(true);
    }
    let claimed = diesel::select(diesel::dsl::exists(
        world_actor_claims::table
            .inner_join(world_members::table)
            .filter(world_actor_claims::actor_id.eq(actor_id))
            .filter(world_members::user_id.eq(user_id)),
    ))
    .get_result::<bool>(conn)?;
    if claimed {
        return Ok(true);
    }
    diesel::select(diesel::dsl::exists(
        tokens::table
            .filter(tokens::actor_id.eq(actor_id))
            .filter(tokens::owner_user_id.eq(user_id)),
    ))
    .get_result::<bool>(conn)
}

/// The actors of one world a caller may see, from a list already loaded.
///
/// Every actor in `rows` must belong to `world_id`: the caller has already
/// scoped its query to that world, which is what makes one role lookup and
/// one set of holdings answer for all of them.
pub fn retain_visible_sync<T>(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    rows: Vec<T>,
    visibility: impl Fn(&T) -> Visibility,
) -> QueryResult<Vec<T>> {
    if rows.iter().all(|row| visibility(row).seen_by_everyone())
        || runs_the_world(conn, viewer, world_id)
    {
        return Ok(rows);
    }
    let user_id = viewer.user_id;
    let held = match viewer.as_character {
        Some(character) => HashSet::from([character]),
        None => held_in_world(conn, user_id, world_id)?,
    };
    // Spec 105 (US4): what the Game Master has shown the party, or a
    // character this caller holds.
    let shown = crate::auth::reveals::revealed_in_world(
        conn,
        world_id,
        crate::auth::reveals::RevealTarget::Actor,
        &held,
    )?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let v = visibility(row);
            v.seen_by_everyone()
                || (v.owned_by == user_id && viewer.as_character.is_none())
                || held.contains(&v.id)
                || shown.contains(&v.id)
        })
        .collect())
}

/// [`retain_visible_sync`] for a list of world actors, off the async runtime.
pub async fn retain_visible_actors(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    rows: Vec<WorldActor>,
) -> GraphQLResult<Vec<WorldActor>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    retain_visible_sync_pg(&mut conn, viewer, world_id, rows, |actor| {
        Visibility::from(actor)
    })
    .await
    .map_err(|_| Error::new("Failed to load world actors"))
}

/// Whether this caller may see this actor. `false` for an actor that does not
/// exist, so the two cannot be told apart.
pub fn is_actor_visible_sync(
    conn: &mut PgConnection,
    viewer: Viewer,
    actor_id: Uuid,
) -> QueryResult<bool> {
    let user_id = viewer.user_id;
    let Some((world_id, is_npc, visible_to_players, owned_by)) = world_actors::table
        .filter(world_actors::id.eq(actor_id))
        .select((
            world_actors::world_id,
            world_actors::is_npc,
            world_actors::visible_to_players,
            world_actors::owned_by,
        ))
        .first::<(Uuid, bool, bool, Uuid)>(conn)
        .optional()?
    else {
        return Ok(false);
    };
    let v = Visibility {
        id: actor_id,
        is_npc,
        visible_to_players,
        owned_by,
    };
    // Reading as a player (spec 107 R6), the Game Master's ownership of the
    // NPCs they made shows them nothing.
    if v.seen_by_everyone() || (owned_by == user_id && viewer.as_character.is_none()) {
        return Ok(true);
    }
    if runs_the_world(conn, viewer, world_id) {
        return Ok(true);
    }
    let held = match viewer.as_character {
        Some(character) => HashSet::from([character]),
        None => {
            if holds(conn, user_id, actor_id)? {
                return Ok(true);
            }
            held_in_world(conn, user_id, world_id)?
        }
    };
    if held.contains(&actor_id) {
        return Ok(true);
    }
    // Spec 105 (US4): shown to the party, or to a character this caller holds.
    crate::auth::reveals::is_revealed(
        conn,
        crate::auth::reveals::RevealTarget::Actor,
        actor_id,
        &held,
    )
}

/// Refuses a by-id read of an actor this caller may not see, in the words a
/// missing actor gets.
pub async fn require_actor_visible(
    state: &AppState,
    viewer: Viewer,
    actor_id: Uuid,
) -> GraphQLResult<()> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let visible = is_actor_visible_sync_pg(&mut conn, viewer, actor_id)
        .await
        .map_err(|_| Error::new("Failed to load actor"))?;
    if visible {
        Ok(())
    } else {
        Err(Error::new("Actor not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND")))
    }
}

/// Whether a player may read this token's name.
///
/// The token's own switch, **and** the creature it stands for being one every
/// player may see. A token with no actor — a marker, or a copy whose NPC is
/// gone — is its own switch alone, since there is no creature to give away.
///
/// A Game Master never asks this: they read every name.
pub fn player_may_read_token_name(name_visible_to_players: bool, actor: Option<SeenActor>) -> bool {
    name_visible_to_players && actor.is_none_or(|actor| actor.seen_by_everyone())
}

/// The part of an actor that decides a token's name: whether every player may
/// see the creature at all.
#[derive(Clone, Copy, Debug)]
pub struct SeenActor {
    pub is_npc: bool,
    pub visible_to_players: bool,
}

impl SeenActor {
    fn seen_by_everyone(self) -> bool {
        !self.is_npc || self.visible_to_players
    }
}

impl From<Visibility> for SeenActor {
    fn from(v: Visibility) -> Self {
        SeenActor {
            is_npc: v.is_npc,
            visible_to_players: v.visible_to_players,
        }
    }
}

/// One row of what [`player_may_read_token_name`] needs, straight from the
/// database: a token, and the actor it stands for if it has one.
type TokenNameRow = (Uuid, bool, Option<bool>, Option<bool>);

fn name_rule(row: &TokenNameRow) -> bool {
    let (_, name_visible, is_npc, visible_to_players) = row;
    let actor = match (is_npc, visible_to_players) {
        (Some(is_npc), Some(visible_to_players)) => Some(SeenActor {
            is_npc: *is_npc,
            visible_to_players: *visible_to_players,
        }),
        _ => None,
    };
    player_may_read_token_name(*name_visible, actor)
}

fn name_rows(conn: &mut PgConnection, token_ids: &[Uuid]) -> QueryResult<Vec<TokenNameRow>> {
    use crate::schema::world_actors as actors;

    tokens::table
        .left_join(actors::table)
        .filter(tokens::token_id.eq_any(token_ids))
        .select((
            tokens::token_id,
            tokens::name_visible_to_players,
            actors::is_npc.nullable(),
            actors::visible_to_players.nullable(),
        ))
        .load::<TokenNameRow>(conn)
}

/// Of `token_ids`, the ones whose names players may read — one query for any
/// number of tokens. A token id that is not there is not in the answer.
pub fn readable_token_names_sync(
    conn: &mut PgConnection,
    token_ids: &[Uuid],
) -> QueryResult<HashSet<Uuid>> {
    if token_ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(name_rows(conn, token_ids)?
        .into_iter()
        .filter(name_rule)
        .map(|(token_id, _, _, _)| token_id)
        .collect())
}

/// Whether players may read this one token's name. `false` for a token that
/// is not there.
pub fn token_name_readable_sync(conn: &mut PgConnection, token_id: Uuid) -> QueryResult<bool> {
    Ok(name_rows(conn, &[token_id])?.first().is_some_and(name_rule))
}

// ============================================================================
// Spec 109: the same rule through sqlx. The Diesel forms above stay while
// their callers outside the identity area still hold a Diesel connection.
// ============================================================================

/// [`held_in_world`] through sqlx (spec 109).
pub(crate) async fn held_in_world_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<HashSet<Uuid>, sqlx::Error> {
    let levels = holding_levels();
    let mut held: HashSet<Uuid> = sqlx::query_scalar!(
        "SELECT actor_id FROM world_actor_permissions
         WHERE user_id = $1 AND level = ANY($2)
           AND actor_id IN (SELECT id FROM world_actors WHERE world_id = $3)",
        user_id,
        &levels as &[&str],
        world_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();

    held.extend(
        sqlx::query_scalar!(
            "SELECT c.actor_id FROM world_actor_claims c
             INNER JOIN world_members m ON m.id = c.world_member_id
             WHERE m.user_id = $1 AND m.world_id = $2",
            user_id,
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?,
    );

    held.extend(
        sqlx::query_scalar!(
            r#"SELECT actor_id AS "actor_id!" FROM tokens
               WHERE owner_user_id = $1
                 AND actor_id IN (SELECT id FROM world_actors WHERE world_id = $2)"#,
            user_id,
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?,
    );

    Ok(held)
}

/// [`holds`] through sqlx.
async fn holds_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let levels = holding_levels();
    let granted = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM world_actor_permissions
               WHERE actor_id = $1 AND user_id = $2 AND level = ANY($3)
           ) AS "granted!""#,
        actor_id,
        user_id,
        &levels as &[&str],
    )
    .fetch_one(&mut *conn)
    .await?;
    if granted {
        return Ok(true);
    }
    let claimed = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM world_actor_claims c
               INNER JOIN world_members m ON m.id = c.world_member_id
               WHERE c.actor_id = $1 AND m.user_id = $2
           ) AS "claimed!""#,
        actor_id,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if claimed {
        return Ok(true);
    }
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM tokens WHERE actor_id = $1 AND owner_user_id = $2
           ) AS "owned!""#,
        actor_id,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
}

/// A private twin of `auth::reveals::revealed_in_world` for actors, which has
/// no sqlx form yet (`auth/reveals.rs` is outside the identity area). Delete
/// it for that twin once it exists.
async fn revealed_actors_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    held: &HashSet<Uuid>,
) -> Result<HashSet<Uuid>, sqlx::Error> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    Ok(sqlx::query_scalar!(
        "SELECT target_actor_id FROM world_reveals
         WHERE world_id = $1 AND target_kind = $2
           AND (to_actor_id IS NULL OR to_actor_id = ANY($3))",
        world_id,
        crate::auth::reveals::RevealTarget::Actor.as_db_str(),
        &held,
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .flatten()
    .collect())
}

/// A private twin of `auth::reveals::is_revealed` for one actor, as
/// [`revealed_actors_pg`] is of `revealed_in_world`.
async fn actor_revealed_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    held: &HashSet<Uuid>,
) -> Result<bool, sqlx::Error> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM world_reveals
               WHERE target_actor_id = $1 AND (to_actor_id IS NULL OR to_actor_id = ANY($2))
           ) AS "revealed!""#,
        actor_id,
        &held,
    )
    .fetch_one(conn)
    .await
}

/// [`retain_visible_sync`] through sqlx (spec 109).
pub async fn retain_visible_sync_pg<T>(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    rows: Vec<T>,
    visibility: impl Fn(&T) -> Visibility,
) -> Result<Vec<T>, sqlx::Error> {
    if rows.iter().all(|row| visibility(row).seen_by_everyone())
        || viewer.runs_world_pg(conn, world_id).await
    {
        return Ok(rows);
    }
    let user_id = viewer.user_id;
    let held = match viewer.as_character {
        Some(character) => HashSet::from([character]),
        None => held_in_world_pg(conn, user_id, world_id).await?,
    };
    // Spec 105 (US4): what the Game Master has shown the party, or a
    // character this caller holds.
    let shown = revealed_actors_pg(conn, world_id, &held).await?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            let v = visibility(row);
            v.seen_by_everyone()
                || (v.owned_by == user_id && viewer.as_character.is_none())
                || held.contains(&v.id)
                || shown.contains(&v.id)
        })
        .collect())
}

/// [`is_actor_visible_sync`] through sqlx (spec 109).
pub async fn is_actor_visible_sync_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let user_id = viewer.user_id;
    let Some(row) = sqlx::query!(
        "SELECT world_id, is_npc, visible_to_players, owned_by FROM world_actors
         WHERE id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    let (world_id, owned_by) = (row.world_id, row.owned_by);
    let v = Visibility {
        id: actor_id,
        is_npc: row.is_npc,
        visible_to_players: row.visible_to_players,
        owned_by,
    };
    // Reading as a player (spec 107 R6), the Game Master's ownership of the
    // NPCs they made shows them nothing.
    if v.seen_by_everyone() || (owned_by == user_id && viewer.as_character.is_none()) {
        return Ok(true);
    }
    if viewer.runs_world_pg(conn, world_id).await {
        return Ok(true);
    }
    let held = match viewer.as_character {
        Some(character) => HashSet::from([character]),
        None => {
            if holds_pg(conn, user_id, actor_id).await? {
                return Ok(true);
            }
            held_in_world_pg(conn, user_id, world_id).await?
        }
    };
    if held.contains(&actor_id) {
        return Ok(true);
    }
    // Spec 105 (US4): shown to the party, or to a character this caller holds.
    actor_revealed_pg(conn, actor_id, &held).await
}

/// [`name_rows`] through sqlx.
async fn name_rows_pg(
    conn: &mut sqlx::PgConnection,
    token_ids: &[Uuid],
) -> Result<Vec<TokenNameRow>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT t.token_id AS "token_id!", t.name_visible_to_players AS "name_visible_to_players!",
                  a.is_npc AS "is_npc?", a.visible_to_players AS "visible_to_players?"
           FROM tokens t LEFT JOIN world_actors a ON a.id = t.actor_id
           WHERE t.token_id = ANY($1)"#,
        token_ids,
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|row| {
        (
            row.token_id,
            row.name_visible_to_players,
            row.is_npc,
            row.visible_to_players,
        )
    })
    .collect())
}

/// [`readable_token_names_sync`] through sqlx (spec 109).
pub async fn readable_token_names_sync_pg(
    conn: &mut sqlx::PgConnection,
    token_ids: &[Uuid],
) -> Result<HashSet<Uuid>, sqlx::Error> {
    if token_ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(name_rows_pg(conn, token_ids)
        .await?
        .into_iter()
        .filter(name_rule)
        .map(|(token_id, _, _, _)| token_id)
        .collect())
}

/// [`token_name_readable_sync`] through sqlx (spec 109).
pub async fn token_name_readable_sync_pg(
    conn: &mut sqlx::PgConnection,
    token_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(name_rows_pg(conn, &[token_id])
        .await?
        .first()
        .is_some_and(name_rule))
}

#[cfg(test)]
#[path = "npc_visibility_tests.rs"]
mod tests;
