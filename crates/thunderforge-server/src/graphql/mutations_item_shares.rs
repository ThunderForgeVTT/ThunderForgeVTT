//! Spec 013: item sharing and cross-world copy (`createItemShareLink`,
//! `revokeItemShareLink`, `sharedItem`, `copySharedItemToWorld`). Direct
//! structural mirror of `mutations_actor_shares.rs` (research.md §5). See
//! contracts/item-share.md. Reuses the existing `myDmWorlds` query
//! (`queries/user.rs`) as-is — already world-type-agnostic.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use chrono::Utc;
use sqlx::Connection as _;
use uuid::Uuid;

use crate::auth::item_permissions::effective_item_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::anonymous::caller_id;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::share_codes::generate_link_code;
use crate::graphql::share_rate_limit as rate_limit;
use crate::graphql::types::{
    ActorPermissionLevel, GraphQLItem, GraphQLItemEffect, GraphQLItemShareLink, SharedItemPreview,
};
use crate::graphql::{app_state, authenticated_user};
use crate::models::{ItemEffect, ItemShare, WorldItem};
use crate::play_pause::gate::refuse_world_if_paused;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct CopySharedItemInput {
    pub share_code: String,
    pub destination_world_id: Uuid,
}

/// The one sentence every failed lookup in this module produces.
///
/// ADR-071: an unknown code, a revoked share, a deleted item and a moderated
/// one must be indistinguishable to an outsider, because distinguishing them is
/// a probe — and that matters more now the caller need not have an account. A
/// constant rather than four string literals so they cannot drift apart later,
/// which is exactly how this kind of leak is usually introduced.
pub const UNAVAILABLE: &str = "This share link is no longer available";

async fn load_active_share(
    conn: &mut sqlx::PgConnection,
    share_code: &str,
) -> Result<ItemShare, String> {
    let share = sqlx::query_as!(
        ItemShare,
        "SELECT id, item_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_item_shares WHERE share_code = $1 AND revoked = false LIMIT 1",
        share_code
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| UNAVAILABLE.to_string())?;
    // Spec 039 FR-038: a disabled owner's links resolve as dead. Fails closed.
    if crate::moderation::standing::is_disabled(conn, share.created_by)
        .await
        .unwrap_or(true)
    {
        return Err(UNAVAILABLE.to_string());
    }
    Ok(share)
}

/// One item's row, by id.
async fn load_item(conn: &mut sqlx::PgConnection, item_id: Uuid) -> Result<WorldItem, sqlx::Error> {
    sqlx::query_as!(
        WorldItem,
        r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                  updated_at, reach, range_normal, range_long, needs_line_of_sight,
                  action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  properties AS "properties: Vec<Option<String>>",
                  origin AS "origin: ContentOrigin", weight
           FROM world_items WHERE id = $1 LIMIT 1"#,
        item_id
    )
    .fetch_one(conn)
    .await
}

/// One item's effects, in display order.
async fn load_effects(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
) -> Result<Vec<ItemEffect>, sqlx::Error> {
    sqlx::query_as!(
        ItemEffect,
        "SELECT id, item_id, effect_type, formula, target, trigger_kind, sort_order,
                created_at, updated_at
         FROM world_item_effects WHERE item_id = $1 ORDER BY sort_order ASC",
        item_id
    )
    .fetch_all(conn)
    .await
}

/// Testable core of `sharedItem` (FR-033).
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
/// Blocked entirely for a moderated item, so a share can never become a
/// moderation bypass.
pub async fn shared_item_impl(
    state: &AppState,
    caller: &str,
    share_code: String,
) -> GraphQLResult<SharedItemPreview> {
    // ADR-071 (and FR-009c's reasoning): before the lookup, never after.
    if !rate_limit::allow_request(caller) {
        return Err(Error::new(rate_limit::rate_limited_message()));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let (item, effects) = async {
        let share = load_active_share(&mut conn, &share_code).await?;
        let item = load_item(&mut conn, share.item_id)
            .await
            .map_err(|_| UNAVAILABLE.to_string())?;
        let effects = load_effects(&mut conn, item.id)
            .await
            .map_err(|e| format!("Failed to load item effects: {e}"))?;
        Ok::<_, String>((item, effects))
    }
    .await
    .map_err(Error::new)?;

    // Spec 015: a share link must not become a moderation bypass — a
    // disabled item's real content must never leak through this path.
    // On the connection already held (spec 109 T043).
    if crate::moderation::effective_status_pg(&mut conn, "world_item", item.id)
        .await
        .map_err(|_| Error::new("Failed to load moderation status"))?
        .is_some()
    {
        return Err(Error::new(UNAVAILABLE));
    }

    Ok(SharedItemPreview {
        name: item.name,
        description: item.description,
        icon_asset_id: item.icon_asset_id,
        effects: effects.into_iter().map(GraphQLItemEffect::from).collect(),
    })
}

/// Testable core of `ItemShareMutation::create_item_share_link`. Requires
/// effective Owner on the item (FR-022).
/// Testable core of `itemShareLink` — the active share for a item the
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
/// It is scoped to one item the caller already has Owner-level authority
/// over — the same authority needed to mint the link in the first place. It
/// reaches nothing by world, by user, or in aggregate, so nothing becomes
/// discoverable that was not already.
pub async fn item_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    item_id: Uuid,
) -> GraphQLResult<Option<ItemShare>> {
    // The authority to see a link is the authority to have made one.
    let level = effective_item_permission(state, user_id, is_admin, item_id).await?;
    if level.rank() < ActorPermissionLevel::Owner.rank() {
        return Err(Error::new(
            "Only an Owner-level member may see this item's share link",
        ));
    }

    sqlx::query_as!(
        ItemShare,
        "SELECT id, item_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_item_shares WHERE item_id = $1 AND revoked = false
         ORDER BY created_at DESC LIMIT 1",
        item_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|e| Error::new(format!("Failed to load the share link: {e}")))
}

