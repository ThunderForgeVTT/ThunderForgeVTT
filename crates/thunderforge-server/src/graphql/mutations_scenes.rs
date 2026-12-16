//! Creating, changing, hiding and launching a scene.

use async_graphql::{Context, Error, Result as GraphQLResult};

use super::*;
use crate::play_pause::gate::{refusal_or_pg, refuse_if_paused_pg, refuse_scene_if_paused_pg};

/// The world a scene belongs to, or "Scene not found".
async fn world_of_scene(state: &AppState, scene_id: uuid::Uuid) -> GraphQLResult<uuid::Uuid> {
    sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Scene not found"))
}
use crate::state::AppState;

/// Testable core of `SceneMutation::update_scene_hidden` (spec 022,
/// FR-007/FR-019). Unlike `update_scene` (owner-of-scene-gated,
/// pre-existing), this uses the broader `is_dm_of_world` check — any
/// GM/Owner of the scene's world may toggle visibility, not just whoever
/// created the scene, matching spec.md's "GM/Owner members" wording.
pub async fn update_scene_hidden_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    scene_id: uuid::Uuid,
    hidden: bool,
) -> GraphQLResult<GraphQLScene> {
    let world_id = world_of_scene(state, scene_id).await?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may change a scene's visibility",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let updated_scene = sqlx::query_as!(
        crate::models::Scene,
        r#"UPDATE scenes SET hidden = $1 WHERE scene_id = $2
           RETURNING scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day"#,
        hidden,
        scene_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to update scene visibility"))?;

    Ok(GraphQLScene::from(updated_scene))
}

/// The levels a scene's ambient light may take — the column's own check
/// constraint, and the three the engine's darkness layer draws.
pub const AMBIENT_LEVELS: [&str; 3] = ["bright", "dim", "dark"];

/// Testable core of `SceneMutation::update_scene_ambient_light` (playtest
/// 2026-09-10 P9): a scene's baseline light.
///
/// The same authority as hiding a scene — any Game Master of its world. And
/// announced on the world's event channel as well as returned, because every
/// client showing the scene draws its darkness from it, not only the one that
/// changed it. The update and the announcement are one transaction: a light
/// that changed for the Game Master and for nobody else is the bug this
/// exists to fix.
pub async fn update_scene_ambient_light_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    scene_id: uuid::Uuid,
    ambient_light: String,
) -> GraphQLResult<GraphQLScene> {
    use sqlx::Connection as _;

    let level = ambient_light.trim().to_ascii_lowercase();
    if !AMBIENT_LEVELS.contains(&level.as_str()) {
        return Err(Error::new("A scene's light is bright, dim or dark"));
    }

    let world_id = world_of_scene(state, scene_id).await?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may change a scene's light",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let updated_scene = async {
        let mut tx = conn.begin().await?;
        let scene = sqlx::query_as!(
            crate::models::Scene,
            r#"UPDATE scenes SET ambient_light = $1 WHERE scene_id = $2
               RETURNING scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day"#,
            level,
            scene_id,
        )
        .fetch_one(&mut *tx)
        .await?;
        crate::world_events::record_world_event_pg(
            &mut tx,
            world_id,
            crate::world_events::EVENT_CODE_SCENE_LIGHTING_CHANGED,
            Some(serde_json::json!({
                "action": "changed",
                "sceneId": scene_id.to_string(),
                "ambientLight": level,
            })),
            user_id,
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.message))?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(scene)
    }
    .await
    .map_err(|_| Error::new("Failed to change the scene's light"))?;

    Ok(GraphQLScene::from(updated_scene))
}

/// Testable core of `SceneMutation::launch_scene` (spec 022,
/// FR-002a/FR-002b/FR-002c, ADR-046). Sets the world's server-authoritative
/// active scene and broadcasts the change over the existing `world_events`
/// transport so every world member currently in Play live-switches to it
/// (research.md §6).
pub async fn launch_scene_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    world_id: uuid::Uuid,
    scene_id: uuid::Uuid,
) -> GraphQLResult<GraphQLWorld> {
    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the DM (Owner or GM) may launch a scene"));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    // Spec 051: launching a scene is play.
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;

    let updated_world = async {
        // The scene must belong to this world — a GM of world A must
        // not be able to point world B's active scene at one of A's
        // scenes (FR-002b implicitly assumes same-world).
        let scene_world_id = sqlx::query_scalar!(
            "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
            scene_id
        )
        .fetch_one(&mut *conn)
        .await?;

        if scene_world_id != world_id {
            return Err(sqlx::Error::RowNotFound);
        }

        let world = sqlx::query_as!(
            World,
            "UPDATE worlds SET active_scene_id = $1 WHERE id = $2
             RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                       updated_by, created_at, updated_at, session_notes,
                       allow_player_created_actors, genie_resource_carryover_enabled,
                       default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                       allow_player_actor_art, rolls_cleared_at, players_recap,
                       players_recap_updated_at, link_previews",
            scene_id,
            world_id,
        )
        .fetch_one(&mut *conn)
        .await?;

        crate::world_events::record_world_event_pg(
            &mut conn,
            world_id,
            crate::world_events::EVENT_CODE_SCENE_LAUNCHED,
            Some(serde_json::json!({ "sceneId": scene_id.to_string() })),
            user_id,
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.message))?;

        Ok(world)
    }
    .await
    .map_err(|_| Error::new("Failed to launch scene — it may not belong to this world"))?;

    Ok(GraphQLWorld::from(updated_world))
}

