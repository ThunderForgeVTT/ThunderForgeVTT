//! GraphQL mutations for scene-scoped tokens (native canvas authoring).
//!
//! This is the persistence layer behind the token system used by the
//! Bevy engine's `ExternalCommand::UpsertToken`/`RemoveToken` plumbing once a
//! scene is loaded: tokens live in the `tokens` table, keyed by `scene_id`,
//! ownership-enforced exactly like walls/lights/shapes (see
//! `mutations_walls.rs`, which this module mirrors), and NOTIFY-synced via
//! `EVENT_CODE_TOKEN_CHANGED` so other clients watching the same world pick
//! up token moves in real time.
//!
//! This replaces an earlier `upsert_token`/`delete_token` pair that lived on
//! `SceneMutation` in `graphql.rs` with no scene-ownership check at all.

use crate::mcp::directive::mcp;
use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::Connection as _;

use crate::graphql::mutations_token_links::{
    actor_resource_data, load_placement_actor, placement_for, token_kind_for_actor,
};
use crate::graphql::token_art::token_with_art_on;
use crate::graphql::{
    GraphQLCreateTokenInput, GraphQLToken, GraphQLUpdateTokenInput, app_state, authenticated_user,
};
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::scene_fingerprint::refresh_scene_fingerprint_pg;
use crate::world_events::{EVENT_CODE_TOKEN_CHANGED, record_world_event_pg, world_id_for_scene_pg};
use async_graphql::MaybeUndefined;
use thunderforge_canvas_core::token_kind::TokenKind;

/// One point of a route a client claims to have walked (spec 045 FR-016).
///
/// World coordinates, in the order they were passed through. Deliberately a
/// plain pair rather than a grid cell: a scene may have no grid, and the
/// geometry that judges the route works in world space either way.
#[derive(async_graphql::InputObject, Debug, Clone, Copy)]
pub struct GraphQLPathPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Default)]

pub struct TokenMutation;

#[async_graphql::Object]
impl TokenMutation {
    /// Create a new token on a scene (scene owner only)
    ///
    /// Spec 046 FR-016: the token is linked to its actor or an unlinked copy
    /// of it, as `input.linked` says or, when it says nothing, as the actor
    /// decides — see `mutations_token_links::placement_for`.
    async fn create_token(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateTokenInput,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        create_token_impl(state, auth_user.user_id, auth_user.is_admin, input).await
    }

