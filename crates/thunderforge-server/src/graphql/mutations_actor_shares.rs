//! Spec 010: actor sharing and cross-world copy (`createActorShareLink`,
//! `revokeActorShareLink`, `sharedActor`, `copySharedActorToWorld`). See
//! contracts/actor-share.md.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use chrono::Utc;
use sqlx::Connection as _;
use uuid::Uuid;

use crate::auth::actor_permissions::effective_actor_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::anonymous::caller_id;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::share_codes::generate_link_code;
use crate::graphql::share_rate_limit as rate_limit;
use crate::graphql::types::{ActorPermissionLevel, GraphQLActorShareLink, SharedActorPreview};
use crate::graphql::{GraphQLActorSystemData, GraphQLWorldActor, app_state, authenticated_user};
use crate::models::{ActorShare, ActorSystemData, WorldActor};
use crate::play_pause::gate::refuse_world_if_paused;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct CopySharedActorInput {
    pub share_code: String,
    pub destination_world_id: Uuid,
}

/// The one sentence every failed lookup in this module produces.
///
/// ADR-071: an unknown code, a revoked share, a deleted actor and a moderated
/// one must be indistinguishable to an outsider, because distinguishing them is
/// a probe — and that matters more now the caller need not have an account. A
/// constant rather than four string literals so they cannot drift apart later,
/// which is exactly how this kind of leak is usually introduced.
pub const UNAVAILABLE: &str = "This share link is no longer available";

async fn load_active_share(
    conn: &mut sqlx::PgConnection,
    share_code: &str,
) -> Result<ActorShare, String> {
    let share = sqlx::query_as!(
        ActorShare,
        "SELECT id, actor_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_actor_shares
         WHERE share_code = $1 AND revoked = false
         LIMIT 1",
        share_code,
    )
    .fetch_optional(&mut *conn)
    .await
    .ok()
    .flatten()
    .ok_or_else(|| UNAVAILABLE.to_string())?;
    // Spec 039 FR-038: a disabled owner's links resolve as dead. Fails closed.
    if crate::moderation::standing::is_disabled(conn, share.created_by)
        .await
        .unwrap_or(true)
    {
        return Err(UNAVAILABLE.to_string());
    }
    Ok(share)
}

/// One actor row by id.
async fn actor_by_id(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
) -> Result<Option<WorldActor>, sqlx::Error> {
    sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: ContentOrigin"
           FROM world_actors WHERE id = $1"#,
        actor_id,
    )
    .fetch_optional(conn)
    .await
}

