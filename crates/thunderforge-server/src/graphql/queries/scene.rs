//! Scene queries for loading scenes, tokens, and fog masks.

use async_graphql::Context;

use crate::graphql::*;
use crate::mcp::directive::mcp;

/// Whether spec 015 has taken this scene down (T042).
///
/// Every read of a scene or of what is drawn on it asks, for every caller
/// including the scene's owner and the world's DM — the enforcement contract
/// the other moderated types keep. A scene has no detail page to put a
/// placeholder on, so a taken-down scene is absent rather than placeholder'd;
/// its owner reaches the counter-notice from their standing page, which lists
/// the strike by case.
async fn scene_taken_down(state: &AppState, scene_id: uuid::Uuid) -> GraphQLResult<bool> {
    Ok(crate::moderation::effective_status(
        state,
        crate::graphql::types::ModerationEntityType::Scene.as_db_str(),
        scene_id,
    )
    .await?
    .is_some())
}

/// Testable core of `SceneQuery::scenes` (see `actor.rs`'s `_impl`
/// convention).
pub async fn scenes_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    world_id: uuid::Uuid,
) -> GraphQLResult<Vec<crate::models::Scene>> {
    // 🔐 SECURITY: Verify user has access to this world before returning scenes
    require_visible_world(state, user_id, is_admin, world_id).await?;

    // Spec 022 (FR-008/FR-009): GM/Owner see every scene, hidden or not;
    // everyone else only sees non-hidden scenes — mirrors the
    // GM-vs-player branching already used for `shapes.visible_to_players`.
    let is_dm =
        crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await?;

    let rows = sqlx::query_as!(
        crate::models::Scene,
        r#"SELECT scene_id, world_id, name, description, type AS type_, grid_size, grid_type,
                width, height, metadata, owner_id, created_at, updated_at,
                background_image_path, background_asset_id, summary_markdown,
                summary_rendered_html, hidden, preview_asset_id, ambient_light, time_of_day
           FROM scenes
           WHERE world_id = $1 AND ($2 OR hidden = false)"#,
        world_id,
        is_dm,
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load scenes"))?;

    // Spec 015 T042: a list excludes a taken-down scene entirely, DM or not.
    crate::moderation::filter_visible(
        state,
        crate::graphql::types::ModerationEntityType::Scene.as_db_str(),
        rows,
        |scene| scene.scene_id,
    )
    .await
}

/// Testable core of `SceneQuery::scene`.
pub async fn scene_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    scene_id: uuid::Uuid,
) -> GraphQLResult<Option<crate::models::Scene>> {
    // 🔐 SECURITY: Get the world_id from the scene, then verify access
    let world_id = get_world_id_from_scene(state, scene_id).await?;
    if load_visible_world_by_id(state, user_id, is_admin, world_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }

    // Spec 015 T042: asked after access, so a stranger learns nothing new
    // about the scene by asking; answered as absence to everyone else.
    if scene_taken_down(state, scene_id).await? {
        return Ok(None);
    }

    // Spec 022 (FR-008): a non-GM caller must not be able to fetch a
    // hidden scene's detail even by guessing/bookmarking its URL — mirrors
    // `scenes_impl`'s list-level filtering.
    let is_dm =
        crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await?;

    // ...with one carve-out: the scene the world is *currently playing*.
    //
    // `hidden` is a rule about the scene table (FR-008's own words) — it
    // keeps a GM's unfinished prep out of the Scenes section so nothing is
    // spoiled. Launching a scene is the opposite act: it is the GM
    // deliberately putting that scene in front of everyone, and spec 022 is
    // explicit that Play "starts showing content as soon as a GM launches a
    // scene". Filtering it here anyway did not hide anything — a player
    // already loads its tokens, walls, lights and shapes, all of which gate
    // on world access rather than on `hidden` — it only withheld the scene's
    // own record, so a player's canvas got no map art and no grid while
    // being asked to play on it. A world's auto-created scene is hidden by
    // default (FR-003), so this was every player in every new world.
    //
    // Scoped to exactly one scene per world, chosen by the GM. Guessing a
    // different hidden scene's id still gets nothing.
    let active_scene_id = sqlx::query_scalar!(
        "SELECT active_scene_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load world"))?
    .flatten();
    let is_active_scene = active_scene_id == Some(scene_id);

    sqlx::query_as!(
        crate::models::Scene,
        r#"SELECT scene_id, world_id, name, description, type AS type_, grid_size, grid_type,
                width, height, metadata, owner_id, created_at, updated_at,
                background_image_path, background_asset_id, summary_markdown,
                summary_rendered_html, hidden, preview_asset_id, ambient_light, time_of_day
           FROM scenes
           WHERE scene_id = $1 AND ($2 OR hidden = false)
           LIMIT 1"#,
        scene_id,
        is_dm || is_active_scene,
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load scene"))
}