    /// Update an existing token's position/properties (scene owner only)
    ///
    /// **Deliberately not judged against walls** (spec 045 decision 1,
    /// FR-017). This is the Game Master's path — scene owner only — and a
    /// Game Master moves any token anywhere: picking a piece up and setting it
    /// down on the far side of a wall is a normal thing to do at a table.
    /// Refusing it would be the product being wrong about who is in charge.
    ///
    /// This is the rule, not a gap left to tighten later. The judged path is
    /// `move_own_token`, which is where a *player's* move goes.
    async fn update_token(
        &self,
        ctx: &Context<'_>,
        token_id: uuid::Uuid,
        input: GraphQLUpdateTokenInput,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let update_data = crate::models::TokenUpdate {
            actor_id: input.actor_id,
            x: input.x,
            y: input.y,
            rotation: input.rotation,
            scale: input.scale,
            metadata: input.metadata.map(|j| j.0),
            owner_user_id: input.owner_user_id,
            is_primary: input.is_primary,
            // Undefined leaves the column alone; an explicit null clears
            // it back to the flat colour swatch the engine draws for a
            // token with no art.
            photo_url: match input.photo_url {
                MaybeUndefined::Undefined => None,
                MaybeUndefined::Null => Some(None),
                MaybeUndefined::Value(url) => Some(Some(url)),
            },
            // Validated on the way in, exactly as on create: an unknown kind
            // is refused rather than written, because the column decides how
            // the token is drawn.
            token_type: match input.token_type.as_deref() {
                None => None,
                Some(raw) => Some(parse_token_kind(Some(raw))?.as_stored().to_string()),
            },
        };
        let setting_primary = input.is_primary == Some(true);
        let input_owner_user_id = input.owner_user_id;
        let moved_to = (input.x, input.y);
        let systems_dir = state.directories.systems_dir.clone();

        let updated_token = async {
            let mut tx = conn.begin().await?;
            // 🔐 Authority to author content on a scene follows the
            // world role — the Owner and any GM, never a Player — not
            // who happened to create the scene. See
            // `world_membership::is_dm_of_scene`.
            //
            // It is checked once, up front, and the writes below key on
            // `token_id` alone. Each write used to carry its own "scenes
            // I own" subquery, which is how one rule came to be enforced
            // in three places and be wrong in all of them.
            let existing = sqlx::query!(
                "SELECT scene_id, owner_user_id, x, y FROM tokens WHERE token_id = $1 LIMIT 1",
                token_id
            )
            .fetch_one(&mut *tx)
            .await?;
            let (existing_scene, existing_owner, from_x, from_y) = (
                existing.scene_id,
                existing.owner_user_id,
                existing.x,
                existing.y,
            );
            if !crate::world::twins::is_dm_of_scene(&mut tx, user_id, is_admin, existing_scene)
                .await?
            {
                return Err(sqlx::Error::RowNotFound);
            }
            refuse_scene_if_paused_pg(&mut tx, existing_scene).await?;

            if setting_primary {
                // Determine the owner this update will apply to: the
                // input's owner_user_id if provided, else the token's
                // current one.
                let target_owner = input_owner_user_id.or(existing_owner);

                if let Some(target_owner) = target_owner {
                    // Clear any other primary token for this
                    // (scene_id, owner_user_id) before setting this
                    // one, so the partial unique index never sees two
                    // primaries at once.
                    sqlx::query!(
                        "UPDATE tokens SET is_primary = false
                         WHERE scene_id = $1 AND owner_user_id = $2 AND is_primary = true
                           AND token_id <> $3",
                        existing_scene,
                        target_owner,
                        token_id,
                    )
                    .execute(&mut *tx)
                    .await?;
                }
            }

            let token = update_token_row(&mut tx, token_id, &update_data).await?;

            // Spec 046 US5: a Game Master's drag moves the creature, so it
            // spends the creature's movement — one step, old place to new
            // (a drag has no route). Shown, never refused (C9).
            if moved_to.0.is_some() || moved_to.1.is_some() {
                crate::combat::budget::spend_for_move_logged_pg(
                    &mut tx,
                    &systems_dir,
                    token.scene_id,
                    token_id,
                    (from_x, from_y),
                    None,
                    (token.x, token.y),
                    user_id,
                )
                .await;
            }

            refresh_scene_fingerprint_pg(&mut tx, token.scene_id, user_id).await;

            if let Ok(world_id) = world_id_for_scene_pg(&mut tx, token.scene_id).await {
                let _ = record_world_event_pg(
                    &mut tx,
                    world_id,
                    EVENT_CODE_TOKEN_CHANGED,
                    Some(serde_json::json!({
                        "action": "updated",
                        "token_id": token_id,
                        "scene_id": token.scene_id,
                    })),
                    user_id,
                )
                .await;
            }

            tx.commit().await?;
            Ok::<_, sqlx::Error>(token)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to update token (not found or not owned by you)"))?;

        token_with_art_on(&mut conn, &systems_dir, updated_token, user_id, is_admin).await
    }

    /// Delete a token (scene owner only)
    async fn delete_token(&self, ctx: &Context<'_>, token_id: uuid::Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = async {
            // Look up the scene before deleting so we still have it for the NOTIFY payload.
            let scene_id = sqlx::query_scalar!(
                "SELECT scene_id FROM tokens WHERE token_id = $1 LIMIT 1",
                token_id
            )
            .fetch_optional(&mut *conn)
            .await?;

            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            let authorized = match scene_id {
                Some(scene_id) => {
                    crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id)
                        .await?
                }
                None => false,
            };
            if !authorized {
                // Nothing was deleted, which is exactly what an unauthorized
                // caller was told before — the refusal reads the same as
                // "no such token" and leaks nothing either way.
                return Ok(0);
            }
            if let Some(scene_id) = scene_id {
                refuse_scene_if_paused_pg(&mut conn, scene_id).await?;
            }

            let deleted_count = sqlx::query!("DELETE FROM tokens WHERE token_id = $1", token_id)
                .execute(&mut *conn)
                .await?
                .rows_affected();

            if deleted_count > 0
                && let Some(scene_id) = scene_id
            {
                refresh_scene_fingerprint_pg(&mut conn, scene_id, user_id).await;
            }

            if deleted_count > 0
                && let Some(scene_id) = scene_id
                && let Ok(world_id) = world_id_for_scene_pg(&mut conn, scene_id).await
            {
                let _ = record_world_event_pg(
                    &mut conn,
                    world_id,
                    EVENT_CODE_TOKEN_CHANGED,
                    Some(serde_json::json!({
                        "action": "deleted",
                        "token_id": token_id,
                        "scene_id": scene_id,
                    })),
                    user_id,
                )
                .await;
            }

            Ok::<_, sqlx::Error>(deleted_count)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete token"))?;

        Ok(deleted > 0)
    }

