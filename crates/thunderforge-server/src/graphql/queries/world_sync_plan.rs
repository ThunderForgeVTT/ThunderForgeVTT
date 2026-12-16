//! Spec 028 (T022, T033, T034): the `worldSyncPlan` query.
//!
//! See `specs/028-client-world-cache/contracts/graphql-delta-sync.md`. A
//! client sends what it believes it holds for one world; the server answers
//! with what to fetch and what to discard, and says nothing at all about
//! items whose copy is already current — that silence is the whole point,
//! and is what makes reopening an unchanged world nearly free.
//!
//! # Why the plan is computed *from* authorized items
//!
//! The decision worth understanding here is the shape of the code, not the
//! queries. We build a map of what **this caller may see**, and only then
//! hand it to [`thunderforge_cache_core::delta::compute_plan`]. Nothing is
//! filtered afterwards.
//!
//! That ordering is the security property. `compute_plan` is a pure function
//! over the map it is given, so it structurally cannot offer content that
//! never entered the map — there is no "and then remove the forbidden ones"
//! step to forget, and no future edit to that function can reintroduce one.
//! An item the caller may not see therefore cannot appear in `fetch` at all.
//!
//! It also means revocation needs no separate channel. A held item the caller
//! has lost access to is simply missing from the authorized map, and falls
//! into the same `evict` branch as one that was deleted — byte-identical
//! entries, by design (FR-015). The client cannot tell "you may not see this"
//! from "this no longer exists", so it learns nothing (FR-014, FR-047), and
//! cache correctness and permission revocation come out of one mechanism
//! instead of two that can disagree.
//!
//! (This note used to record a disagreement with the contract doc, which
//! listed "client claims an item it may not see" as *omitted from both
//! lists* while `compute_plan` resolved it as "evicted, identically to a
//! deleted item". The contract has since been corrected to match, so there
//! is nothing left to reconcile — kept only because the reasoning is worth
//! having: an unauthorized item and a deleted one must be byte-identical in
//! the response, or the difference between them tells the caller something
//! about content they may not see.)
//!
//! # Authorization is redone on every call
//!
//! Nothing about the caller's rights is cached between calls (T033). Every
//! invocation re-runs `require_world_member` and re-derives DM-ness, because
//! the client's manifest is a claim of *possession*, never of *entitlement* —
//! a stale authorization here would keep serving a removed member for as long
//! as the cache lived.

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, Result as GraphQLResult, SimpleObject,
};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap, HashSet};
use thunderforge_cache_core::delta::{CurrentItem, SyncPlan, compute_plan};
use thunderforge_cache_core::manifest::CANONICAL_VERSION;
use thunderforge_cache_core::{Fingerprint, HeldItem, ItemId};
use uuid::Uuid;

use crate::auth::world_membership::WorldMembershipError;
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::{GateError, refuse_if_paused_pg};
use crate::state::AppState;
use crate::world::twins::{readable_levels, require_world_member};

/// Upper bound on a single manifest, per the contract's "`held` exceeds a
/// sane bound → rejected; clients must page".
///
/// Sized well above any plausible real world (a world is scenes plus canvas
/// images, not documents), so hitting it means either a bug or an attempt to
/// make the server hold an unbounded client-supplied allocation. Rejecting is
/// safe: a client that legitimately grows past this can page, and the
/// worst case of paging is a slower cold start.
pub const MAX_HELD_ITEMS: usize = 5_000;

/// The message a non-member sees. Deliberately identical to the one
/// `uploadCanvasImage` / `canvasImageAssetsForScene` produce, and identical
/// whether the world exists or not: `require_world_member` cannot distinguish
/// "no membership row" from "no such world", so neither can the caller.
const NOT_A_MEMBER: &str = "user is not a member of this world";

/// One item the client claims to hold.
///
/// Named `HeldItemInput` on the wire to match the contract; the `GraphQL`
/// prefix on the Rust type follows this module's neighbours instead.
#[derive(InputObject, Debug, Clone)]
#[graphql(name = "HeldItemInput")]
pub struct GraphQLHeldItemInput {
    /// `"scene:<uuid>"` or `"asset:<uuid>"`.
    pub id: String,
    /// Lowercase hex SHA-256 the client believes it holds.
    pub fingerprint: String,
}