/// Testable core of `SceneQuery::shapes` — the GM-vs-player visibility
/// filter is the only real branching logic in this file.
pub async fn shapes_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    scene_id: uuid::Uuid,
    level_id: Option<uuid::Uuid>,
) -> GraphQLResult<Vec<crate::models::Shape>> {
    // 🔐 SECURITY: Get the world_id from the scene, then verify access
    let world_id = get_world_id_from_scene(state, scene_id).await?;
    require_visible_world(state, user_id, is_admin, world_id).await?;

    // Spec 015 T042: drawn scenery — text included — is the scene's content.
    if scene_taken_down(state, scene_id).await? {
        return Ok(Vec::new());
    }

    // DM-ness is resolved once, here, and moved into the blocking closure
    // below — the same shape `world_sync_plan` uses, and the reason this is
    // not an `is_dm_of_scene` call inside the closure: `world_id` is already
    // in hand and we are still in async context.
    //
    // It used to ask whether the caller *created* the scene. That made a
    // co-GM a player as far as shape visibility was concerned: they could
    // author on the scene but could not see the GM-only shapes already on
    // it, which is a worse failure than a plain refusal because it renders
    // silently.
    let is_dm =
        crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    async {
        // One level at a time, and only one this viewer may read.
        let Some(level_id) =
            crate::world::twins::level_for_read(&mut conn, user_id, is_dm, scene_id, level_id)
                .await?
        else {
            return Ok(Vec::new());
        };

        // The DM (world Owner or GM) sees every shape; anyone else only
        // sees shapes explicitly flagged visible to players.
        sqlx::query_as!(
            crate::models::Shape,
            "SELECT shape_id, scene_id, kind, geometry, text, style, visible_to_players,
                    metadata, created_by, updated_by, created_at, updated_at, level_id
             FROM shapes
             WHERE scene_id = $1 AND level_id = $2 AND ($3 OR visible_to_players = true)",
            scene_id,
            level_id,
            is_dm,
        )
        .fetch_all(&mut *conn)
        .await
    }
    .await
    .map_err(|_: sqlx::Error| Error::new("Failed to load shapes"))
}

#[derive(Default)]
pub struct SceneQuery;

#[async_graphql::Object]
impl SceneQuery {
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn scenes(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
    ) -> GraphQLResult<Vec<GraphQLScene>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        let scenes = scenes_impl(state, auth_user.user_id, auth_user.is_admin, world_id).await?;