    /// Move a token the caller controls (their primary token, or one the GM
    /// granted them) — position only, no scene-ownership required. Spec 004
    /// FR-009: a player may drag any token whose `owner_user_id` is them.
    /// Spec 010 (research.md §5, FR-018): additionally, if the token is
    /// linked to an actor (`tokens.actor_id`), a caller holding effective
    /// `Owner` permission on that actor (or the DM, always) may also move
    /// it — this is the live-play enforcement point for the actor
    /// ownership block, extending rather than replacing the existing
    /// `owner_user_id` check. Multiple simultaneous Owner-level members
    /// are all independently authorized here (no locking) — whichever one
    /// most recently moves the token "wins," matching the spec's stated
    /// conflict resolution.
    ///
    /// Spec 045 US2 (ADR-095): this is where a player's move is judged against
    /// the scene's walls. `path` is the route the client claims to have taken
    /// — the cells of a committed route, in order. It is optional because a
    /// drag has no route to send, and when it is absent the straight line from
    /// the token's stored position is judged instead, which is what a drag
    /// actually is.
    ///
    /// The path is a *claim*, never a substitute for judging: it is anchored
    /// to the token's real position and to the requested destination, so a
    /// short innocent route cannot be sent as cover for a move that crossed a
    /// wall. See `crate::movement`.
    async fn move_own_token(
        &self,
        ctx: &Context<'_>,
        token_id: uuid::Uuid,
        x: f64,
        y: f64,
        path: Option<Vec<GraphQLPathPoint>>,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let existing = async {
            let token = select_token(&mut conn, token_id).await?;
            // Before the control check, so a Game Master or admin moving a
            // token they do not control still meets the pause.
            if let Some(token) = &token {
                refuse_scene_if_paused_pg(&mut conn, token.scene_id).await?;
            }
            Ok::<_, sqlx::Error>(token)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to load token"))?
        .ok_or_else(|| Error::new("Move token failed (not found or not controlled by you)"))?;

        // Spec 046 research R7: the controllers of a token are the users this
        // has always let move it, and `combat::controllers` is where that rule
        // now lives, so the player who moves a token is the one who swings its
        // sword and takes its hits.
        let may_move = async {
            match crate::world::twins::token_control(&mut conn, token_id).await? {
                Some(control) => {
                    crate::world::twins::may_move(&mut conn, user_id, is_admin, &control).await
                }
                None => Ok(false),
            }
        }
        .await
        .unwrap_or(false);

        if !may_move {
            return Err(Error::new(
                "Move token failed (not found or not controlled by you)",
            ));
        }

        // Spec 046 C1: the turn gets a say before the walls do. A move made on
        // somebody else's turn is refused whatever route it took, so there is
        // no point judging the route.
        {
            let check = crate::combat::turn::turn_check_pg(
                &mut conn,
                existing.scene_id,
                token_id,
                user_id,
                is_admin,
            )
            .await
            .map_err(|_| Error::new("Failed to check whose turn it is"))?;
            if let Some(refusal) = check.refusal() {
                return Err(Error::new(refusal));
            }
        }

        // Spec 045 US2: the walls get a say, and this is the only place they
        // get one for a player. The engine refuses the move first so the stop
        // looks like a wall; this is the refusal that counts, because the
        // engine is a program on somebody else's computer (ADR-095).
        judge_against_walls(&mut conn, &existing, x, y, path.as_deref()).await?;

        let systems_dir = state.directories.systems_dir.clone();
        let from = (existing.x, existing.y);
        let route: Option<Vec<(f64, f64)>> =
            path.map(|points| points.iter().map(|p| (p.x, p.y)).collect());

        let updated_token = async {
            let mut token = sqlx::query_as!(
                crate::models::Token,
                "UPDATE tokens SET x = $2, y = $3 WHERE token_id = $1
                 RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id",
                token_id,
                x,
                y,
            )
            .fetch_one(&mut *conn)
            .await?;

            // Spec 046 US5: the route the move took spends the creature's
            // movement, shown and never refused (C9).
            crate::combat::budget::spend_for_move_logged_pg(
                &mut conn,
                &systems_dir,
                token.scene_id,
                token_id,
                from,
                route.as_deref(),
                (x, y),
                user_id,
            )
            .await;

            refresh_scene_fingerprint_pg(&mut conn, token.scene_id, user_id).await;

            if let Ok(world_id) = world_id_for_scene_pg(&mut conn, token.scene_id).await {
                let _ = record_world_event_pg(
                    &mut conn,
                    world_id,
                    EVENT_CODE_TOKEN_CHANGED,
                    Some(serde_json::json!({
                        "action": "updated",
                        "token_id": token_id,
                        "scene_id": token.scene_id,
                    })),
                    user_id,
                )
                .await;
            }

            // Scene levels: the move stands, and now the stairs get a say.
            // A token that walked into a way between floors is set down at
            // the other end (`level_travel`); the row returned is where it is.
            let is_gm =
                crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, token.scene_id)
                    .await
                    .unwrap_or(false);
            if let Ok(Some(crate::level_travel::Arrival::Travelled(arrived))) =
                crate::level_travel::on_entering(&mut conn, &token, from, user_id, is_gm).await
            {
                token = *arrived;
            }

            Ok::<_, sqlx::Error>(token)
        }
        .await
        .map_err(|_| Error::new("Failed to move token (not found or not controlled by you)"))?;

        token_with_art_on(&mut conn, &systems_dir, updated_token, user_id, is_admin).await
    }

