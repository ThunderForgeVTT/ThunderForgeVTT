//! Spec 017: player onboarding — invite-to-actor selection. Actor
//! "available for claiming" flag, atomic claiming, player-created
//! characters, and GM un-claim. See
//! specs/017-invite-actor-selection/contracts/graphql-actor-claim.md.

use async_graphql::{Context, Error, ErrorExtensions, Result as GraphQLResult};
use sqlx::Connection as _;
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::{
    GraphQLActorClaim, GraphQLWorldActor, GraphQLWorldMember, app_state, authenticated_user,
};
use crate::mcp::directive::mcp;
use crate::models::{ActorClaim, WorldActor};
use crate::play_pause::gate::{refuse_if_paused_pg, refuse_world_if_paused};
use crate::state::AppState;
use crate::world_events::announce_actor_access_changed_pg;

use relation::{
    ClaimError, actor_row, bind_claim, explain_failed_bind, grant_claim_access, lock_actors,
    member_of, require_no_existing_claim, revoke_claim_access, touch_actors,
};

/// The extension code the loser of a contested character receives.
///
/// Spec 031 FR-034. Three surfaces write this relation — the players
/// section, the actor page, and a player's own selection screen — and all
/// three have to be able to tell "somebody else got there first" from "the
/// request failed". A generic refusal would have a Game Master re-trying a
/// binding that is working exactly as designed.
pub const ALREADY_CLAIMED: &str = "ALREADY_CLAIMED";

/// The extension code an un-claim receives when the claim it was looking at
/// is no longer the one on the row.
///
/// The actor page shows who holds a character and offers to release them.
/// Between that read and the click, the players section may have bound
/// somebody else. Without this the release would silently erase a binding
/// its operator never saw — the one outcome FR-034 is written to prevent.
pub const CLAIM_CHANGED: &str = "CLAIM_CHANGED";

fn actor_claim_to_graphql(claim: ActorClaim, claimed_by_user_id: Uuid) -> GraphQLActorClaim {
    GraphQLActorClaim {
        actor_id: claim.actor_id,
        world_member_id: claim.world_member_id,
        claimed_by_user_id,
        claimed_at: claim.claimed_at,
    }
}

async fn connection(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

/// Loads a `GraphQLWorldActor` by id — shared by `GraphQLActorClaim::actor`.
pub async fn load_actor_impl(state: &AppState, actor_id: Uuid) -> GraphQLResult<GraphQLWorldActor> {
    let mut conn = connection(state).await?;
    let actor = actor_row(&mut conn, actor_id, None)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Error::new("Actor not found"))?;

    Ok(GraphQLWorldActor::from(actor))
}

