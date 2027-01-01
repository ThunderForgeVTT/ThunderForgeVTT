//! The claim relation itself: the one arbiter that binds a player to a
//! character, the access a claim gives and takes back, and the error every
//! writer reports through. Split out of `mutations_actor_claims.rs` (spec
//! 109) when its sqlx form took that file past the thousand-line limit.

use async_graphql::{Error, ErrorExtensions};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::compendium::origin::ContentOrigin;
use crate::graphql::types::ActorPermissionLevel;
use crate::models::{ActorClaim, WorldActor, WorldMember};
use crate::play_pause::gate::GateError;

use super::{ALREADY_CLAIMED, CLAIM_CHANGED};

/// What a claim writer's transaction can fail with.
///
/// An enum rather than the plain string it used to be: a lost race has to
/// keep its identity all the way out to `extensions.code`, and a message
/// compared by text would break the moment somebody improved the wording.
#[derive(Debug)]
pub(super) enum ClaimError {
    AlreadyClaimed,
    ClaimChanged,
    Paused(GateError),
    Message(String),
}

impl From<GateError> for ClaimError {
    fn from(e: GateError) -> Self {
        ClaimError::Paused(e)
    }
}

impl From<sqlx::Error> for ClaimError {
    fn from(e: sqlx::Error) -> Self {
        ClaimError::Message(e.to_string())
    }
}

impl From<String> for ClaimError {
    fn from(s: String) -> Self {
        ClaimError::Message(s)
    }
}

impl From<ClaimError> for Error {
    fn from(e: ClaimError) -> Self {
        match e {
            ClaimError::AlreadyClaimed => already_claimed(),
            ClaimError::ClaimChanged => {
                Error::new("That character's player has changed since this page was loaded")
                    .extend_with(|_, ext| ext.set("code", CLAIM_CHANGED))
            }
            ClaimError::Paused(refusal) => refusal.into(),
            ClaimError::Message(message) => Error::new(message),
        }
    }
}

fn already_claimed() -> Error {
    Error::new("That character is already played by someone else")
        .extend_with(|_, ext| ext.set("code", ALREADY_CLAIMED))
}

/// Bind `member_id` to `actor_id`, if nobody has taken either side yet.
///
/// The single arbiter of this relation. A conditional insert, and whether a
/// row came back is the whole answer: `world_actor_claims` is unique on
/// `actor_id` *and* on `world_member_id`, so `ON CONFLICT DO NOTHING`
/// covers both halves of FR-034 — a character claimed twice, and a player
/// bound to two characters — in one statement that Postgres serialises on
/// the index. Every writer goes through here rather than issuing its own
/// insert, which is what makes "all three agree" a property of the code
/// rather than a promise.
///
/// A read-then-insert was the obvious alternative and is wrong for the
/// usual reason: the gap between the read and the write is exactly where
/// the second caller lands.
pub(super) async fn bind_claim(
    conn: &mut PgConnection,
    actor_id: Uuid,
    member_id: Uuid,
) -> Result<Option<ActorClaim>, sqlx::Error> {
    sqlx::query_as!(
        ActorClaim,
        "INSERT INTO world_actor_claims (actor_id, world_member_id)
         VALUES ($1, $2)
         ON CONFLICT DO NOTHING
         RETURNING id, actor_id, world_member_id, claimed_at",
        actor_id,
        member_id,
    )
    .fetch_optional(conn)
    .await
}