    /// Change the photo/avatar of the caller's own primary token. Spec 004
    /// FR-009a: only the token marked `is_primary` for this caller may have
    /// its photo set this way — not any other token they control.
    async fn set_own_primary_token_photo(
        &self,
        ctx: &Context<'_>,
        token_id: uuid::Uuid,
        photo_url: String,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let updated_token = async {
            // Gated before the ownership filter below, so every caller meets
            // the pause, not only the token's owner.
            if let Some(scene_id) = sqlx::query_scalar!(
                "SELECT scene_id FROM tokens WHERE token_id = $1 LIMIT 1",
                token_id
            )
            .fetch_optional(&mut *conn)
            .await?
            {
                refuse_scene_if_paused_pg(&mut conn, scene_id).await?;
            }

            let token = sqlx::query_as!(
                crate::models::Token,
                "UPDATE tokens SET photo_url = $3
                 WHERE token_id = $1 AND owner_user_id = $2 AND is_primary = true
                 RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id",
                token_id,
                user_id,
                photo_url,
            )
            .fetch_one(&mut *conn)
            .await?;

            refresh_scene_fingerprint_pg(&mut conn, token.scene_id, user_id).await;

            if let Ok(world_id) = world_id_for_scene_pg(&mut conn, token.scene_id).await {
                let _ = record_world_event_pg(
                    &mut conn,
                    world_id,
                    EVENT_CODE_TOKEN_CHANGED,
                    Some(serde_json::json!({
                        "action": "updated",
                        "token_id": token_id,
                        "scene_id": token.scene_id,
                    })),
                    user_id,
                )
                .await;
            }

            Ok::<_, sqlx::Error>(token)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to set photo (not your primary token)"))?;

        let systems_dir = &state.directories.systems_dir;
        token_with_art_on(
            &mut conn,
            systems_dir,
            updated_token,
            user_id,
            auth_user.is_admin,
        )
        .await
    }

    /// Playtest 2026-09-10 P7: show or hide a token's name from players. A
    /// Game Master always sees it; only a Game Master may change it.
    async fn set_token_name_visibility(
        &self,
        ctx: &Context<'_>,
        token_id: uuid::Uuid,
        visible: bool,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let token = set_token_name_visibility_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            token_id,
            visible,
        )
        .await?;
        crate::graphql::token_art::token_with_art(
            state,
            token,
            auth_user.user_id,
            auth_user.is_admin,
        )
        .await
    }