/// Who currently has `actor_id` claimed, if anyone — shared by
/// `GraphQLWorldActor::claimed_by` (FR-012).
pub async fn claimed_by_impl(
    state: &AppState,
    actor_id: Uuid,
) -> GraphQLResult<Option<GraphQLWorldMember>> {
    let mut conn = connection(state).await?;

    let row = sqlx::query!(
        "SELECT m.id, m.world_id, m.user_id, u.username
         FROM world_actor_claims c
         JOIN world_members m ON m.id = c.world_member_id
         JOIN users u ON u.id = m.user_id
         WHERE c.actor_id = $1
         LIMIT 1",
        actor_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to look up claim: {e}")))?;

    Ok(row.map(|r| GraphQLWorldMember {
        id: r.id,
        world_id: r.world_id,
        user_id: r.user_id,
        username: r.username,
    }))
}

/// Spec 023 (FR-004): the character `member_id` has claimed, if any — the
/// reverse of `claimed_by_impl` (this reads the same `world_actor_claims`
/// row, joined the other direction). `None` when the member hasn't
/// claimed a character.
pub async fn claimed_actor_impl(
    state: &AppState,
    member_id: Uuid,
) -> GraphQLResult<Option<GraphQLWorldActor>> {
    let mut conn = connection(state).await?;

    let actor = sqlx::query_as!(
        WorldActor,
        r#"SELECT a.id, a.world_id, a.scene_id, a.actor_type, a.game_system_id, a.label,
                  a.created_by, a.owned_by, a.is_public, a.is_npc, a.created_at, a.updated_at,
                  a.description, a.available_for_claim, a.is_unique, a.visible_to_players,
                  a.art_locked, a.origin AS "origin: ContentOrigin"
           FROM world_actor_claims c
           JOIN world_actors a ON a.id = c.actor_id
           WHERE c.world_member_id = $1
           LIMIT 1"#,
        member_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to look up claimed actor: {e}")))?;

    Ok(actor.map(GraphQLWorldActor::from))
}

/// `myActorClaim(worldId)`: `None` for the GM/Owner role (FR-003) or a
/// non-GM member with no claim; otherwise the claimed `GraphQLActorClaim`.
pub async fn my_actor_claim_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
) -> GraphQLResult<Option<GraphQLActorClaim>> {
    let mut conn = connection(state).await?;

    let lookup: Result<Option<GraphQLActorClaim>, sqlx::Error> = async {
        let Some(member) = member_of(&mut conn, world_id, user_id).await? else {
            return Ok(None);
        };

        if thunderforge_authz::Role::from_stored(&member.role)
            .is_some_and(thunderforge_authz::Role::runs_the_world)
        {
            return Ok(None);
        }

        let claim = sqlx::query_as!(
            ActorClaim,
            "SELECT id, actor_id, world_member_id, claimed_at
             FROM world_actor_claims WHERE world_member_id = $1 LIMIT 1",
            member.id,
        )
        .fetch_optional(&mut *conn)
        .await?;

        Ok(claim.map(|c| actor_claim_to_graphql(c, member.user_id)))
    }
    .await;
    lookup.map_err(|e| Error::new(format!("Failed to look up claim: {e}")))
}

/// `availableActors(worldId)`: PC-classified, flagged available, and
/// currently unclaimed actors in the world.
pub async fn available_actors_impl(
    state: &AppState,
    world_id: Uuid,
) -> GraphQLResult<Vec<WorldActor>> {
    let mut conn = connection(state).await?;

    let rows = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: ContentOrigin"
           FROM world_actors a
           WHERE world_id = $1 AND is_npc = false AND available_for_claim = true
             AND NOT EXISTS (SELECT 1 FROM world_actor_claims c WHERE c.actor_id = a.id)"#,
        world_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load available actors"))?;
    drop(conn);

    crate::moderation::filter_visible(state, "world_actor", rows, |a| a.id).await
}

/// Testable core of `ActorClaimMutation::claim_actor`. Atomic: an
/// application-level availability check plus `bind_claim` as the arbiter
/// (research.md §4) — a lost race surfaces as `ALREADY_CLAIMED`, never a
/// silent double-claim, and it is the same arbiter the players section's
/// `set_player_character_binding_impl` goes through (spec 031 FR-034).
pub async fn claim_actor_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
    actor_id: Uuid,
) -> GraphQLResult<GraphQLActorClaim> {
    let mut conn = connection(state).await?;

    let claimed: Result<ActorClaim, ClaimError> = async {
        let mut tx = conn.begin().await?;
        let member = require_no_existing_claim(&mut tx, world_id, user_id).await?;
        refuse_if_paused_pg(&mut tx, world_id).await?;

        lock_actors(&mut tx, &[actor_id]).await?;
        let actor = actor_row(&mut tx, actor_id, Some(world_id))
            .await
            .ok()
            .flatten()
            .ok_or_else(|| "Actor not found in this world".to_string())?;

        if actor.is_npc || !actor.available_for_claim {
            return Err("This character is not available to claim"
                .to_string()
                .into());
        }

        let claim = match bind_claim(&mut tx, actor.id, member.id).await? {
            Some(claim) => {
                grant_claim_access(&mut tx, actor.id, member.user_id).await?;
                touch_actors(&mut tx, &[actor.id]).await?;
                claim
            }
            None => return Err(explain_failed_bind(&mut tx, actor.id).await?),
        };
        tx.commit().await?;
        Ok(claim)
    }
    .await;
    let claim = claimed.map_err(Error::from)?;

    // After the commit, so nobody is told about access a rollback then
    // takes away.
    announce_actor_access_changed_pg(&mut conn, world_id, claim.actor_id, user_id).await;

    Ok(actor_claim_to_graphql(claim, user_id))
}