        Ok(scenes.into_iter().map(GraphQLScene::from).collect())
    }

    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn scene(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
    ) -> GraphQLResult<Option<GraphQLScene>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        let scene = scene_impl(state, auth_user.user_id, auth_user.is_admin, scene_id).await?;

        Ok(scene.map(GraphQLScene::from))
    }

    async fn tokens(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        // The level to read. Omitted: the viewer's own — the entry level,
        // or the one their token stands on. A level the viewer may not read
        // is answered as empty.
        level_id: Option<uuid::Uuid>,
    ) -> GraphQLResult<Vec<GraphQLToken>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        // 🔐 SECURITY: Get the world_id from the scene, then verify access
        let world_id = get_world_id_from_scene(state, scene_id).await?;
        require_visible_world(state, auth_user.user_id, auth_user.is_admin, world_id).await?;
        if scene_taken_down(state, scene_id).await? {
            return Ok(Vec::new());
        }

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let read = async {
            let runs_the_world =
                crate::world::twins::is_dm_of_scene(&mut conn, user_id, is_admin, scene_id).await?;
            // One level at a time, and for a player only a level their own
            // token stands on: who is upstairs is not downstairs' business.
            let Some(level_id) = crate::world::twins::level_for_read(
                &mut conn,
                user_id,
                runs_the_world,
                scene_id,
                level_id,
            )
            .await?
            else {
                return Ok(None);
            };
            let rows = sqlx::query_as!(
                crate::models::Token,
                "SELECT token_id, scene_id, actor_id, x, y, rotation, scale, metadata, created_at,
                        updated_at, owner_user_id, is_primary, photo_url, token_type,
                        name_visible_to_players, linked, system_data, level_id
                 FROM tokens
                 WHERE scene_id = $1 AND level_id = $2",
                scene_id,
                level_id,
            )
            .fetch_all(&mut *conn)
            .await?;
            Ok::<_, sqlx::Error>(Some((rows, runs_the_world)))
        }
        .await
        .map_err(|_| Error::new("Failed to load tokens"))?;
        drop(conn);
        let Some((rows, runs_the_world)) = read else {
            return Ok(Vec::new());
        };

        // Playtest 2026-09-10 P1: a token with no photo of its own shows
        // its character's token art. This is the read the engine syncs
        // from, so it is the one that has to carry it.
        //
        // P7: and the read a player's canvas draws names from, so it is
        // the one that must not carry a name hidden from them.
        //
        // Spec 109: `token_art::tokens_with_art` is area E's and still
        // Diesel (it reads conditions and NPC visibility too), so it keeps a
        // Diesel connection of its own. TODO(109): its sqlx twin (T031).
        let mut art_conn = state
            .db_pool
            .get()
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let systems_dir = state.directories.systems_dir.clone();
        let tokens = tokio::task::spawn_blocking(move || {
            crate::graphql::token_art::tokens_with_art(
                &mut art_conn,
                rows,
                runs_the_world,
                &systems_dir,
            )
        })
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(|_| Error::new("Failed to load tokens"))?;

        Ok(tokens)
    }

    async fn fog_mask(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        // The level to read. Omitted: the viewer's own — the entry level,
        // or the one their token stands on. A level the viewer may not read
        // is answered as empty.
        level_id: Option<uuid::Uuid>,
    ) -> GraphQLResult<Option<GraphQLFogMask>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        // 🔐 SECURITY: Get the world_id from the scene, then verify access
        let world_id = get_world_id_from_scene(state, scene_id).await?;
        if load_visible_world_by_id(state, auth_user.user_id, auth_user.is_admin, world_id)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        if scene_taken_down(state, scene_id).await? {
            return Ok(None);
        }

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let fog_mask = async {
            // Fog is kept per level: what was explored upstairs says nothing
            // about the cellar.
            let Some(level_id) = crate::world::twins::level_for_viewer(
                &mut conn, user_id, is_admin, scene_id, level_id,
            )
            .await?
            else {
                return Ok(None);
            };
            sqlx::query_as!(
                crate::models::FogMask,
                "SELECT fog_id, scene_id, bitmap_data, version, width, height, updated_by,
                        created_at, updated_at, level_id
                 FROM fog_masks
                 WHERE scene_id = $1 AND level_id = $2
                 LIMIT 1",
                scene_id,
                level_id,
            )
            .fetch_optional(&mut *conn)
            .await
        }
        .await
        .map_err(|_: sqlx::Error| Error::new("Failed to load fog mask"))?;

        Ok(fog_mask.map(GraphQLFogMask::from))
    }

    async fn walls(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        // The level to read. Omitted: the viewer's own — the entry level,
        // or the one their token stands on. A level the viewer may not read
        // is answered as empty.
        level_id: Option<uuid::Uuid>,
    ) -> GraphQLResult<Vec<GraphQLWall>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        // 🔐 SECURITY: Get the world_id from the scene, then verify access
        let world_id = get_world_id_from_scene(state, scene_id).await?;
        require_visible_world(state, auth_user.user_id, auth_user.is_admin, world_id).await?;
        if scene_taken_down(state, scene_id).await? {
            return Ok(Vec::new());
        }

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let walls = async {
            let Some(level_id) = crate::world::twins::level_for_viewer(
                &mut conn, user_id, is_admin, scene_id, level_id,
            )
            .await?
            else {
                return Ok(Vec::new());
            };
            sqlx::query_as!(
                crate::models::Wall,
                "SELECT wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement,
                        door_state, metadata, created_by, updated_by, created_at, updated_at,
                        locked, secret, level_id
                 FROM walls
                 WHERE scene_id = $1 AND level_id = $2",
                scene_id,
                level_id,
            )
            .fetch_all(&mut *conn)
            .await
        }
        .await
        .map_err(|_: sqlx::Error| Error::new("Failed to load walls"))?;

        Ok(walls.into_iter().map(GraphQLWall::from).collect())
    }

    /// Returns all light sources for the scene. Light effects are
    /// player-visible by nature (FR-005) — there is no GM-only light data,
    /// so any authenticated scene participant may read this list.
    async fn light_sources(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        // The level to read. Omitted: the viewer's own — the entry level,
        // or the one their token stands on. A level the viewer may not read
        // is answered as empty.
        level_id: Option<uuid::Uuid>,
    ) -> GraphQLResult<Vec<GraphQLLightSource>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        // 🔐 SECURITY: Get the world_id from the scene, then verify access
        let world_id = get_world_id_from_scene(state, scene_id).await?;
        require_visible_world(state, auth_user.user_id, auth_user.is_admin, world_id).await?;
        if scene_taken_down(state, scene_id).await? {
            return Ok(Vec::new());
        }

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let lights = async {
            let Some(level_id) = crate::world::twins::level_for_viewer(
                &mut conn, user_id, is_admin, scene_id, level_id,
            )
            .await?
            else {
                return Ok(Vec::new());
            };
            sqlx::query_as!(
                crate::models::LightSource,
                "SELECT light_id, scene_id, x, y, radius, intensity, color, attached_token_id,
                        casts_shadows, metadata, created_by, updated_by, created_at, updated_at,
                        bright_radius, level_id
                 FROM light_sources
                 WHERE scene_id = $1 AND level_id = $2",
                scene_id,
                level_id,
            )
            .fetch_all(&mut *conn)
            .await
        }
        .await
        .map_err(|_: sqlx::Error| Error::new("Failed to load light sources"))?;

        Ok(lights.into_iter().map(GraphQLLightSource::from).collect())
    }

    /// Shapes drawn on a scene's canvas (native canvas authoring). Returns
    /// every shape to the scene owner/GM; returns only
    /// `visible_to_players = true` shapes to any other authenticated
    /// scene participant (FR-009: players never see GM-only shapes).
    async fn shapes(
        &self,
        ctx: &Context<'_>,
        scene_id: uuid::Uuid,
        // The level to read. Omitted: the viewer's own — the entry level,
        // or the one their token stands on. A level the viewer may not read
        // is answered as empty.
        level_id: Option<uuid::Uuid>,
    ) -> GraphQLResult<Vec<GraphQLShape>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;

        let shapes = shapes_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            scene_id,
            level_id,
        )
        .await?;

        Ok(shapes.into_iter().map(GraphQLShape::from).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{scene_impl, scenes_impl, shapes_impl};
    use crate::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    async fn insert_test_shape(
        pg: &sqlx::PgPool,
        scene_id: uuid::Uuid,
        owner_id: uuid::Uuid,
        visible_to_players: bool,
    ) -> uuid::Uuid {
        let id = uuid::Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO shapes (shape_id, scene_id, kind, geometry, visible_to_players,
                 created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 'rect', $3, $4, $5, $5, $6, $6)",
            id,
            scene_id,
            serde_json::json!({}),
            visible_to_players,
            owner_id,
            now,
        )
        .execute(pg)
        .await
        .expect("failed to insert test shape");
        id
    }

    /// A second scene in `world_id`: `insert_test_scene` always names its
    /// scene "Test Scene", which is unique per world.
    async fn insert_named_scene(
        pg: &sqlx::PgPool,
        world_id: uuid::Uuid,
        owner_id: uuid::Uuid,
        name: &str,
        hidden: bool,
    ) -> uuid::Uuid {
        let id = uuid::Uuid::now_v7();
        sqlx::query!(
            r#"INSERT INTO scenes (scene_id, world_id, name, "type", grid_size, grid_type,
                   width, height, owner_id, hidden)
               VALUES ($1, $2, $3, 'battlemap', 5, 'square', 100, 100, $4, $5)"#,
            id,
            world_id,
            name,
            owner_id,
            hidden,
        )
        .execute(pg)
        .await
        .unwrap();
        id
    }

    async fn hide_scene(pg: &sqlx::PgPool, scene_id: uuid::Uuid) {
        sqlx::query!(
            "UPDATE scenes SET hidden = true WHERE scene_id = $1",
            scene_id
        )
        .execute(pg)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn scenes_rejects_non_member_non_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let result = scenes_impl(&state, outsider_id, false, world_id).await;

        assert!(
            result.is_err(),
            "a user with no ownership or world_members row must not list a world's scenes"
        );
    }

    #[tokio::test]
    async fn scenes_returns_rows_for_the_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_scene(&mut conn, world_id, owner_id);
        drop(conn);

        let scenes = scenes_impl(&state, owner_id, false, world_id)
            .await
            .expect("owner should be able to list scenes");

        assert_eq!(scenes.len(), 1);
    }

    #[tokio::test]
    async fn scene_returns_none_for_non_member_non_owner_instead_of_erroring() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let outsider_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        drop(conn);

        let result = scene_impl(&state, outsider_id, false, scene_id)
            .await
            .expect("query itself should not error for a non-visible scene");

        assert!(
            result.is_none(),
            "a user with no ownership or world_members row must not see the scene"
        );
    }

    // ===== Spec 022: hidden-scene filtering (FR-008/FR-009) =====

    #[tokio::test]
    async fn scenes_excludes_hidden_scenes_for_a_non_dm_but_not_for_the_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        // insert_test_scene's raw insert relies on the `hidden` column's
        // DB default (true) — explicit here for clarity. It also always
        // names the scene "Test Scene" (unique per world), so the second
        // scene is inserted directly with a distinct name.
        let hidden_scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        drop(conn);
        hide_scene(&state.pg, hidden_scene_id).await;
        let visible_scene_id =
            insert_named_scene(&state.pg, world_id, owner_id, "Second Test Scene", false).await;

        let owner_scenes = scenes_impl(&state, owner_id, false, world_id)
            .await
            .expect("owner should be able to list scenes");
        assert_eq!(
            owner_scenes.len(),
            2,
            "GM/Owner must see hidden and visible scenes (FR-009)"
        );

        let player_scenes = scenes_impl(&state, player_id, false, world_id)
            .await
            .expect("player should be able to list scenes");
        assert_eq!(
            player_scenes.len(),
            1,
            "a non-DM must only see non-hidden scenes (FR-008)"
        );
        assert_eq!(player_scenes[0].scene_id, visible_scene_id);
    }

    #[tokio::test]
    async fn scene_by_id_is_hidden_from_a_non_dm_but_visible_to_the_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let hidden_scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        drop(conn);
        hide_scene(&state.pg, hidden_scene_id).await;

        let owner_result = scene_impl(&state, owner_id, false, hidden_scene_id)
            .await
            .expect("query should not error");
        assert!(
            owner_result.is_some(),
            "GM/Owner must be able to fetch a hidden scene's detail"
        );

        let player_result = scene_impl(&state, player_id, false, hidden_scene_id)
            .await
            .expect("query should not error");
        assert!(
            player_result.is_none(),
            "a non-DM must not be able to fetch a hidden scene's detail even by id (FR-008)"
        );
    }

    /// The carve-out, and its edge.
    ///
    /// Two hidden scenes in one world, one of them launched. The launched
    /// one must reach the player who is being asked to play on it — without
    /// it their canvas has no map art and no grid — and the other must stay
    /// exactly as hidden as it was, or "the active scene is readable" has
    /// quietly become "any hidden scene is readable". Asserting only the
    /// first half would pass on a change that removed the filter entirely.
    #[tokio::test]
    async fn a_player_may_read_the_scene_being_played_but_no_other_hidden_one() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        // Hidden is the default for a newly created scene (FR-003), which is
        // why this is the ordinary case rather than an exotic one.
        let played_scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        drop(conn);
        let prep_scene_id =
            insert_named_scene(&state.pg, world_id, owner_id, "Unfinished Prep", true).await;
        hide_scene(&state.pg, played_scene_id).await;
        sqlx::query!(
            "UPDATE worlds SET active_scene_id = $1 WHERE id = $2",
            played_scene_id,
            world_id,
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let played = scene_impl(&state, player_id, false, played_scene_id)
            .await
            .expect("query should not error");
        assert!(
            played.is_some(),
            "a player must be able to read the scene their world is playing, hidden or not",
        );

        let prep = scene_impl(&state, player_id, false, prep_scene_id)
            .await
            .expect("query should not error");
        assert!(
            prep.is_none(),
            "every other hidden scene must stay hidden from a player (FR-008)",
        );
    }

    /// Renamed from `shapes_returns_every_shape_to_the_scene_owner`: the
    /// fixture's `owner_id` is both the world's Owner and the scene's
    /// creator, and it is the *world role* that now decides what they see.
    #[tokio::test]
    async fn shapes_returns_every_shape_to_the_worlds_owner() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_shape(&state.pg, scene_id, owner_id, true).await;
        insert_test_shape(&state.pg, scene_id, owner_id, false).await;
        drop(conn);

        let shapes = shapes_impl(&state, owner_id, false, scene_id, None)
            .await
            .expect("owner should be able to list shapes");

        assert_eq!(
            shapes.len(),
            2,
            "the scene owner must see GM-only (not-visible-to-players) shapes too"
        );
    }

    /// A GM who did not create the scene still sees the GM-only shapes on
    /// it. This is the read side of the same break the content mutations
    /// had: `shapes_impl` asked whether the caller *created* the scene, so a
    /// co-GM could author shapes on a scene and not see the ones already
    /// there — a silent wrong answer rather than a refusal.
    #[tokio::test]
    async fn shapes_returns_every_shape_to_a_gm_who_did_not_create_the_scene() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let gm_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, gm_id, "GM");
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_shape(&state.pg, scene_id, owner_id, true).await;
        insert_test_shape(&state.pg, scene_id, owner_id, false).await;
        drop(conn);

        let shapes = shapes_impl(&state, gm_id, false, scene_id, None)
            .await
            .expect("a GM should be able to list shapes");

        assert_eq!(
            shapes.len(),
            2,
            "a GM must see GM-only shapes on a scene the Owner created"
        );
    }

    /// Renamed from `shapes_hides_gm_only_shapes_from_non_owner_participants`:
    /// what withholds the GM-only shapes is the caller's Player role, not
    /// the fact that they did not create the scene.
    #[tokio::test]
    async fn shapes_hides_gm_only_shapes_from_players() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let player_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        insert_test_shape(&state.pg, scene_id, owner_id, true).await;
        insert_test_shape(&state.pg, scene_id, owner_id, false).await;
        drop(conn);

        let shapes = shapes_impl(&state, player_id, false, scene_id, None)
            .await
            .expect("world member should be able to list shapes");

        assert_eq!(
            shapes.len(),
            1,
            "a Player must only see visible_to_players shapes (FR-009)"
        );
    }
}