#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
#[graphql(name = "PlanItem")]
pub struct GraphQLPlanItem {
    pub id: String,
    pub fingerprint: String,
    pub byte_size: i32,
    /// Whether any peer is *reachable* for this world right now (FR-044) —
    /// not whether any peer holds this item.
    ///
    /// The distinction is deliberate (T087). The server does not track which
    /// bytes each client caches and must not start: nothing in the spec asks
    /// for it, and a standing map of who-has-what would be a real privacy
    /// cost paid for an advisory hint. So this is `true` when at least one
    /// other live session is registered for the world, and `false` otherwise.
    /// Its usefulness is letting a client skip peer attempts entirely when it
    /// is alone at the table, which is the common case.
    ///
    /// Advisory either way: a client must behave identically whether it is
    /// true, false, or ignored, because peer transfer is a strict
    /// optimization with a mandatory server fallback (FR-048). That asymmetry
    /// is why reachability is the safe thing to report — a `false` can only
    /// cost a server fetch the client was going to be able to make anyway,
    /// whereas a wrong `true` costs a stall before the same fallback.
    pub peer_available: bool,
}

#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
#[graphql(name = "SyncPlan")]
pub struct GraphQLSyncPlan {
    pub fetch: Vec<GraphQLPlanItem>,
    pub evict: Vec<String>,
    /// Server's view of the caller's budget ceiling, bytes. Advisory, and
    /// currently always null: the client measures its own storage quota
    /// (R8), and the server has no better number to offer. Present in the
    /// schema so supplying one later is not a breaking change.
    pub budget_hint: Option<i32>,
    /// A mismatch invalidates every scene-state fingerprint the client
    /// holds, because the bytes those hashes were taken over are no longer
    /// produced the same way.
    pub canonical_version: i32,
}

/// Why a manifest could not be accepted.
///
/// Malformed input is rejected rather than skipped. Silently dropping an
/// unparseable entry would present as an item that never syncs and never
/// errors — the failure mode hardest to notice and hardest to diagnose.
#[derive(Debug, thiserror::Error)]
pub enum WorldSyncPlanError {
    #[error("{NOT_A_MEMBER}")]
    Forbidden,
    #[error("manifest exceeds the maximum of {max} held items (got {actual}); page the request")]
    TooManyHeldItems { max: usize, actual: usize },
    #[error("malformed held item id: {0}")]
    MalformedItemId(String),
    #[error("malformed fingerprint for {id}: {reason}")]
    MalformedFingerprint { id: String, reason: String },
    #[error("database error: {0}")]
    Database(String),
    /// Spec 051: the world's play is paused, or whether it is could not be
    /// read. Carries the gate's own error so its code reaches the client.
    #[error("play in this world is paused, or could not be confirmed open")]
    Paused(GateError),
}

/// Mirrors `mutations_assets::to_graphql_error`: async-graphql's blanket
/// `From<T: Display>` means a second `From` impl would conflict (E0119), so
/// the `FORBIDDEN` extension is attached at the call site instead.
pub fn to_graphql_error(e: WorldSyncPlanError) -> Error {
    if let WorldSyncPlanError::Paused(refusal) = e {
        return refusal.into();
    }
    let msg = e.to_string();
    if matches!(e, WorldSyncPlanError::Forbidden) {
        Error::new(msg).extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
    } else {
        Error::new(msg)
    }
}

/// Parse the wire manifest into the shared type, rejecting anything
/// malformed.
///
/// Kept separate from the DB work so the bound and the parsing are enforced
/// before a connection is taken out of the pool — a caller sending garbage
/// should not cost a connection.
fn parse_held(held: Vec<GraphQLHeldItemInput>) -> Result<Vec<HeldItem>, WorldSyncPlanError> {
    if held.len() > MAX_HELD_ITEMS {
        return Err(WorldSyncPlanError::TooManyHeldItems {
            max: MAX_HELD_ITEMS,
            actual: held.len(),
        });
    }

    held.into_iter()
        .map(|h| {
            let id = ItemId::from_wire(&h.id)
                .ok_or_else(|| WorldSyncPlanError::MalformedItemId(h.id.clone()))?;
            let fingerprint = Fingerprint::from_hex(&h.fingerprint).map_err(|e| {
                WorldSyncPlanError::MalformedFingerprint {
                    id: h.id.clone(),
                    reason: e.to_string(),
                }
            })?;
            Ok(HeldItem { id, fingerprint })
        })
        .collect()
}