/// Testable core of `ActorClaimMutation::create_and_claim_actor`. Re-checks
/// `allow_player_created_actors` server-side regardless of client UI state
/// (FR-008/FR-009) — no race is possible since the actor doesn't exist for
/// anyone else to contend over until this transaction commits.
pub async fn create_and_claim_actor_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
    name: String,
    description: Option<String>,
) -> GraphQLResult<GraphQLActorClaim> {
    if name.trim().is_empty() {
        return Err(Error::new("Character name must not be empty"));
    }

    let mut conn = connection(state).await?;

    let claimed: Result<ActorClaim, ClaimError> = async {
        let mut tx = conn.begin().await?;
        let member = require_no_existing_claim(&mut tx, world_id, user_id).await?;
        refuse_if_paused_pg(&mut tx, world_id).await?;

        let world = sqlx::query!(
            "SELECT allow_player_created_actors, game_system_id FROM worlds WHERE id = $1",
            world_id
        )
        .fetch_optional(&mut *tx)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "World not found".to_string())?;

        if !world.allow_player_created_actors {
            return Err("This world's GM has not enabled player-created characters"
                .to_string()
                .into());
        }

        let scene_id = sqlx::query_scalar!(
            "SELECT scene_id FROM scenes WHERE world_id = $1 ORDER BY created_at ASC LIMIT 1",
            world_id
        )
        .fetch_optional(&mut *tx)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "World has no scenes to assign the new character to".to_string())?;

        // The world's system, as `createActor` gives a Game Master's actor.
        // This used to be "generic" outright, a system nothing declares: a
        // player who made their own character in a Roll for Shoes world got
        // no sheet, and every write to it was refused as a system mismatch.
        // "generic" is only the placeholder for a world that has chosen
        // nothing, because the DB check wants a non-null id for a character.
        let game_system_id = world
            .game_system_id
            .unwrap_or_else(|| "generic".to_string());

        let created_id = sqlx::query_scalar!(
            "INSERT INTO world_actors
                 (origin, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, description, visible_to_players, is_unique)
             VALUES ($1, $2, $3, 'character', $4, $5, $6, $6, false, false, $7, false, false)
             RETURNING id",
            // Made here, by a person: authored (spec 048 FR-033a).
            ContentOrigin::Authored as ContentOrigin,
            world_id,
            scene_id,
            game_system_id,
            name,
            user_id,
            description,
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| format!("Failed to create character: {e}"))?;

        // available_for_claim defaults to false at insert time (the
        // migration's column default); flip it true so this new,
        // already-claimed character is consistent with data-model.md's
        // rule that a claimed actor's flag reflects reality even
        // though it's excluded from `availableActors` while claimed.
        sqlx::query!(
            "UPDATE world_actors SET available_for_claim = true WHERE id = $1",
            created_id
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("Failed to flag new character available: {e}"))?;

        // Through the same arbiter as every other writer, even though
        // this character was created a line ago and nobody else can be
        // contending for it. One code path for the relation is the
        // point of FR-034; an "it cannot race here" shortcut is how
        // the three writers drifted apart in the first place.
        let claim = match bind_claim(&mut tx, created_id, member.id).await? {
            Some(claim) => {
                grant_claim_access(&mut tx, created_id, member.user_id).await?;
                claim
            }
            None => return Err(explain_failed_bind(&mut tx, created_id).await?),
        };
        tx.commit().await?;
        Ok(claim)
    }
    .await;
    let claim = claimed.map_err(Error::from)?;

    announce_actor_access_changed_pg(&mut conn, world_id, claim.actor_id, user_id).await;

    Ok(actor_claim_to_graphql(claim, user_id))
}