/// Puts a base map on a scene `createScene` just made, and returns the scene
/// as the map left it. A failed apply is not a failed create: the scene
/// stays, blank, and a coded error beside the data says why, so a client
/// never retries into a second scene.
async fn apply_scene_base_map(
    ctx: &Context<'_>,
    state: &AppState,
    user_id: uuid::Uuid,
    scene: crate::models::Scene,
    base_map_id: &str,
) -> GraphQLResult<GraphQLScene> {
    let (world_id, scene_id) = (scene.world_id, scene.scene_id);
    if let Err(error) =
        crate::base_maps::apply::apply(state, user_id, world_id, scene_id, base_map_id).await
    {
        tracing::warn!(%world_id, %scene_id, %base_map_id, %error, "a new scene's base map could not be applied");
        use async_graphql::ErrorExtensions;
        ctx.add_error(
            Error::new(crate::base_maps::apply::SCENE_MAP_FAILED_MESSAGE)
                .extend_with(|_, e| e.set("code", crate::base_maps::apply::SCENE_MAP_FAILED))
                .into_server_error(ctx.item.pos),
        );
        return Ok(GraphQLScene::from(scene));
    }

    let reloaded = sqlx::query_as!(
        crate::models::Scene,
        r#"SELECT scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day
           FROM scenes WHERE scene_id = $1 LIMIT 1"#,
        scene_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to read the new scene"))?;
    Ok(GraphQLScene::from(reloaded))
}

#[derive(Default)]
pub struct SceneMutation;

#[async_graphql::Object]
impl SceneMutation {
    async fn create_scene(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateSceneInput,
    ) -> GraphQLResult<GraphQLScene> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;

        // Creating a scene had **no membership check at all**: any signed-in
        // user could add a scene to any world by naming its id. Scene
        // authoring is a Game Master power, so it takes the same gate every
        // other content mutation takes.
        if !crate::auth::world_membership::is_dm_of_world(
            state,
            user_id,
            auth_user.is_admin,
            input.world_id,
        )
        .await?
        {
            return Err(Error::new("Forbidden"));
        }

        // Chosen before anything is written, so an unknown map creates
        // nothing — the same rule `createWorld` keeps.
        let base_map =
            crate::base_maps::apply::choose_for_scene(&state.base_maps, input.base_map_id.as_ref())
                .map_err(Error::new)?;

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        refuse_if_paused_pg(&mut conn, input.world_id).await?;
        let now = Utc::now().naive_utc();

        let scene_id = uuid::Uuid::now_v7();
        let world_id = input.world_id;
        let explicit_grid_type = input.grid_type;
        let name = input.name;
        let description = input.description;
        let type_ = input.type_.unwrap_or_else(|| "battlemap".to_string());
        let grid_size = input.grid_size.unwrap_or(5);
        let width = input.width.unwrap_or(100);
        let height = input.height.unwrap_or(100);
        let metadata = input.metadata.map(|j| j.0);

        let inserted_scene = async {
            // Spec 022 (FR-015): a scene that doesn't explicitly choose a
            // grid type inherits the world's configured default instead of
            // always defaulting to "square" — the world row is already the
            // source of truth for this, no separate lookup table needed.
            let grid_type = match explicit_grid_type {
                Some(gt) => gt,
                None => sqlx::query_scalar!(
                    "SELECT default_scene_grid_type FROM worlds WHERE id = $1 LIMIT 1",
                    world_id
                )
                .fetch_one(&mut *conn)
                .await
                .unwrap_or_else(|_| "square".to_string()),
            };

            // Spec 022 (FR-003, Clarifications): every newly created scene
            // starts hidden regardless of caller input — there is no `hidden`
            // field on this input type by design, so a GM must explicitly
            // un-hide via `updateSceneHidden`. The columns not written here
            // keep their defaults: a new scene is lit as every scene always
            // has been, until a Game Master says otherwise.
            sqlx::query_as!(
                crate::models::Scene,
                r#"INSERT INTO scenes (scene_id, world_id, name, description, "type", grid_size,
                       grid_type, width, height, metadata, owner_id, created_at, updated_at)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
                   RETURNING scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day"#,
                scene_id,
                world_id,
                name,
                description,
                type_,
                grid_size,
                grid_type,
                width,
                height,
                metadata,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await
        }
        .await
        .map_err(|_| Error::new("Failed to create scene"))?;

        let Some(base_map_id) = base_map else {
            return Ok(GraphQLScene::from(inserted_scene));
        };
        apply_scene_base_map(ctx, state, user_id, inserted_scene, &base_map_id).await
    }

    async fn update_scene(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        input: GraphQLUpdateSceneInput,
    ) -> GraphQLResult<GraphQLScene> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let updated_scene = async {
            // 🔐 A scene is content, so editing one follows the world role:
            // the Owner and any GM, not just whoever created the scene.
            // `updateSceneHidden` and `launchScene` next door already gate
            // this way — a GM who could hide and launch a scene but not
            // rename it was the inconsistency, not the fix.
            if !crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id).await? {
                return Err(sqlx::Error::RowNotFound);
            }
            refuse_scene_if_paused_pg(&mut conn, scene_id).await?;

            // Spec 022 (FR-006): summaryRenderedHtml is derived from
            // summaryMarkdown at write time (not on read, unlike lore
            // entries — scenes have no `[[link]]` resolution need, so
            // there's no staleness concern to justify computing it lazily).
            let summary_rendered_html = input
                .summary_markdown
                .as_deref()
                .map(crate::markdown::render_to_safe_html);
            // Spec 105 (T062): the summary's `[[links]]`, as its writer sees.
            if let Some(text) = input.summary_markdown.clone() {
                let world_id: uuid::Uuid = sqlx::query_scalar!(
                    "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
                    scene_id
                )
                .fetch_one(&mut *conn)
                .await?;
                save_scene_links(state, world_id, scene_id, text, user_id, is_admin).await?;
            }

            // `None` leaves a column as it is, as `SceneUpdate` always did.
            sqlx::query_as!(
                crate::models::Scene,
                r#"UPDATE scenes SET
                       name = COALESCE($1, name),
                       description = COALESCE($2, description),
                       grid_size = COALESCE($3, grid_size),
                       grid_type = COALESCE($4, grid_type),
                       width = COALESCE($5, width),
                       height = COALESCE($6, height),
                       metadata = COALESCE($7, metadata),
                       summary_markdown = COALESCE($8, summary_markdown),
                       summary_rendered_html = COALESCE($9, summary_rendered_html)
                   WHERE scene_id = $10
                   RETURNING scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day"#,
                input.name,
                input.description,
                input.grid_size,
                input.grid_type,
                input.width,
                input.height,
                input.metadata.map(|j| j.0),
                input.summary_markdown,
                summary_rendered_html,
                scene_id,
            )
            .fetch_one(&mut *conn)
            .await
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to update scene"))?;

        Ok(GraphQLScene::from(updated_scene))
    }

    /// Spec 022 (FR-007, FR-019). See `update_scene_hidden_impl`.
    async fn update_scene_hidden(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        hidden: bool,
    ) -> GraphQLResult<GraphQLScene> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        update_scene_hidden_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            scene_id,
            hidden,
        )
        .await
    }

    /// Playtest 2026-09-10 P9: set a scene bright, dim or dark. See
    /// `update_scene_ambient_light_impl`.
    async fn update_scene_ambient_light(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        ambient_light: String,
    ) -> GraphQLResult<GraphQLScene> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        update_scene_ambient_light_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            scene_id,
            ambient_light,
        )
        .await
    }

    /// Spec 022 (FR-002a/FR-002b/FR-002c, ADR-046). See `launch_scene_impl`.
    async fn launch_scene(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        scene_id: uuid::Uuid,
    ) -> GraphQLResult<GraphQLWorld> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        launch_scene_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            scene_id,
        )
        .await
    }

    async fn delete_scene(&self, ctx: &Context<'_>, scene_id: uuid::Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = async {
            // 🔐 Deleting a *scene* is a content act and follows the world
            // role. Deleting the *world* — and every other world-level
            // right — stays Owner-only and is gated elsewhere; a GM gains
            // nothing here beyond authority over the content of the world
            // they are running.
            if !crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id).await? {
                // Same answer an unauthorized caller got before: nothing
                // was deleted.
                return Ok(0);
            }
            refuse_scene_if_paused_pg(&mut conn, scene_id).await?;

            sqlx::query!("DELETE FROM scenes WHERE scene_id = $1", scene_id)
                .execute(&mut *conn)
                .await
                .map(|done| done.rows_affected())
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete scene"))?;

        Ok(deleted > 0)
    }

    // NOTE: scene-scoped token mutations (create_token/update_token/delete_token) live in
    // `mutations_tokens::TokenMutation` — that replaces an earlier `upsert_token`/`delete_token`
    // pair that lived here with no scene-ownership check at all. See TokenMutation for the
    // ownership-enforced, NOTIFY-synced replacement.

    async fn update_fog_mask(
        &self,
        ctx: &Context<'_>,
        input: GraphQLUpdateFogMaskInput,
    ) -> GraphQLResult<GraphQLFogMask> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;

        // Fog is what a Game Master uses to decide what a table can see, and
        // it had **no membership check at all** — any signed-in user could
        // write a mask onto any scene by naming its id. Reveal is the
        // dangerous direction: an attacker could uncover a map the GM was
        // deliberately keeping hidden, which is a spoiler at best and, on a
        // scene built around a secret, the whole session.
        let scene_id = input.scene_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let permitted = crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id)
            .await
            .unwrap_or(false);
        if !permitted {
            return Err(Error::new("Forbidden"));
        }

        refuse_scene_if_paused_pg(&mut conn, scene_id).await?;
        let now = Utc::now().naive_utc();

        let scene_id = input.scene_id;
        let requested_level = input.level_id;
        let bitmap_data_base64 = input.bitmap_data_base64;
        let width = input.width;
        let height = input.height;

        let updated_fog_mask = async {
            let bitmap_bytes = base64::engine::general_purpose::STANDARD
                .decode(&bitmap_data_base64)
                .map_err(|_| sqlx::Error::RowNotFound)?;

            // Fog is one mask per level. A level named here must be one of
            // this scene's; none named means the entry level, which is what
            // every scene's fog was before a scene had more than one floor.
            let level_id = match requested_level {
                Some(level) => {
                    sqlx::query_scalar!(
                        "SELECT level_id FROM scene_levels
                         WHERE level_id = $1 AND scene_id = $2 LIMIT 1",
                        level,
                        scene_id,
                    )
                    .fetch_one(&mut *conn)
                    .await?
                }
                None => crate::world::twins::entry_level(&mut conn, scene_id).await?,
            };

            sqlx::query_as!(
                crate::models::FogMask,
                "INSERT INTO fog_masks (fog_id, scene_id, level_id, bitmap_data, version, width,
                     height, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 1, $5, $6, $7, $8, $8)
                 ON CONFLICT (scene_id, level_id) DO UPDATE SET
                     bitmap_data = EXCLUDED.bitmap_data,
                     version = fog_masks.version + 1,
                     width = EXCLUDED.width,
                     height = EXCLUDED.height,
                     updated_by = EXCLUDED.updated_by,
                     updated_at = EXCLUDED.updated_at
                 RETURNING fog_id, scene_id, bitmap_data, version, width, height, updated_by,
                           created_at, updated_at, level_id",
                uuid::Uuid::now_v7(),
                scene_id,
                level_id,
                bitmap_bytes,
                width,
                height,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await
        }
        .await
        .map_err(|_| Error::new("Failed to update fog mask"))?;

        Ok(GraphQLFogMask::from(updated_fog_mask))
    }
}

/// Stores a scene summary's `[[links]]` as its writer sees them.
///
/// Through `markdown::links::save_links`, which is area C's and has no sqlx
/// twin yet: it resolves titles against the writer's whole view of the world
/// (reveals, secrets, held characters), and a copy of that here would be a
/// second implementation of who sees what. So it keeps a Diesel connection
/// of its own. It was never inside a transaction with the scene's update
/// (TODO(109): switch to area C's twin when it lands, T031).
async fn save_scene_links(
    state: &AppState,
    world_id: uuid::Uuid,
    scene_id: uuid::Uuid,
    text: String,
    user_id: uuid::Uuid,
    is_admin: bool,
) -> Result<(), sqlx::Error> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        crate::markdown::links::save_links(
            &mut conn,
            world_id,
            crate::markdown::links::LinkSource::Scene(scene_id),
            &text,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
        )
    })
    .await
    .map_err(|e| sqlx::Error::Protocol(e.to_string()))?
    .map_err(|e| sqlx::Error::Protocol(e.to_string()))
}

// Query structs moved to queries modules (Phase 4.9.Z Step 5)
