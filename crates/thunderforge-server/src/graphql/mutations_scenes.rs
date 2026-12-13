//! Creating, changing, hiding and launching a scene.

use async_graphql::{Context, Error, Result as GraphQLResult};

use super::*;
use crate::play_pause::gate::{refusal_or, refuse_if_paused, refuse_scene_if_paused};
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
    use crate::schema::scenes;
    use diesel::prelude::*;

    let mut lookup_conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = tokio::task::spawn_blocking(move || {
        scenes::table
            .filter(scenes::scene_id.eq(scene_id))
            .select(scenes::world_id)
            .first::<uuid::Uuid>(&mut lookup_conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Scene not found"))?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may change a scene's visibility",
        ));
    }

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused(&mut conn, world_id)?;
    let updated_scene = tokio::task::spawn_blocking(move || {
        diesel::update(scenes::table.filter(scenes::scene_id.eq(scene_id)))
            .set(scenes::hidden.eq(hidden))
            .returning(crate::models::Scene::as_returning())
            .get_result(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
    use crate::schema::scenes;
    use diesel::prelude::*;

    let level = ambient_light.trim().to_ascii_lowercase();
    if !AMBIENT_LEVELS.contains(&level.as_str()) {
        return Err(Error::new("A scene's light is bright, dim or dark"));
    }

    let mut lookup_conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = tokio::task::spawn_blocking(move || {
        scenes::table
            .filter(scenes::scene_id.eq(scene_id))
            .select(scenes::world_id)
            .first::<uuid::Uuid>(&mut lookup_conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|_| Error::new("Scene not found"))?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may change a scene's light",
        ));
    }

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused(&mut conn, world_id)?;
    let updated_scene = tokio::task::spawn_blocking(move || {
        conn.transaction::<_, diesel::result::Error, _>(|conn| {
            let scene = diesel::update(scenes::table.filter(scenes::scene_id.eq(scene_id)))
                .set(scenes::ambient_light.eq(&level))
                .returning(crate::models::Scene::as_returning())
                .get_result(conn)?;
            crate::world_events::record_world_event(
                conn,
                world_id,
                crate::world_events::EVENT_CODE_SCENE_LIGHTING_CHANGED,
                Some(serde_json::json!({
                    "action": "changed",
                    "sceneId": scene_id.to_string(),
                    "ambientLight": level,
                })),
                user_id,
            )
            .map_err(|_| diesel::result::Error::RollbackTransaction)?;
            Ok(scene)
        })
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
    use crate::schema::{scenes, worlds};
    use diesel::prelude::*;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the DM (Owner or GM) may launch a scene"));
    }

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    // Spec 051: launching a scene is play.
    crate::play_pause::gate::refuse_if_paused(&mut conn, world_id)?;

    let updated_world = tokio::task::spawn_blocking(move || {
        // The scene must belong to this world — a GM of world A must
        // not be able to point world B's active scene at one of A's
        // scenes (FR-002b implicitly assumes same-world).
        let scene_world_id = scenes::table
            .filter(scenes::scene_id.eq(scene_id))
            .select(scenes::world_id)
            .first::<uuid::Uuid>(&mut conn)?;

        if scene_world_id != world_id {
            return Err(diesel::result::Error::RollbackTransaction);
        }

        let world = diesel::update(worlds::table.filter(worlds::id.eq(world_id)))
            .set(worlds::active_scene_id.eq(scene_id))
            .returning(World::as_returning())
            .get_result::<World>(&mut conn)?;

        crate::world_events::record_world_event(
            &mut conn,
            world_id,
            crate::world_events::EVENT_CODE_SCENE_LAUNCHED,
            Some(serde_json::json!({ "sceneId": scene_id.to_string() })),
            user_id,
        )
        .map_err(|_| diesel::result::Error::RollbackTransaction)?;

        Ok(world)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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

    let pool = state.db_pool.clone();
    let reloaded = tokio::task::spawn_blocking(move || {
        use crate::schema::scenes;
        use diesel::prelude::*;
        let mut conn = pool.get().map_err(|_| diesel::result::Error::NotFound)?;
        scenes::table
            .filter(scenes::scene_id.eq(scene_id))
            .select(crate::models::Scene::as_select())
            .first(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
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

        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        refuse_if_paused(&mut conn, input.world_id)?;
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

        let inserted_scene = tokio::task::spawn_blocking(move || {
            use crate::schema::{scenes, worlds};
            use diesel::prelude::*;

            // Spec 022 (FR-015): a scene that doesn't explicitly choose a
            // grid type inherits the world's configured default instead of
            // always defaulting to "square" — the world row is already the
            // source of truth for this, no separate lookup table needed.
            let grid_type = match explicit_grid_type {
                Some(gt) => gt,
                None => worlds::table
                    .filter(worlds::id.eq(world_id))
                    .select(worlds::default_scene_grid_type)
                    .first::<String>(&mut conn)
                    .unwrap_or_else(|_| "square".to_string()),
            };

            let new_scene = crate::models::Scene {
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
                owner_id: user_id,
                created_at: now,
                updated_at: now,
                background_image_path: None,
                background_asset_id: None,
                summary_markdown: None,
                summary_rendered_html: None,
                // Spec 022 (FR-003, Clarifications): every newly created
                // scene starts hidden regardless of caller input — there is
                // no `hidden` field on this input type by design, so a
                // GM must explicitly un-hide via `updateSceneHidden`.
                hidden: true,
                preview_asset_id: None,
                // The column's default: a new scene is lit as every scene
                // always has been, until a Game Master says otherwise.
                ambient_light: "bright".to_string(),
                time_of_day: None,
            };

            let values = (
                scenes::scene_id.eq(new_scene.scene_id),
                scenes::world_id.eq(new_scene.world_id),
                scenes::name.eq(&new_scene.name),
                scenes::description.eq(&new_scene.description),
                scenes::type_.eq(&new_scene.type_),
                scenes::grid_size.eq(new_scene.grid_size),
                scenes::grid_type.eq(&new_scene.grid_type),
                scenes::width.eq(new_scene.width),
                scenes::height.eq(new_scene.height),
                scenes::metadata.eq(&new_scene.metadata),
                scenes::owner_id.eq(new_scene.owner_id),
                scenes::created_at.eq(new_scene.created_at),
                scenes::updated_at.eq(new_scene.updated_at),
            );

            diesel::insert_into(scenes::table)
                .values(values)
                .returning(crate::models::Scene::as_returning())
                .get_result(&mut conn)
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let _now = Utc::now().naive_utc();

        let updated_scene = tokio::task::spawn_blocking(move || {
            use crate::schema::scenes;
            use diesel::prelude::*;

            // 🔐 A scene is content, so editing one follows the world role:
            // the Owner and any GM, not just whoever created the scene.
            // `updateSceneHidden` and `launchScene` next door already gate
            // this way — a GM who could hide and launch a scene but not
            // rename it was the inconsistency, not the fix.
            if !crate::auth::world_membership::is_dm_of_scene(
                &mut conn, user_id, is_admin, scene_id,
            )? {
                return Err(diesel::result::Error::NotFound);
            }
            refuse_scene_if_paused(&mut conn, scene_id)?;

            // Spec 022 (FR-006): summaryRenderedHtml is derived from
            // summaryMarkdown at write time (not on read, unlike lore
            // entries — scenes have no `[[link]]` resolution need, so
            // there's no staleness concern to justify computing it lazily).
            let summary_rendered_html = input
                .summary_markdown
                .as_deref()
                .map(crate::markdown::render_to_safe_html);
            // Spec 105 (T062): the summary's `[[links]]`, as its writer sees.
            if let Some(text) = input.summary_markdown.as_deref() {
                let world_id: uuid::Uuid = scenes::table
                    .find(scene_id)
                    .select(scenes::world_id)
                    .first(&mut conn)?;
                crate::markdown::links::save_links(
                    &mut conn,
                    world_id,
                    crate::markdown::links::LinkSource::Scene(scene_id),
                    text,
                    crate::auth::viewer::Viewer::caller(user_id, is_admin),
                )?;
            }

            let update_data = crate::models::SceneUpdate {
                name: input.name,
                description: input.description,
                grid_size: input.grid_size,
                grid_type: input.grid_type,
                width: input.width,
                height: input.height,
                metadata: input.metadata.map(|j| j.0),
                summary_markdown: input.summary_markdown,
                summary_rendered_html,
                hidden: None,
                preview_asset_id: None,
            };

            diesel::update(scenes::table.filter(scenes::scene_id.eq(scene_id)))
                .set(update_data)
                .returning(crate::models::Scene::as_returning())
                .get_result(&mut conn)
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|e| refusal_or(e, "Failed to update scene"))?;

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
        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = tokio::task::spawn_blocking(move || {
            use crate::schema::scenes;
            use diesel::prelude::*;

            // 🔐 Deleting a *scene* is a content act and follows the world
            // role. Deleting the *world* — and every other world-level
            // right — stays Owner-only and is gated elsewhere; a GM gains
            // nothing here beyond authority over the content of the world
            // they are running.
            if !crate::auth::world_membership::is_dm_of_scene(
                &mut conn, user_id, is_admin, scene_id,
            )? {
                // Same answer an unauthorized caller got before: nothing
                // was deleted.
                return Ok(0);
            }
            refuse_scene_if_paused(&mut conn, scene_id)?;

            diesel::delete(scenes::table.filter(scenes::scene_id.eq(scene_id))).execute(&mut conn)
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|e| refusal_or(e, "Failed to delete scene"))?;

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
        {
            let mut gate = state
                .db_pool
                .get()
                .map_err(|_| Error::new("Failed to get DB connection"))?;
            let permitted = tokio::task::spawn_blocking(move || {
                crate::auth::world_membership::is_dm_of_scene(
                    &mut gate, user_id, is_admin, scene_id,
                )
            })
            .await
            .map_err(|_| Error::new("Failed to spawn blocking task"))?
            .unwrap_or(false);
            if !permitted {
                return Err(Error::new("Forbidden"));
            }
        }

        let mut conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        refuse_scene_if_paused(&mut conn, scene_id)?;
        let now = Utc::now().naive_utc();

        let scene_id = input.scene_id;
        let requested_level = input.level_id;
        let bitmap_data_base64 = input.bitmap_data_base64;
        let width = input.width;
        let height = input.height;

        let updated_fog_mask = tokio::task::spawn_blocking(move || {
            use crate::schema::fog_masks;
            use diesel::prelude::*;

            let bitmap_bytes = base64::engine::general_purpose::STANDARD
                .decode(&bitmap_data_base64)
                .map_err(|_| DieselError::NotFound)?;

            // Fog is one mask per level. A level named here must be one of
            // this scene's; none named means the entry level, which is what
            // every scene's fog was before a scene had more than one floor.
            let level_id = match requested_level {
                Some(level) => crate::schema::scene_levels::table
                    .filter(crate::schema::scene_levels::level_id.eq(level))
                    .filter(crate::schema::scene_levels::scene_id.eq(scene_id))
                    .select(crate::schema::scene_levels::level_id)
                    .first::<uuid::Uuid>(&mut conn)?,
                None => crate::auth::level_visibility::entry_level(&mut conn, scene_id)?,
            };

            diesel::insert_into(fog_masks::table)
                .values((
                    fog_masks::fog_id.eq(uuid::Uuid::now_v7()),
                    fog_masks::scene_id.eq(scene_id),
                    fog_masks::level_id.eq(level_id),
                    fog_masks::bitmap_data.eq(&bitmap_bytes),
                    fog_masks::version.eq(1),
                    fog_masks::width.eq(width),
                    fog_masks::height.eq(height),
                    fog_masks::updated_by.eq(user_id),
                    fog_masks::created_at.eq(now),
                    fog_masks::updated_at.eq(now),
                ))
                .on_conflict((fog_masks::scene_id, fog_masks::level_id))
                .do_update()
                .set((
                    fog_masks::bitmap_data.eq(&bitmap_bytes),
                    fog_masks::version.eq(fog_masks::version + 1),
                    fog_masks::width.eq(width),
                    fog_masks::height.eq(height),
                    fog_masks::updated_by.eq(user_id),
                    fog_masks::updated_at.eq(now),
                ))
                .returning(crate::models::FogMask::as_returning())
                .get_result(&mut conn)
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to update fog mask"))?;

        Ok(GraphQLFogMask::from(updated_fog_mask))
    }
}

// Query structs moved to queries modules (Phase 4.9.Z Step 5)