/// Testable core of `ActorClaimMutation::set_actor_availability`. Requires
/// Owner-level Actor permission — reuses spec 010's existing check
/// verbatim, no new authority (research.md §6).
pub async fn set_actor_availability_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    available: bool,
) -> GraphQLResult<GraphQLWorldActor> {
    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Owner,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    let mut conn = connection(state).await?;
    let failed = |e: sqlx::Error| Error::new(format!("Failed to update availability: {e}"));
    let mut tx = conn.begin().await.map_err(failed)?;

    lock_actors(&mut tx, &[actor_id]).await.map_err(failed)?;
    let actor = actor_row(&mut tx, actor_id, None)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Error::new("Actor not found"))?;

    if available && actor.is_npc {
        return Err(Error::new(
            "Only player characters can be marked available for claiming",
        ));
    }

    let updated = sqlx::query_as!(
        WorldActor,
        r#"UPDATE world_actors SET available_for_claim = $2, updated_at = $3 WHERE id = $1
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        actor_id,
        available,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;

    // An open Actors page shows who is offered (spec 132).
    announce_actor_access_changed_pg(&mut conn, updated.world_id, actor_id, user_id).await;

    Ok(GraphQLWorldActor::from(updated))
}

/// Testable core of `ActorClaimMutation::unclaim_actor`. Same Owner-level
/// check as `set_actor_availability_impl` (GM authority, Clarifications
/// Q3). Does NOT touch `available_for_claim` — an unclaimed, still-flagged
/// actor becomes visible again automatically (data-model.md).
///
/// `expected_world_member_id` is spec 031 FR-034's half of the agreement
/// between the three writers. When the caller says which claim it is
/// releasing, the delete is conditional on that still being the claim on
/// the row, and a mismatch is refused as `CLAIM_CHANGED` rather than
/// quietly destroying a binding made in between. `None` keeps the original
/// unconditional behaviour for callers that hold no such expectation.
///
/// Spec 063 FR-012: the release also takes back the access the claim gave,
/// in one transaction with the delete. It ran as bare statements before,
/// which was sound while there was one of them; with two, a failure between
/// them would leave a player able to write to a character they no longer
/// hold, which is the outcome FR-014 forbids by every route.
pub async fn unclaim_actor_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    expected_world_member_id: Option<Uuid>,
) -> GraphQLResult<GraphQLWorldActor> {
    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Owner,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    let mut conn = connection(state).await?;

    let released: Result<(WorldActor, bool), ClaimError> = async {
        let mut tx = conn.begin().await?;
        lock_actors(&mut tx, &[actor_id]).await?;
        // The member each deleted claim belonged to, because that is whose
        // access the claim created. Read from the delete itself rather than
        // beforehand: a read-then-delete could revoke for a claim that a
        // concurrent rebinding had already replaced. With an expectation, the
        // delete is conditional on that member still holding the claim.
        let released_members = sqlx::query_scalar!(
            "DELETE FROM world_actor_claims
             WHERE actor_id = $1 AND ($2::uuid IS NULL OR world_member_id = $2)
             RETURNING world_member_id",
            actor_id,
            expected_world_member_id,
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ClaimError::Message(format!("Failed to unclaim character: {e}")))?;

        // Zero rows with a stated expectation means the row moved on:
        // the character is either free already or now played by
        // somebody else. Either way the operator is looking at a stale
        // screen, and the honest answer is to say so and let them
        // re-read it.
        if released_members.is_empty() && expected_world_member_id.is_some() {
            return Err(ClaimError::ClaimChanged);
        }

        for member_id in &released_members {
            let holder_id = sqlx::query_scalar!(
                "SELECT user_id FROM world_members WHERE id = $1 LIMIT 1",
                member_id
            )
            .fetch_one(&mut *tx)
            .await?;
            revoke_claim_access(&mut tx, actor_id, holder_id).await?;
        }
        if !released_members.is_empty() {
            touch_actors(&mut tx, &[actor_id]).await?;
        }

        let actor = actor_row(&mut tx, actor_id, None)
            .await
            .and_then(|a| a.ok_or(sqlx::Error::RowNotFound))
            .map_err(|e| ClaimError::Message(format!("Actor not found after unclaim: {e}")))?;

        tx.commit().await?;
        Ok((actor, !released_members.is_empty()))
    }
    .await;
    let (actor, released) = released.map_err(Error::from)?;

    // Releasing a character nobody held changed nobody's access.
    if released {
        announce_actor_access_changed_pg(&mut conn, actor.world_id, actor.id, user_id).await;
    }

    Ok(GraphQLWorldActor::from(actor))
}