/// Everything in `world_id` that `user_id` is permitted to see, as
/// fingerprints.
///
/// Runs on one connection and does the whole authorization chain itself
/// rather than calling the async `is_dm_of_world`: the role that decides
/// DM-ness is already in hand from `require_world_member`, so re-deriving it
/// would take a second query to answer a question already answered.
async fn authorized_current(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> Result<BTreeMap<ItemId, CurrentItem>, WorldSyncPlanError> {
    // (T033) Re-authorized here, on every call, from the database — never
    // from anything the client sent.
    let role = require_world_member(conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => WorldSyncPlanError::Forbidden,
            WorldMembershipError::Database(msg) => WorldSyncPlanError::Database(msg),
        })?;
    // Spec 051: a plan is the first thing a table asks on its way into play.
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(WorldSyncPlanError::Paused)?;
    let is_dm = thunderforge_authz::Actor {
        role: thunderforge_authz::Role::from_stored(&role),
        is_site_admin: is_admin,
    }
    .runs_the_world();

    // Per-object visibility (T034, ADR-050), via the rule stated in
    // `auth::scene_visibility` — the same module the byte route now asks, so
    // a plan and a direct `GET /canvas-assets/{id}` cannot disagree about
    // which assets a player may have. Building the visible-scene set first
    // and deriving everything else from it keeps this query's answer
    // consistent with what the ordinary scene queries would return.
    let visible_scenes: Vec<Uuid> = visible_scene_ids(state, conn, is_dm, world_id).await?;
    let visible_scene_set: HashSet<Uuid> = visible_scenes.iter().copied().collect();

    let mut current: BTreeMap<ItemId, CurrentItem> = BTreeMap::new();

    // Scene states. A scene with no fingerprint row yet — never mutated
    // since the feature shipped, or awaiting backfill — enters the map with
    // `None`, which `compute_plan` treats as "must fetch". Omitting it
    // instead would read as "your copy is current", which is the one answer
    // that is never safe to guess.
    let fingerprints = sqlx::query!(
        "SELECT scene_id, content_hash, canonical_version FROM scene_state_fingerprints
         WHERE scene_id = ANY($1)",
        &visible_scenes
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?;
    let by_scene: BTreeMap<Uuid, (String, i32)> = fingerprints
        .into_iter()
        .map(|row| (row.scene_id, (row.content_hash, row.canonical_version)))
        .collect();

    for scene_id in &visible_scenes {
        let fingerprint = by_scene.get(scene_id).and_then(|(hash, version)| {
            // A hash taken under a superseded canonical form is not
            // comparable to one the client would compute today, so it is
            // treated as unknown rather than as a mismatch. Both lead to a
            // fetch; only "unknown" also stops us from asserting a wrong
            // fingerprint to the client.
            if *version != CANONICAL_VERSION as i32 {
                return None;
            }
            Fingerprint::from_hex(hash).ok()
        });
        current.insert(
            ItemId::SceneState(*scene_id),
            CurrentItem {
                fingerprint,
                // Scene state is not a byte transfer — it arrives through the
                // ordinary GraphQL/subscription path, not `GET
                // /canvas-assets/{id}` — so there is no size to report and
                // no budget to charge it against.
                byte_size: 0,
            },
        );
    }

    // Canvas image assets. Scoped to the world, then narrowed to what the
    // caller may see: an asset attached to a scene the caller cannot see is
    // dropped here, before `compute_plan`, so it can appear in neither list.
    // A world-scoped asset (`scene_id IS NULL`) belongs to no scene and is
    // visible to any member.
    let assets = sqlx::query!(
        "SELECT asset_id, scene_id, content_hash, byte_size FROM canvas_image_assets
         WHERE world_id = $1",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?;

    // Scene levels: the background of a floor the caller may not read is
    // dropped too, by the rule the asset route itself asks.
    let withheld = withheld_backgrounds(conn, user_id, is_dm, &visible_scenes)
        .await
        .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?;

    for asset in assets {
        if let Some(scene_id) = asset.scene_id
            && !visible_scene_set.contains(&scene_id)
        {
            continue;
        }
        if withheld.contains(&asset.asset_id) {
            continue;
        }
        current.insert(
            ItemId::CanvasAsset(asset.asset_id),
            CurrentItem {
                // NULL means the backfill has not reached this row. Never
                // "unchanged" (R3) — and an unparseable hash is treated the
                // same way, because a corrupt stored value must not be
                // handed to a client as truth.
                fingerprint: asset
                    .content_hash
                    .as_deref()
                    .and_then(|h| Fingerprint::from_hex(h).ok()),
                byte_size: asset.byte_size.max(0) as u64,
            },
        );
    }

    Ok(current)
}

/// `auth::scene_visibility::visible_scene_ids` through sqlx: a private twin
/// of that module's read, query for query. Whether a scene is taken down is
/// still asked of moderation's own rule (`moderation::effective_status`),
/// never restated here, so its lazy restoration happens on this path as on
/// every other. TODO(109): switch to the owning area's twin (T031).
async fn visible_scene_ids(
    state: &AppState,
    conn: &mut PgConnection,
    is_dm: bool,
    world_id: Uuid,
) -> Result<Vec<Uuid>, WorldSyncPlanError> {
    let candidates = if is_dm {
        sqlx::query_scalar!("SELECT scene_id FROM scenes WHERE world_id = $1", world_id)
            .fetch_all(&mut *conn)
            .await
    } else {
        // One extra read rather than a correlated subquery, as the original.
        let active: Option<Uuid> = sqlx::query_scalar!(
            "SELECT active_scene_id FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?
        .flatten();
        sqlx::query_scalar!(
            "SELECT scene_id FROM scenes
             WHERE world_id = $1 AND (hidden = false OR scene_id = $2)",
            world_id,
            active,
        )
        .fetch_all(&mut *conn)
        .await
    }
    .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?;

    let entity = crate::graphql::types::ModerationEntityType::Scene.as_db_str();
    let mut visible = Vec::with_capacity(candidates.len());
    for scene_id in candidates {
        let taken_down = crate::moderation::effective_status(state, entity, scene_id)
            .await
            .map_err(|e| WorldSyncPlanError::Database(e.message))?
            .is_some();
        if !taken_down {
            visible.push(scene_id);
        }
    }
    Ok(visible)
}

/// `auth::level_visibility::withheld_backgrounds` through sqlx: a private
/// twin, query for query, over `world::twins::readable_levels`.
/// TODO(109): switch to the owning area's twin (T031).
async fn withheld_backgrounds(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_gm: bool,
    scene_ids: &[Uuid],
) -> Result<HashSet<Uuid>, sqlx::Error> {
    use std::collections::hash_map::Entry;

    if is_gm {
        return Ok(HashSet::new());
    }
    let floors = sqlx::query!(
        "SELECT level_id, scene_id, background_asset_id FROM scene_levels
         WHERE scene_id = ANY($1) AND background_asset_id IS NOT NULL",
        scene_ids
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut may_read: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut allowed = HashSet::new();
    let mut withheld = HashSet::new();
    for floor in floors {
        let Some(asset_id) = floor.background_asset_id else {
            continue;
        };
        if let Entry::Vacant(unread) = may_read.entry(floor.scene_id) {
            unread.insert(readable_levels(conn, user_id, false, floor.scene_id).await?);
        }
        if may_read[&floor.scene_id].contains(&floor.level_id) {
            allowed.insert(asset_id);
        } else {
            withheld.insert(asset_id);
        }
    }
    // One readable floor using the image is enough to have it.
    Ok(withheld.difference(&allowed).copied().collect())
}

/// Compute one caller's plan for one world.
///
/// Separated from the resolver, like `upload_canvas_image_impl`, so the
/// authorize-then-collect-then-plan ordering is directly testable without
/// standing up a `Schema` execution.
pub async fn world_sync_plan_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    held: Vec<GraphQLHeldItemInput>,
) -> Result<SyncPlan, WorldSyncPlanError> {
    let held = parse_held(held)?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| WorldSyncPlanError::Database(e.to_string()))?;

    let current = authorized_current(state, &mut conn, user_id, is_admin, world_id).await?;
    // The only place the client's claims meet the server's answer, and it
    // happens after the map is already restricted to what the caller may see.
    Ok(compute_plan(&held, &current))
}

/// Render a computed plan onto the wire.
///
/// Takes `peer_available` rather than reading the registry itself, and is a
/// function rather than a `From` impl for that reason: the hint is a property
/// of *who is online*, which this module has no business reaching out for,
/// and passing it in is what lets the plan shape be tested without a live
/// connection registry.
pub fn to_graphql_plan(plan: SyncPlan, peer_available: bool) -> GraphQLSyncPlan {
    GraphQLSyncPlan {
        fetch: plan
            .fetch
            .into_iter()
            .map(|item| GraphQLPlanItem {
                id: item.id.to_wire(),
                fingerprint: item.fingerprint.to_hex(),
                // `Int` is 32-bit in GraphQL. Saturating rather than
                // wrapping: an asset larger than 2GiB cannot exist here
                // (uploads are capped far below it), and if one somehow
                // did, "very large" is a survivable lie where a negative
                // size is not.
                byte_size: i32::try_from(item.byte_size).unwrap_or(i32::MAX),
                // One answer for every item in the plan, because the
                // question this field answers is "is anyone else here",
                // not "does anyone have this".
                peer_available,
            })
            .collect(),
        evict: plan.evict.iter().map(ItemId::to_wire).collect(),
        budget_hint: None,
        canonical_version: CANONICAL_VERSION as i32,
    }
}

#[derive(Default)]
pub struct WorldSyncPlanQuery;

#[async_graphql::Object]
impl WorldSyncPlanQuery {
    async fn world_sync_plan(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        held: Vec<GraphQLHeldItemInput>,
    ) -> GraphQLResult<GraphQLSyncPlan> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let plan =
            world_sync_plan_impl(state, auth_user.user_id, auth_user.is_admin, world_id, held)
                .await
                .map_err(to_graphql_error)?;
        // Read after authorization, never before: a caller who may not see
        // this world must not learn from the shape of a refusal whether
        // anybody is playing in it.
        let peer_available =
            crate::peer_signaling::registry().has_peer_for(world_id, auth_user.user_id);
        Ok(to_graphql_plan(plan, peer_available))
    }
}

#[cfg(test)]
#[path = "world_sync_plan_tests.rs"]
mod tests;