    /// Make a token its actor (`linked: true`) or an unlinked copy of it.
    /// Game Master only (spec 046 FR-016, ADR-102).
    ///
    /// Linking a copy discards the copy's own hit points: it takes its
    /// actor's. Unlinking starts the copy from the actor's current values.
    async fn set_token_link(
        &self,
        ctx: &Context<'_>,
        token_id: uuid::Uuid,
        linked: bool,
    ) -> GraphQLResult<GraphQLToken> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        crate::graphql::mutations_token_links::set_token_link_impl(
            state,
            user.user_id,
            user.is_admin,
            token_id,
            linked,
        )
        .await
    }

    /// Mark an NPC as a named individual, whose tokens are placed linked, or
    /// not. Game Master only. Tokens already placed are unchanged.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actor_unique(
        &self,
        ctx: &Context<'_>,
        actor_id: uuid::Uuid,
        unique: bool,
    ) -> GraphQLResult<crate::graphql::types_scene::GraphQLWorldActor> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        crate::graphql::mutations_token_links::set_actor_unique_impl(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
            unique,
        )
        .await
    }
}

/// Testable core of `TokenMutation::set_token_name_visibility`.
///
/// The authority is the world role, as for every other token change a player
/// cannot make. The event is the usual id-only nudge: every client re-reads
/// its tokens through `token_art`, which decides what each may see — the
/// broadcast itself goes to everyone alike, so it must never carry the name.
pub(crate) async fn set_token_name_visibility_impl(
    state: &crate::state::AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    token_id: uuid::Uuid,
    visible: bool,
) -> GraphQLResult<crate::models::Token> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    async {
        let mut tx = conn.begin().await?;
        let scene_id = sqlx::query_scalar!(
            "SELECT scene_id FROM tokens WHERE token_id = $1 LIMIT 1",
            token_id
        )
        .fetch_one(&mut *tx)
        .await?;
        if !crate::world::twins::is_dm_of_scene(&mut tx, user_id, is_admin, scene_id).await? {
            return Err(sqlx::Error::RowNotFound);
        }
        refuse_scene_if_paused_pg(&mut tx, scene_id).await?;

        let token = sqlx::query_as!(
            crate::models::Token,
            "UPDATE tokens SET name_visible_to_players = $2 WHERE token_id = $1
             RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id",
            token_id,
            visible,
        )
        .fetch_one(&mut *tx)
        .await?;

        refresh_scene_fingerprint_pg(&mut tx, scene_id, user_id).await;
        if let Ok(world_id) = world_id_for_scene_pg(&mut tx, scene_id).await {
            let _ = record_world_event_pg(
                &mut tx,
                world_id,
                EVENT_CODE_TOKEN_CHANGED,
                Some(serde_json::json!({
                    "action": "updated",
                    "token_id": token_id,
                    "scene_id": scene_id,
                })),
                user_id,
            )
            .await;
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(token)
    }
    .await
    .map_err(|e| {
        refusal_or_pg(
            e,
            "Failed to change the token's name visibility (not found or not yours to change)",
        )
    })
}