/// Testable core of `ActorClaimMutation::set_player_character_binding` —
/// spec 031 FR-034, the players section's own writer of this relation.
///
/// # Who may
///
/// A Game Master, over somebody else's binding. That is not the authority
/// `claim_actor` uses (a player, over their own) and not the one the actor
/// page uses (Owner-level permission on one actor); it is authority over
/// the *world*, so it asks the same question `mutations_invites.rs` asks
/// before a role change: `is_dm_of_world`. Constitution Principle III —
/// the players section's picker is chrome, and this is where the answer
/// actually lives.
///
/// # Re-binding, not stacking
///
/// Setting a binding for a player who already has one releases the old
/// claim first, inside the same transaction. The alternative — refusing
/// until the GM un-binds by hand — is two steps for what a GM experiences
/// as one correction, and it leaves a window in which the player has
/// nobody. `None` for `actor_id` is that release on its own.
///
/// A character somebody else already plays is refused rather than
/// re-pointed, because taking a character away from a player is a decision
/// the GM should make deliberately on that player's card, not a side
/// effect of a picker.
pub async fn set_player_character_binding_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    world_member_id: Uuid,
    actor_id: Option<Uuid>,
) -> GraphQLResult<Option<GraphQLWorldActor>> {
    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(
            Error::new("Only Owners and GMs can set a player's character")
                .extend_with(|_, ext| ext.set("code", "FORBIDDEN")),
        );
    }
    refuse_world_if_paused(state, world_id).await?;

    let mut conn = connection(state).await?;

    let rebound: Result<(Option<WorldActor>, Vec<Uuid>), ClaimError> = async {
        let mut tx = conn.begin().await?;
        let member = sqlx::query!(
            "SELECT id, user_id FROM world_members WHERE id = $1 AND world_id = $2 LIMIT 1",
            world_member_id,
            world_id,
        )
        .fetch_optional(&mut *tx)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| "That player is not a member of this world".to_string())?;

        // Both characters at once, in one order, so two players swapping
        // characters wait for each other instead of deadlocking.
        let mut touched = sqlx::query_scalar!(
            "SELECT actor_id FROM world_actor_claims WHERE world_member_id = $1",
            member.id
        )
        .fetch_all(&mut *tx)
        .await?;
        touched.extend(actor_id);
        lock_actors(&mut tx, &touched).await?;

        // Spec 063 FR-012: the old character's claim goes, and with it
        // the access that claim gave. Inside this transaction, so a
        // refused bind below restores both together.
        let released = sqlx::query_scalar!(
            "DELETE FROM world_actor_claims WHERE world_member_id = $1 RETURNING actor_id",
            member.id
        )
        .fetch_all(&mut *tx)
        .await?;
        for released_actor_id in &released {
            revoke_claim_access(&mut tx, *released_actor_id, member.user_id).await?;
        }
        touch_actors(&mut tx, &released).await?;

        let Some(actor_id) = actor_id else {
            tx.commit().await?;
            return Ok((None, released));
        };

        let actor = actor_row(&mut tx, actor_id, Some(world_id))
            .await
            .ok()
            .flatten()
            .ok_or_else(|| "Character not found in this world".to_string())?;

        if actor.is_npc {
            return Err("An NPC cannot be given to a player".to_string().into());
        }

        // The arbiter. A refusal here rolls back the release above, so
        // a lost race leaves the player on the character they had
        // rather than on nobody.
        if bind_claim(&mut tx, actor.id, member.id).await?.is_none() {
            return Err(explain_failed_bind(&mut tx, actor.id).await?);
        }

        // FR-003: a binding from the players section is a claim like
        // any other and carries the same rights. A player re-bound to
        // the character they already had lost the flagged row a few
        // lines up and gets it back here, so that case needs no branch.
        grant_claim_access(&mut tx, actor.id, member.user_id).await?;
        touch_actors(&mut tx, &[actor.id]).await?;

        // `available_for_claim` is deliberately left alone. It means
        // "offered on the selection screen", and a GM handing out a
        // character has not offered it to the room — flipping it true
        // here would put the character on that screen the moment this
        // binding was lifted.
        tx.commit().await?;
        Ok((Some(actor), released))
    }
    .await;
    let (bound, released) = rebound.map_err(Error::from)?;

    // Both ends of a re-binding changed: the character let go of, and
    // the one taken up. Once each, including when they are the same one.
    let mut changed = released;
    if let Some(actor) = &bound {
        changed.push(actor.id);
    }
    changed.sort_unstable();
    changed.dedup();
    for changed_actor_id in changed {
        announce_actor_access_changed_pg(&mut conn, world_id, changed_actor_id, user_id).await;
    }

    Ok(bound.map(GraphQLWorldActor::from))
}