/// Give the player who has just been bound to `actor_id` the access playing
/// it requires (spec 063 FR-001 to FR-005, ADR-110).
///
/// Called by every writer immediately after its `bind_claim` returns a row,
/// inside that writer's transaction, and nowhere else. That placement is the
/// requirement rather than a convenience: a claim that committed without the
/// grant is the defect this exists to fix, and a grant that committed
/// without a claim is write access nobody decided to give (FR-002). A lost
/// race returns no row from `bind_claim` and never reaches here.
///
/// One statement covering the three cases the spec separates:
///
/// * no row — insert Editor, flagged as the claim's;
/// * a row below Editor — raise it to Editor and flag it, because the raise
///   is what the release must take back;
/// * a row at Editor or Owner — left exactly as it is, flag included. That
///   access is the Game Master's and has to survive the release (FR-005,
///   FR-013), so the claim must not take it over by flagging it.
///
/// "Below Editor" is written as "not Editor and not Owner" so that a level
/// the resolver cannot parse, which it reads as Viewer, is raised like one.
pub(super) async fn grant_claim_access(
    conn: &mut PgConnection,
    actor_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, granted_by_claim)
         VALUES ($1, $2, $3, $4, true)
         ON CONFLICT (actor_id, user_id) DO UPDATE
             SET level = $4, granted_by_claim = true, updated_at = $5
             WHERE world_actor_permissions.level <> ALL($6)",
        Uuid::now_v7(),
        actor_id,
        user_id,
        ActorPermissionLevel::Editor.as_db_str(),
        chrono::Utc::now().naive_utc(),
        &[
            ActorPermissionLevel::Editor.as_db_str().to_string(),
            ActorPermissionLevel::Owner.as_db_str().to_string(),
        ] as &[String],
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Take back what [`grant_claim_access`] gave, and only that (FR-012,
/// FR-013).
///
/// Deletes the row only while it is still flagged as the claim's. A hand
/// grant made before the claim was never flagged; one made since cleared
/// the flag (FR-008, in `permissioned_entity_resolvers`). Either way the row
/// is the Game Master's by the time this runs and is not touched, whatever
/// level it holds.
///
/// Deleted rather than lowered to what was there before: the only thing a
/// claim can have raised is an explicit Viewer, and no row at all resolves
/// to Viewer too.
pub(super) async fn revoke_claim_access(
    conn: &mut PgConnection,
    actor_id: Uuid,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    // Spec 107 FR-018: an assistant connected as this character goes too.
    crate::mcp::ending::forget_character(conn, user_id, actor_id).await?;
    Ok(sqlx::query!(
        "DELETE FROM world_actor_permissions
         WHERE actor_id = $1 AND user_id = $2 AND granted_by_claim = true",
        actor_id,
        user_id,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Which of the two unique constraints refused a `bind_claim`.
///
/// Both surface as zero rows, and they are different news: the character is
/// spoken for, or this player already has one. Read after the fact rather
/// than inspecting the constraint name, because `ON CONFLICT DO NOTHING`
/// reports no constraint at all and the two paths need different messages.
pub(super) async fn explain_failed_bind(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> Result<ClaimError, sqlx::Error> {
    let taken = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "n!" FROM world_actor_claims WHERE actor_id = $1"#,
        actor_id
    )
    .fetch_one(conn)
    .await?
        > 0;

    Ok(if taken {
        ClaimError::AlreadyClaimed
    } else {
        ClaimError::Message("That player already plays another character".to_string())
    })
}

/// The `world_members` row of `user_id` in `world_id`, if any.
pub(super) async fn member_of(
    conn: &mut PgConnection,
    world_id: Uuid,
    user_id: Uuid,
) -> Result<Option<WorldMember>, sqlx::Error> {
    sqlx::query_as!(
        WorldMember,
        "SELECT id, world_id, user_id, role, joined_at, created_at, updated_at
         FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world_id,
        user_id,
    )
    .fetch_optional(conn)
    .await
}

/// Looks up the caller's `world_members` row for `world_id`, and rejects
/// (a) non-members, (b) the GM/Owner role (this feature is non-GM-only),
/// and (c) a member who already holds a claim in this world (FR-014).
/// Shared by `claimActor`/`createAndClaimActor`.
pub(super) async fn require_no_existing_claim(
    conn: &mut PgConnection,
    world_id: Uuid,
    user_id: Uuid,
) -> Result<WorldMember, String> {
    let member = member_of(conn, world_id, user_id)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "You are not a member of this world".to_string())?;

    if thunderforge_authz::Role::from_stored(&member.role)
        .is_some_and(thunderforge_authz::Role::runs_the_world)
    {
        return Err("The GM does not claim characters".to_string());
    }

    let already_claimed = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "n!" FROM world_actor_claims WHERE world_member_id = $1"#,
        member.id
    )
    .fetch_one(conn)
    .await
    .map_err(|e| format!("Failed to check existing claim: {e}"))?;

    if already_claimed > 0 {
        return Err("You have already claimed a character in this world".to_string());
    }

    Ok(member)
}

/// Locks an actor's row until the transaction ends (spec 132). Every writer
/// of a claim, and every writer of an actor's kind, takes this before it
/// reads either, so a claim and a conversion cannot pass each other.
///
/// Several rows are locked in the order of their ids. No row is no error: the
/// read that follows says "not found".
pub(super) async fn lock_actors(
    conn: &mut PgConnection,
    actor_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "SELECT id FROM world_actors WHERE id = ANY($1) ORDER BY id FOR UPDATE",
        actor_ids
    )
    .fetch_all(conn)
    .await?;
    Ok(())
}

/// Counts a claim made or released as a change to the actor.
pub(super) async fn touch_actors(
    conn: &mut PgConnection,
    actor_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE world_actors SET updated_at = $2 WHERE id = ANY($1)",
        actor_ids,
        chrono::Utc::now().naive_utc(),
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// One actor by id, optionally only if it is in `world_id`.
pub(super) async fn actor_row(
    conn: &mut PgConnection,
    actor_id: Uuid,
    world_id: Option<Uuid>,
) -> Result<Option<WorldActor>, sqlx::Error> {
    sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: ContentOrigin"
           FROM world_actors
           WHERE id = $1 AND ($2::uuid IS NULL OR world_id = $2)"#,
        actor_id,
        world_id,
    )
    .fetch_optional(conn)
    .await
}