/// Testable core of `TokenMutation::create_token`.
pub(crate) async fn create_token_impl(
    state: &crate::AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    input: GraphQLCreateTokenInput,
) -> GraphQLResult<GraphQLToken> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let now = Utc::now().naive_utc();

    let token_id = input.token_id.unwrap_or_else(uuid::Uuid::now_v7);
    let scene_id = input.scene_id;
    let level_id = input.level_id;
    let actor_id = input.actor_id;
    let x = input.x;
    let y = input.y;
    let rotation = input.rotation.unwrap_or(0.0);
    let scale = input.scale.unwrap_or(1.0);
    let metadata = input.metadata.map(|j| j.0);

    // Validated here rather than stored as given. This column feeds the
    // renderer, so a kind nothing can draw is a token that appears
    // mislabelled — or, in the fallback, silently identical to a player
    // character. Rejecting an unknown value is the only point at which
    // that is cheap to say. `None` here means the caller named no kind,
    // and the actor's kind is used below (spec 046 research R4).
    let requested_type = match input.token_type.as_deref() {
        None => None,
        Some(raw) => Some(parse_token_kind(Some(raw))?),
    };
    let requested_link = input.linked;
    if requested_link == Some(true) && actor_id.is_none() {
        return Err(Error::new("A token with no actor cannot be linked"));
    }

    let inserted_token = async {
        // 🔐 Authority to author content on a scene follows the world
        // role — the Owner and any GM, never a Player — not who happened
        // to create the scene. See `world_membership::is_dm_of_scene`.
        if !crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id).await? {
            return Err(sqlx::Error::RowNotFound);
        }
        refuse_scene_if_paused_pg(&mut conn, scene_id).await?;

        // Spec 046 FR-016 (ADR-102): linked or a copy, decided here from
        // the actor so every client that places a token gets the same
        // answer. The actor must be of this scene's world: a copy is
        // seeded from its sheet, and an actor from elsewhere would carry
        // another world's data onto this board.
        let placement_actor = match actor_id {
            None => None,
            Some(id) => {
                let actor = load_placement_actor(&mut conn, id)
                    .await?
                    .ok_or(sqlx::Error::RowNotFound)?;
                let scene_world = sqlx::query_scalar!(
                    "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
                    scene_id
                )
                .fetch_one(&mut *conn)
                .await?;
                if scene_world != actor.world_id {
                    return Err(sqlx::Error::RowNotFound);
                }
                Some(actor)
            }
        };
        let placement = placement_for(placement_actor.as_ref(), requested_link)
            .map_err(|_| sqlx::Error::RowNotFound)?;
        let system_data = match (placement.seeds_from_actor, actor_id) {
            (true, Some(id)) => actor_resource_data(&mut conn, id).await?,
            _ => None,
        };
        let token_type = requested_type
            .or_else(|| placement_actor.as_ref().map(token_kind_for_actor))
            .unwrap_or_default();

        // Left unset (`level_id` NULL), the database puts it on the entry
        // level (the `fill_entry_level` trigger).
        let token = sqlx::query_as!(
            crate::models::Token,
            "INSERT INTO tokens (token_id, scene_id, level_id, actor_id, x, y, rotation, scale,
                                 metadata, token_type, linked, system_data, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13)
             RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id",
            token_id,
            scene_id,
            level_id,
            actor_id,
            x,
            y,
            rotation,
            scale,
            metadata,
            token_type.as_stored(),
            placement.linked,
            system_data,
            now,
        )
        .fetch_one(&mut *conn)
        .await?;

        // Spec 028 FR-006: the scene's fingerprint must move with the
        // change that caused it. A stale one would tell a client its copy
        // is current when it is not — the one failure this feature must
        // never produce.
        refresh_scene_fingerprint_pg(&mut conn, scene_id, user_id).await;

        if let Ok(world_id) = world_id_for_scene_pg(&mut conn, scene_id).await {
            let _ = record_world_event_pg(
                &mut conn,
                world_id,
                EVENT_CODE_TOKEN_CHANGED,
                Some(serde_json::json!({
                    "action": "created",
                    "token_id": token_id,
                    "scene_id": scene_id,
                })),
                user_id,
            )
            .await;
        }
        Ok::<_, sqlx::Error>(token)
    }
    .await
    .map_err(|e| match crate::db::Failure::of(&e) {
        crate::db::Failure::Unique(_) => Error::new("A token with that id already exists"),
        _ => refusal_or_pg(
            e,
            "Failed to create token (scene not found or not owned by you)",
        ),
    })?;
    drop(conn);

    // With its character's art, as every token read now carries it — and its
    // name in full: only a Game Master may create a token, and the creator
    // passed `is_dm_of_scene` above, which is the viewer test `token_with_art`
    // makes.
    let inserted_token =
        crate::graphql::token_art::token_with_art(state, inserted_token, user_id, is_admin)
            .await
            .map_err(|_| {
                Error::new("Failed to create token (scene not found or not owned by you)")
            })?;

    Ok(inserted_token)
}

/// Turn a client-supplied kind into a [`TokenKind`], or refuse.
///
/// `None` means the caller did not ask, which is the column default. An
/// unrecognised string is an error rather than a silent fallback: falling back
/// would put a token on the board wearing the wrong meaning, and the Game
/// Master would have no way to tell it had happened.
fn parse_token_kind(raw: Option<&str>) -> GraphQLResult<TokenKind> {
    match raw {
        None => Ok(TokenKind::default()),
        Some(value) => TokenKind::from_stored(value).ok_or_else(|| {
            let known: Vec<&str> = TokenKind::ALL.iter().map(|k| k.as_stored()).collect();
            Error::new(format!(
                "Unknown token type {value:?}. Expected one of: {}",
                known.join(", ")
            ))
        }),
    }
}