#[derive(Default)]
pub struct ActorClaimMutation;

#[async_graphql::Object]
impl ActorClaimMutation {
    async fn claim_actor(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        actor_id: Uuid,
    ) -> GraphQLResult<GraphQLActorClaim> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        claim_actor_impl(state, auth_user.user_id, world_id, actor_id).await
    }

    async fn create_and_claim_actor(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        name: String,
        description: Option<String>,
    ) -> GraphQLResult<GraphQLActorClaim> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        create_and_claim_actor_impl(state, auth_user.user_id, world_id, name, description).await
    }

    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actor_availability(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        available: bool,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_actor_availability_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            actor_id,
            available,
        )
        .await
    }

    /// Free a claimed character. `expected_world_member_id` names the claim
    /// the caller was looking at, so a release cannot land on one it never
    /// saw (spec 031 FR-034).
    async fn unclaim_actor(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        expected_world_member_id: Option<Uuid>,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        unclaim_actor_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            actor_id,
            expected_world_member_id,
        )
        .await
    }

    /// Set (or clear, with a null `actor_id`) which character a player is
    /// playing — the players section's writer of the claim relation.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_player_character_binding(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        world_member_id: Uuid,
        actor_id: Option<Uuid>,
    ) -> GraphQLResult<Option<GraphQLWorldActor>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_player_character_binding_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            world_member_id,
            actor_id,
        )
        .await
    }
}

#[derive(Default)]
pub struct ActorClaimQuery;

#[async_graphql::Object]
impl ActorClaimQuery {
    async fn my_actor_claim(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLActorClaim>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        my_actor_claim_impl(state, auth_user.user_id, world_id).await
    }

    async fn available_actors(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLWorldActor>> {
        let state = app_state(ctx)?;
        let _auth_user = authenticated_user(ctx)?;
        let actors = available_actors_impl(state, world_id).await?;
        Ok(actors.into_iter().map(GraphQLWorldActor::from).collect())
    }
}

#[path = "mutations_actor_claims_relation.rs"]
mod relation;

#[cfg(test)]
#[path = "mutations_actor_claims_tests.rs"]
mod tests;

// Spec 063's tests, in a file of their own: with them the file above ran
// past the thousand-line limit.
#[cfg(test)]
#[path = "mutations_actor_claims_access_tests.rs"]
mod access_tests;