/// An actor's system data row, if it has one.
async fn system_data_of(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
) -> Result<Option<ActorSystemData>, sqlx::Error> {
    sqlx::query_as!(
        ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_optional(conn)
    .await
}

/// Testable core of `sharedActor` (research.md §9).
///
/// **Unauthenticated** — ADR-071. Do not add `authenticated_user(ctx)?` to the
/// resolver that calls this; the session requirement was removed deliberately,
/// on the same terms ADR-070 set for `sharedCollection`. There is no
/// world-membership check either, which is the point of a share link.
///
/// `caller` is used for one thing: rate limiting, before the lookup. An
/// unguessable code is unguessable only while the number of guesses is bounded,
/// and once no account is needed, nothing else bounds them.
///
/// Blocked entirely for a moderated actor, so a share can never become a
/// moderation bypass.
///
/// Returns a world-identity-scrubbed projection.
pub async fn shared_actor_impl(
    state: &AppState,
    caller: &str,
    share_code: String,
) -> GraphQLResult<SharedActorPreview> {
    // ADR-071 (and FR-009c's reasoning): before the lookup, never after.
    if !rate_limit::allow_request(caller) {
        return Err(Error::new(rate_limit::rate_limited_message()));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let share = load_active_share(&mut conn, &share_code)
        .await
        .map_err(Error::new)?;
    let actor = actor_by_id(&mut conn, share.actor_id)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Error::new(UNAVAILABLE))?;
    let system_data = system_data_of(&mut conn, actor.id)
        .await
        .map_err(|e| Error::new(format!("Failed to load actor system data: {e}")))?;
    drop(conn);

    // Spec 015: a share link must not become a moderation bypass — a
    // disabled actor's real content must never leak through this path.
    if crate::moderation::effective_status(state, "world_actor", actor.id)
        .await?
        .is_some()
    {
        return Err(Error::new(UNAVAILABLE));
    }

    Ok(SharedActorPreview {
        label: actor.label,
        actor_type: actor.actor_type,
        is_npc: actor.is_npc,
        game_system_id: actor.game_system_id,
        system_data: system_data.map(GraphQLActorSystemData::from),
    })
}

/// Testable core of `ActorShareMutation::create_actor_share_link`.
/// Requires effective `Owner` on the actor, including the DM's implicit
/// access (FR-023).
/// Testable core of `actorShareLink` — the active share for a actor the
/// caller owns, or null.
///
/// # Why it exists
///
/// ADR-071's second half. The revoke mutation shipped without a read path, so
/// revoking only worked inside the browser session that minted the link: the
/// code was shown once, and closing the tab removed the owner's ability to
/// recall it permanently. Spec 026 recorded that defect against all three
/// singleton shares and held it under FR-009e; collections answered it with
/// `collectionShareLink` and this is the same answer.
///
/// It matters more now the read is anonymous, not less: a link that reaches the
/// public and cannot be recalled by its owner is exactly what ADR-049's
/// ownership model exists to prevent.
///
/// # Why this is not the enumeration FR-020 forbids
///
/// It is scoped to one actor the caller already has Owner-level authority
/// over — the same authority needed to mint the link in the first place. It
/// reaches nothing by world, by user, or in aggregate, so nothing becomes
/// discoverable that was not already.
pub async fn actor_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<Option<ActorShare>> {
    // The authority to see a link is the authority to have made one.
    let level = effective_actor_permission(state, user_id, is_admin, actor_id).await?;
    if level.rank() < ActorPermissionLevel::Owner.rank() {
        return Err(Error::new(
            "Only an Owner-level member may see this actor's share link",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    sqlx::query_as!(
        ActorShare,
        "SELECT id, actor_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_actor_shares
         WHERE actor_id = $1 AND revoked = false
         ORDER BY created_at DESC
         LIMIT 1",
        actor_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to load the share link: {e}")))
}

pub async fn create_actor_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    attestation: &crate::publishing::AttestationInput,
) -> GraphQLResult<ActorShare> {
    // Spec 040 FR-026: an instance with no contact for copyright notices
    // publishes nothing beyond a world. Asked first, before ownership, so a
    // misconfigured instance answers the same sentence to every caller
    // instead of leaking which of them owns what — and asked here, in the
    // impl, so a caller that bypasses the page is refused too (spec 039
    // FR-011, FR-014). Reading an existing share is deliberately not gated.
    crate::readiness::may_publish_beyond_world(state)
        .await
        .map_err(Error::new)?;

    let level = effective_actor_permission(state, user_id, is_admin, actor_id).await?;
    if level.rank() < ActorPermissionLevel::Owner.rank() {
        return Err(Error::new(
            "Only an Owner-level member may share this actor",
        ));
    }
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    // Spec 039 FR-011/FR-014. Last of the refusals: its message tells the
    // caller to reload, which is only useful advice once everything else about
    // the request is in order. The gate writes nothing — what it returns is
    // written below, in the transaction that mints the code.
    let pending = crate::publishing::require_attestation(
        state,
        user_id,
        crate::attestation::PublishableKind::Actor,
        actor_id,
        // The world the actor came from, so a notice handler can see where it
        // was published from. Read inside the transaction below rather than
        // here, to keep this to one round trip.
        None,
        attestation,
    )
    .await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // One transaction: no interleaving leaves a share link without its
    // attestation, or an attestation for a share that failed (FR-011).
    let created: Result<ActorShare, sqlx::Error> = async {
        let mut tx = conn.begin().await?;
        let share = sqlx::query_as!(
            ActorShare,
            "INSERT INTO world_actor_shares (id, actor_id, share_code, created_by)
             VALUES ($1, $2, $3, $4)
             RETURNING id, actor_id, share_code, created_by, revoked, created_at, updated_at",
            Uuid::now_v7(),
            actor_id,
            generate_link_code(),
            user_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_one(&mut *tx)
        .await?;

        crate::attestation::record(
            &mut tx,
            &crate::attestation::PendingAttestation {
                world_id: Some(world_id),
                ..pending
            },
            share.id,
        )
        .await?;
        tx.commit().await?;
        Ok(share)
    }
    .await;
    created.map_err(|e| Error::new(format!("Failed to create share link: {e}")))
}

/// Testable core of `ActorShareMutation::revoke_actor_share_link`. Allowed
/// for the link's own creator OR the DM of the actor's world (FR-029).
pub async fn revoke_actor_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    share_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let share = sqlx::query_as!(
        ActorShare,
        "SELECT id, actor_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_actor_shares WHERE id = $1 LIMIT 1",
        share_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load share link"))?
    .ok_or_else(|| Error::new("Share link not found"))?;

    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        share.actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load actor"))?;
    drop(conn);

    let is_creator = share.created_by == user_id;
    let is_dm = is_dm_of_world(state, user_id, is_admin, world_id).await?;
    if !is_creator && !is_dm {
        return Err(Error::new(
            "Only the link's creator or the world's DM may revoke it",
        ));
    }
    refuse_world_if_paused(state, world_id).await?;

    sqlx::query!(
        "UPDATE world_actor_shares SET revoked = true, updated_at = $2 WHERE id = $1",
        share_id,
        Utc::now().naive_utc(),
    )
    .execute(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to revoke share link"))?;

    Ok(true)
}

/// Testable core of `ActorShareMutation::copy_shared_actor_to_world`.
/// Re-verifies both the share link's validity and the caller's DM-level
/// access on the destination world server-side — never trusts a prior
/// `myDmWorlds` read (FR-025/026/027/030).
pub async fn copy_shared_actor_to_world_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CopySharedActorInput,
) -> GraphQLResult<WorldActor> {
    let destination_world_id = input.destination_world_id;

    if !is_dm_of_world(state, user_id, is_admin, destination_world_id).await? {
        return Err(Error::new(
            "You must hold DM-level access on the destination world to copy an actor into it",
        ));
    }
    refuse_world_if_paused(state, destination_world_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    copy_in_transaction(&mut conn, &input.share_code, destination_world_id, user_id)
        .await
        .map_err(Error::new)
}

/// The copy itself, in one transaction (dropped without commit on any error).
async fn copy_in_transaction(
    conn: &mut sqlx::PgConnection,
    share_code: &str,
    destination_world_id: Uuid,
    user_id: Uuid,
) -> Result<WorldActor, String> {
    let mut tx = conn.begin().await.map_err(|e| e.to_string())?;
    let share = load_active_share(&mut tx, share_code).await?;

    let source = actor_by_id(&mut tx, share.actor_id)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| UNAVAILABLE.to_string())?;

    let destination_scene_id = sqlx::query_scalar!(
        "SELECT scene_id FROM scenes WHERE world_id = $1 ORDER BY created_at ASC LIMIT 1",
        destination_world_id
    )
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten()
    .ok_or_else(|| "Destination world has no scenes".to_string())?;

    let created = sqlx::query_as!(
        WorldActor,
        r#"INSERT INTO world_actors
               (origin, world_id, scene_id, actor_type, game_system_id, label, created_by,
                owned_by, is_public, is_npc, description, visible_to_players, is_unique)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $7, false, $8, $9, $10, $11)
           RETURNING id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                     owned_by, is_public, is_npc, created_at, updated_at, description,
                     available_for_claim, is_unique, visible_to_players, art_locked,
                     origin AS "origin: ContentOrigin""#,
        // Spec 048 FR-033a: a copy carries where its source came from.
        source.origin as ContentOrigin,
        destination_world_id,
        destination_scene_id,
        source.actor_type,
        source.game_system_id,
        source.label,
        user_id,
        source.is_npc,
        source.description,
        // A copy is exactly as visible as what it was copied from.
        source.visible_to_players,
        // A copied Boblin is still Boblin: its tokens still place linked.
        source.is_unique,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| format!("Failed to create copied actor: {e}"))?;

    if let Some(system_data) = system_data_of(&mut tx, source.id)
        .await
        .map_err(|e| format!("Failed to load source actor system data: {e}"))?
    {
        sqlx::query!(
            "INSERT INTO world_actor_system_data
                 (id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                  trait_data, spell_data, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)",
            Uuid::now_v7(),
            created.id,
            system_data.game_system_id,
            system_data.ability_data,
            system_data.resource_data,
            system_data.proficiency_data,
            system_data.trait_data,
            system_data.spell_data,
            user_id,
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("Failed to clone actor system data: {e}"))?;
    }

    crate::picture_references::copy::sheet(
        &mut tx,
        crate::picture_references::copy::Copying {
            by: user_id,
            destination_world_id,
            rescue: false,
        },
        source.id,
        created.id,
    )
    .await
    .map_err(|e| format!("Failed to copy the actor's reference sheet: {e}"))?;

    crate::actor_affiliations::copy_pg(&mut tx, user_id, source.id, created.id)
        .await
        .map_err(|e| format!("Failed to copy the actor's home town and faction: {e}"))?;

    // ADR-079: so a takedown of the source reaches this copy.
    crate::moderation::reach::record_adoption(
        &mut tx,
        "world_actor",
        source.id,
        created.id,
        destination_world_id,
        user_id,
    )
    .await
    .map_err(|e| format!("Failed to record the copy: {e}"))?;

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(created)
}

#[derive(Default)]
pub struct ActorShareQuery;

#[async_graphql::Object]
impl ActorShareQuery {
    /// ADR-071: the active share link for a actor the caller owns, or null.
    /// **Authenticated**, and scoped to one actor the caller already has
    /// authority over — see `actor_share_link_impl` for why this is not
    /// enumeration.
    async fn actor_share_link(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLActorShareLink>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        Ok(
            actor_share_link_impl(state, auth_user.user_id, auth_user.is_admin, actor_id)
                .await?
                .map(Into::into),
        )
    }

    /// **Deliberately unauthenticated** — ADR-071. Do not add
    /// `authenticated_user(ctx)?` here; it was removed on purpose, and all four
    /// share reads now agree. The caller is identified only to rate-limit them.
    async fn shared_actor(
        &self,
        ctx: &Context<'_>,
        share_code: String,
    ) -> GraphQLResult<SharedActorPreview> {
        let state = app_state(ctx)?;
        shared_actor_impl(state, &caller_id(ctx), share_code).await
    }
}

#[derive(Default)]
pub struct ActorShareMutation;

#[async_graphql::Object]
impl ActorShareMutation {
    /// Spec 039 FR-001/FR-002: `attestation` is **non-null**. Until this
    /// argument existed, this path published a character sheet — readable
    /// without an account since ADR-071 — having asked the person nothing.
    async fn create_actor_share_link(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        attestation: crate::publishing::AttestationInput,
    ) -> GraphQLResult<GraphQLActorShareLink> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        create_actor_share_link_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            actor_id,
            &attestation,
        )
        .await
        .map(GraphQLActorShareLink::from)
    }

    async fn revoke_actor_share_link(
        &self,
        ctx: &Context<'_>,
        share_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        revoke_actor_share_link_impl(state, auth_user.user_id, auth_user.is_admin, share_id).await
    }

    async fn copy_shared_actor_to_world(
        &self,
        ctx: &Context<'_>,
        input: CopySharedActorInput,
    ) -> GraphQLResult<GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        copy_shared_actor_to_world_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLWorldActor::from)
    }
}

#[cfg(test)]
#[path = "mutations_actor_shares_tests.rs"]
mod tests;