/// Refuse a player's move if a wall is in the way (spec 045 FR-012, ADR-095).
///
/// Loads the scene's walls and asks `crate::movement` — the same geometry the
/// engine used to stop the move before it was sent. Only reached from
/// `move_own_token`: a Game Master's `update_token` is deliberately unjudged
/// (FR-017, spec decision 1).
///
/// A scene with no walls is the common case and costs one empty query. It is
/// not skipped on a hunch — "this scene probably has no walls" is exactly the
/// assumption a modified client would like the server to make.
async fn judge_against_walls(
    conn: &mut sqlx::PgConnection,
    existing: &crate::models::Token,
    x: f64,
    y: f64,
    path: Option<&[GraphQLPathPoint]>,
) -> GraphQLResult<()> {
    use crate::movement::{BLOCKED_MESSAGE, Refusal, Verdict, judge, wall_set_from_rows};
    use thunderforge_canvas_core::Vec2;

    let scene_id = existing.scene_id;
    // Only the walls of the floor the token is on. The cellar's walls are not
    // in the way of somebody crossing the room above it.
    let level_id = existing.level_id;
    let walls = sqlx::query_as!(
        crate::models::Wall,
        "SELECT wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement, door_state,
                metadata, created_by, updated_by, created_at, updated_at, locked, secret, level_id
         FROM walls WHERE scene_id = $1 AND level_id = $2",
        scene_id,
        level_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load walls"))?;

    if walls.is_empty() {
        return Ok(());
    }

    let claimed: Option<Vec<Vec2>> = path.map(|points| {
        points
            .iter()
            .map(|p| Vec2::new(p.x as f32, p.y as f32))
            .collect()
    });

    let verdict = judge(
        Vec2::new(existing.x as f32, existing.y as f32),
        Vec2::new(x as f32, y as f32),
        claimed.as_deref(),
        &wall_set_from_rows(&walls),
    );

    match verdict {
        Verdict::Allowed => Ok(()),
        // The player is told one thing, whatever kind of wall it was: a closed
        // secret door stops them like any other, and this refusal must not be
        // how they learn there is a door there (FR-019).
        Verdict::Refused(Refusal::Wall { .. }) => Err(Error::new(BLOCKED_MESSAGE)),
        Verdict::Refused(Refusal::MalformedPath) => Err(Error::new("That route could not be read")),
    }
}

/// One token by id, as the model reads it.
async fn select_token(
    conn: &mut sqlx::PgConnection,
    token_id: uuid::Uuid,
) -> Result<Option<crate::models::Token>, sqlx::Error> {
    sqlx::query_as!(
        crate::models::Token,
        "SELECT token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// `UPDATE tokens SET <the fields given>`: each `None` leaves its column as
/// it is, as the Diesel changeset did, and `photo_url: Some(None)` clears
/// the art. A changeset with nothing in it is refused, as Diesel refused it.
async fn update_token_row(
    conn: &mut sqlx::PgConnection,
    token_id: uuid::Uuid,
    update: &crate::models::TokenUpdate,
) -> Result<crate::models::Token, sqlx::Error> {
    let nothing = update.actor_id.is_none()
        && update.x.is_none()
        && update.y.is_none()
        && update.rotation.is_none()
        && update.scale.is_none()
        && update.metadata.is_none()
        && update.owner_user_id.is_none()
        && update.is_primary.is_none()
        && update.photo_url.is_none()
        && update.token_type.is_none();
    if nothing {
        return Err(sqlx::Error::Protocol("There are no changes to save".into()));
    }
    sqlx::query_as!(
        crate::models::Token,
        "UPDATE tokens SET
             actor_id = COALESCE($2, actor_id),
             x = COALESCE($3, x),
             y = COALESCE($4, y),
             rotation = COALESCE($5, rotation),
             scale = COALESCE($6, scale),
             metadata = COALESCE($7, metadata),
             owner_user_id = COALESCE($8, owner_user_id),
             is_primary = COALESCE($9, is_primary),
             photo_url = CASE WHEN $10 THEN $11 ELSE photo_url END,
             token_type = COALESCE($12, token_type)
         WHERE token_id = $1
         RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                           updated_at, owner_user_id, is_primary, photo_url, token_type,
                           name_visible_to_players, linked, system_data, level_id",
        token_id,
        update.actor_id,
        update.x,
        update.y,
        update.rotation,
        update.scale,
        update.metadata,
        update.owner_user_id,
        update.is_primary,
        update.photo_url.is_some(),
        update.photo_url.clone().flatten(),
        update.token_type,
    )
    .fetch_one(&mut *conn)
    .await
}

#[path = "mutations_tokens_combat.rs"]
pub(crate) mod combat_pg;

#[cfg(test)]
#[path = "mutations_tokens_tests.rs"]
mod tests;