pub async fn create_item_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    item_id: Uuid,
    attestation: &crate::publishing::AttestationInput,
) -> GraphQLResult<ItemShare> {
    // Spec 048 FR-036: a piece the world has not adopted is not shared. Asked
    // before the readiness gate, because it answers only its bringer and
    // whoever manages the world's content, who can already see it.
    crate::staged_content::guard::refuse_share(state, user_id, item_id).await?;
    // Spec 040 FR-026: an instance with no contact for copyright notices
    // publishes nothing beyond a world. Asked first, before permission, so a
    // misconfigured instance answers the same sentence to every caller
    // instead of leaking which of them owns what — and asked here, in the
    // impl, so a caller that bypasses the page is refused too (spec 039
    // FR-011, FR-014). Reading an existing share is deliberately not gated.
    crate::readiness::may_publish_beyond_world(state)
        .await
        .map_err(Error::new)?;

    let level = effective_item_permission(state, user_id, is_admin, item_id).await?;
    if level.rank() < ActorPermissionLevel::Owner.rank() {
        return Err(Error::new("Only an Owner-level member may share this item"));
    }
    refuse_content_if_paused(state, PausableContent::Item(item_id)).await?;

    // Spec 039 FR-011/FR-014. Last of the refusals: its message tells the
    // caller to reload, which is only useful once everything else about the
    // request is in order. The gate writes nothing.
    let pending = crate::publishing::require_attestation(
        state,
        user_id,
        crate::attestation::PublishableKind::Item,
        item_id,
        // Filled in from the item's own row inside the transaction below, so
        // this stays one round trip.
        None,
        attestation,
    )
    .await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // One transaction: no interleaving leaves a share link without its
    // attestation, or an attestation for a share that failed (FR-011).
    async {
        let mut tx = conn.begin().await?;
        let share = sqlx::query_as!(
            ItemShare,
            "INSERT INTO world_item_shares (id, item_id, share_code, created_by)
             VALUES ($1, $2, $3, $4)
             RETURNING id, item_id, share_code, created_by, revoked, created_at, updated_at",
            Uuid::now_v7(),
            item_id,
            generate_link_code(),
            user_id,
        )
        .fetch_one(&mut *tx)
        .await?;

        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
            item_id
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
        Ok::<_, sqlx::Error>(share)
    }
    .await
    .map_err(|e| Error::new(format!("Failed to create share link: {e}")))
}

