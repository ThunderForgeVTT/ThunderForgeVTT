//! Spec 044 phase (c), contracts §5 B6, ADR-105; spec 063, ADR-110: who may
//! change an actor's portrait and token.
//!
//! # Why this still asks more than the ladder
//!
//! ADR-050's ladder (Viewer < Editor < Owner) answers "may this person change
//! this actor". Until spec 063 a player holding a character resolved to
//! Viewer on it, and this module was the one right a claim conferred. A
//! claim now grants Editor (ADR-110), so the ladder alone would say yes to
//! every holder — and the two switches a Game Master has for withdrawing a
//! holder's say over the look would stop binding the only people they were
//! written for (spec 063 FR-009, FR-011).
//!
//! So the question here is not only how high the caller stands but how they
//! got there. `world_actor_permissions.granted_by_claim` is the answer.
//!
//! # The rule
//!
//! Editor or above **granted by hand** may, always, and so may a Game Master
//! or an administrator: none is touched by either switch (FR-032, spec 063
//! FR-010). Everybody else, including a holder whose Editor came from the
//! claim, may when and only when all three hold:
//!
//! 1. they hold a live claim on the actor (`world_actor_claims`), which is
//!    also how a player who created their own character holds it;
//! 2. the actor's world has `allow_player_actor_art` on (FR-030a);
//! 3. the actor is not `art_locked` (FR-030b).
//!
//! Each failure is its own refusal with its own words, because SC-010 asks
//! that a player be told which rule stopped them.

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use uuid::Uuid;

use crate::auth::actor_permissions::effective_actor_permission_on;
use crate::graphql::types::ActorPermissionLevel;
use crate::state::AppState;

/// Why a caller may not change an actor's imagery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageryRefusal {
    /// Neither granted Editor on the actor by hand nor the player holding it.
    NotHolder,
    /// The Game Master has turned the grant off for the whole world.
    WorldSettingOff,
    /// The Game Master has locked this one character's look.
    Locked,
}

impl ImageryRefusal {
    /// The sentence a refused player reads (contracts §5).
    pub fn message(self) -> &'static str {
        match self {
            ImageryRefusal::NotHolder => {
                "Only the player who holds this character may change its art."
            }
            ImageryRefusal::WorldSettingOff => {
                "The Game Master has turned off players changing their character's art in this world."
            }
            ImageryRefusal::Locked => "The Game Master has locked this character's look.",
        }
    }

    /// A stable name for the refusal, so a client can tell them apart
    /// without comparing sentences.
    pub fn reason(self) -> &'static str {
        match self {
            ImageryRefusal::NotHolder => "NOT_HOLDER",
            ImageryRefusal::WorldSettingOff => "PLAYER_ART_OFF",
            ImageryRefusal::Locked => "ART_LOCKED",
        }
    }

    pub fn into_error(self) -> Error {
        Error::new(self.message()).extend_with(|_, ext| {
            ext.set("code", "FORBIDDEN");
            ext.set("reason", self.reason());
        })
    }
}

/// B6 for the holder alone, given a connection: `Ok(())` when the caller's
/// claim, the world setting and the lock all allow it.
///
/// A lock is reported before the world setting when both apply: it is the
/// narrower of the two, and the one a player is likelier to ask about.
pub async fn holder_may_change_imagery(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> Result<Result<(), ImageryRefusal>, sqlx::Error> {
    let holds = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "n!" FROM world_actor_claims c
           INNER JOIN world_members m ON m.id = c.world_member_id
           WHERE c.actor_id = $1 AND m.user_id = $2"#,
        actor_id,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await?
        > 0;
    if !holds {
        return Ok(Err(ImageryRefusal::NotHolder));
    }

    // No such actor is an error, as it was: `fetch_one` fails on no row.
    let row = sqlx::query!(
        "SELECT a.art_locked, w.allow_player_actor_art
         FROM world_actors a INNER JOIN worlds w ON w.id = a.world_id
         WHERE a.id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let (locked, allowed) = (row.art_locked, row.allow_player_actor_art);
    if locked {
        return Ok(Err(ImageryRefusal::Locked));
    }
    if !allowed {
        return Ok(Err(ImageryRefusal::WorldSettingOff));
    }
    Ok(Ok(()))
}

/// The whole of B6: `Ok(Ok(()))` when the caller may change the actor's
/// portrait and token, `Ok(Err(refusal))` when they may not, and `Err` when
/// the question could not be answered (no such actor, no connection).
pub async fn may_change_actor_imagery(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<Result<(), ImageryRefusal>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    may_change_actor_imagery_on(&mut conn, user_id, is_admin, actor_id).await
}

/// [`may_change_actor_imagery`] on a connection the caller already holds.
pub async fn may_change_actor_imagery_on(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<Result<(), ImageryRefusal>> {
    let level = effective_actor_permission_on(&mut *conn, user_id, is_admin, actor_id).await?;

    // Owner is never a claim's doing. A claim grants Editor and no more, and
    // a Game Master or administrator resolves to Owner before any row is
    // read — so this also keeps a Game Master who happens to be bound to a
    // character out of the holder's checks below.
    if level.rank() >= ActorPermissionLevel::Owner.rank() {
        return Ok(Ok(()));
    }
    let editor = level.rank() >= ActorPermissionLevel::Editor.rank();

    let answer = async {
        // Spec 063 FR-009: Editor the claim gave does not carry the
        // unconditional right. A hand grant is never flagged and passes
        // here; the holder is flagged and goes on to the same three checks
        // they faced when a claim granted nothing.
        if editor && !access_came_from_claim(&mut *conn, user_id, actor_id).await? {
            return Ok(Ok(()));
        }
        holder_may_change_imagery(&mut *conn, user_id, actor_id).await
    };
    answer
        .await
        .map_err(|_: sqlx::Error| Error::new("Failed to load actor"))
}

/// Whether the caller's grant on this actor is one a claim created.
///
/// No row is `false`: there is nothing a claim could have created.
async fn access_came_from_claim(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT granted_by_claim FROM world_actor_permissions
         WHERE actor_id = $1 AND user_id = $2
         LIMIT 1",
        actor_id,
        user_id,
    )
    .fetch_optional(conn)
    .await?
    .unwrap_or(false))
}

/// [`may_change_actor_imagery`], refusing with the refusal's own message.
pub async fn require_actor_imagery(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<()> {
    may_change_actor_imagery(state, user_id, is_admin, actor_id)
        .await?
        .map_err(ImageryRefusal::into_error)
}

#[cfg(test)]
#[path = "actor_imagery_tests.rs"]
mod tests;