/// Testable core of `ItemShareMutation::revoke_item_share_link`. Allowed
/// for the link's own creator OR the DM of the item's world (FR-027).
pub async fn revoke_item_share_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    share_id: Uuid,
) -> GraphQLResult<bool> {
    let share = sqlx::query_as!(
        ItemShare,
        "SELECT id, item_id, share_code, created_by, revoked, created_at, updated_at
         FROM world_item_shares WHERE id = $1 LIMIT 1",
        share_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load share link"))?
    .ok_or_else(|| Error::new("Share link not found"))?;

    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
        share.item_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load item"))?;

    let is_creator = share.created_by == user_id;
    let is_dm = is_dm_of_world(state, user_id, is_admin, world_id).await?;
    if !is_creator && !is_dm {
        return Err(Error::new(
            "Only the link's creator or the world's DM may revoke it",
        ));
    }
    refuse_world_if_paused(state, world_id).await?;

    sqlx::query!(
        "UPDATE world_item_shares SET revoked = true, updated_at = $2 WHERE id = $1",
        share_id,
        Utc::now().naive_utc(),
    )
    .execute(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to revoke share link"))?;

    Ok(true)
}

/// Testable core of `ItemShareMutation::copy_shared_item_to_world`.
/// Re-verifies both the share link's validity and the caller's DM-level
/// access on the destination world server-side (FR-024/025/026).
pub async fn copy_shared_item_to_world_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CopySharedItemInput,
) -> GraphQLResult<(WorldItem, Vec<ItemEffect>)> {
    let destination_world_id = input.destination_world_id;

    if !is_dm_of_world(state, user_id, is_admin, destination_world_id).await? {
        return Err(Error::new(
            "You must hold DM-level access on the destination world to copy an item into it",
        ));
    }
    refuse_world_if_paused(state, destination_world_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let share_code = input.share_code.clone();
    async {
        let mut tx = conn.begin().await.map_err(|e| e.to_string())?;
        let share = load_active_share(&mut tx, &share_code).await?;

        let source = load_item(&mut tx, share.item_id)
            .await
            .map_err(|_| UNAVAILABLE.to_string())?;

        let created = sqlx::query_scalar!(
            "INSERT INTO world_items
                 (weight, origin, world_id, name, description, icon_asset_id, created_by)
             VALUES ($1, $2, $3, $4, $5, NULL, $6)
             RETURNING id",
            source.weight,
            // Spec 048 FR-033a: a copy carries where its source came from.
            source.origin as ContentOrigin,
            destination_world_id,
            source.name,
            source.description,
            user_id,
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| format!("Failed to create copied item: {e}"))?;
        // Spec 046: what it is as an attack. A shared item arrives alone,
        // so a multiattack's parts have nothing to point at here.
        crate::combat::attack_fields::AttackFields::from(&source)
            .in_destination(&std::collections::HashMap::new())
            .write_to_item_pg(&mut tx, created)
            .await
            .map_err(|e| format!("Failed to copy what the item is as an attack: {e}"))?;
        let created = load_item(&mut tx, created)
            .await
            .map_err(|e| format!("Failed to read the copied item: {e}"))?;

        let source_effects = load_effects(&mut tx, source.id)
            .await
            .map_err(|e| format!("Failed to load source item effects: {e}"))?;

        let mut copied_effects = Vec::with_capacity(source_effects.len());
        for effect in &source_effects {
            let inserted = sqlx::query_as!(
                ItemEffect,
                "INSERT INTO world_item_effects
                     (item_id, effect_type, formula, target, trigger_kind, sort_order)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 RETURNING id, item_id, effect_type, formula, target, trigger_kind,
                           sort_order, created_at, updated_at",
                created.id,
                effect.effect_type,
                effect.formula,
                effect.target,
                effect.trigger_kind,
                effect.sort_order,
            )
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| format!("Failed to clone item effect: {e}"))?;
            copied_effects.push(inserted);
        }

        // ADR-079: so a takedown of the source reaches this copy.
        crate::moderation::reach::record_adoption(
            &mut tx,
            "world_item",
            source.id,
            created.id,
            destination_world_id,
            user_id,
        )
        .await
        .map_err(|e| format!("Failed to record the copy: {e}"))?;

        tx.commit().await.map_err(|e| e.to_string())?;
        Ok::<_, String>((created, copied_effects))
    }
    .await
    .map_err(Error::new)
}

#[derive(Default)]
pub struct ItemShareQuery;

#[async_graphql::Object]
impl ItemShareQuery {
    /// ADR-071: the active share link for a item the caller owns, or null.
    /// **Authenticated**, and scoped to one item the caller already has
    /// authority over — see `item_share_link_impl` for why this is not
    /// enumeration.
    async fn item_share_link(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
    ) -> GraphQLResult<Option<GraphQLItemShareLink>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        Ok(
            item_share_link_impl(state, auth_user.user_id, auth_user.is_admin, item_id)
                .await?
                .map(Into::into),
        )
    }

    /// **Deliberately unauthenticated** — ADR-071. Do not add
    /// `authenticated_user(ctx)?` here; it was removed on purpose, and all four
    /// share reads now agree. The caller is identified only to rate-limit them.
    async fn shared_item(
        &self,
        ctx: &Context<'_>,
        share_code: String,
    ) -> GraphQLResult<SharedItemPreview> {
        let state = app_state(ctx)?;
        shared_item_impl(state, &caller_id(ctx), share_code).await
    }
}

#[derive(Default)]
pub struct ItemShareMutation;

#[async_graphql::Object]
impl ItemShareMutation {
    /// Spec 039 FR-001/FR-002: `attestation` is **non-null**.
    async fn create_item_share_link(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
        attestation: crate::publishing::AttestationInput,
    ) -> GraphQLResult<GraphQLItemShareLink> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        crate::staged_content::report::on_refusal(
            ctx,
            state,
            auth_user.user_id,
            "createItemShareLink",
            create_item_share_link_impl(
                state,
                auth_user.user_id,
                auth_user.is_admin,
                item_id,
                &attestation,
            )
            .await,
        )
        .await
        .map(GraphQLItemShareLink::from)
    }

    async fn revoke_item_share_link(
        &self,
        ctx: &Context<'_>,
        share_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        revoke_item_share_link_impl(state, auth_user.user_id, auth_user.is_admin, share_id).await
    }

    async fn copy_shared_item_to_world(
        &self,
        ctx: &Context<'_>,
        input: CopySharedItemInput,
    ) -> GraphQLResult<GraphQLItem> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let (row, effects) =
            copy_shared_item_to_world_impl(state, auth_user.user_id, auth_user.is_admin, input)
                .await?;
        let my_permission_level =
            effective_item_permission(state, auth_user.user_id, auth_user.is_admin, row.id).await?;
        Ok(GraphQLItem::from_row(row, effects, my_permission_level))
    }
}

#[cfg(test)]
#[path = "mutations_item_shares_tests.rs"]
mod tests;
