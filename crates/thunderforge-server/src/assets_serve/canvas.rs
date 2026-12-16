//! Spec 002 gap fix: `uploadCanvasImage`/`save_background_image` write
//! canvas image assets to RustFS, but nothing ever served them back to a
//! browser — RustFS is private, per-campaign-scoped storage (FR-014), so
//! a raw RustFS URL is never handed to a client, and no proxy route
//! existed to authenticate a read and stream the bytes through. Found
//! while wiring `AssetPasteTool` end-to-end for T023/T024/T030 (spec
//! 002's paste-to-canvas e2e coverage) — without this, a pasted image
//! uploads successfully but can never actually render on anyone's
//! canvas, defeating the entire feature.
//!
//! `GET /canvas-assets/{asset_id}` mirrors `map_import.rs`'s
//! `/scenes/{scene_id}/import/uvtt`: authenticated via the same
//! `auth_middleware::require_authenticated_user` layer (see
//! `main.rs`), looks up the asset's owning world, authorizes via
//! `require_world_member` (FR-014, FR-019 — the same rule
//! `canvasImageAssetsForScene` enforces), then streams the object's
//! bytes from RustFS using a single-object-scoped, server-held
//! `read_object` credential (never exposed to the client — the browser
//! only ever talks to this route, never to RustFS directly).
//!
//! # Scene visibility (spec 028, T045c)
//!
//! World membership was, for a while, the *whole* of the check here, and
//! that was one rule short. `world_sync_plan` drops assets attached to a
//! hidden scene before a player's plan is built, so a player is never told
//! those assets exist — but nothing stopped a player who learned an id
//! another way from asking this route for the bytes directly. The plan was
//! enforcing a rule the bytes did not have.
//!
//! Both now ask `auth::scene_visibility`, which states the rule once.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::world_membership::WorldMembershipError;
use crate::auth_middleware::AuthenticatedUser;
use crate::state::AppState;
use crate::storage::rustfs::RustFsConfig;

pub fn router() -> Router<AppState> {
    Router::new().route("/canvas-assets/{asset_id}", get(serve_canvas_asset))
}

/// Splits an optional image extension off the `{asset_id}` path segment.
///
/// The segment is accepted bare (`<uuid>`) or with an image extension
/// (`<uuid>.webp`). Every object this route serves is WebP regardless of
/// what was uploaded (`transcode_to_webp`), which is why the response's
/// Content-Type is unconditionally `image/webp` below — the extension only
/// makes the URL self-describing to the engine's asset pipeline.
///
/// Anything else — notably `<uuid>.meta` — is rejected with `None` so the
/// caller 404s. That case is load-bearing, not defensive: Bevy's
/// `AssetServer` runs with `AssetMetaCheck::Always`, so every
/// `asset_server.load("…/<uuid>.webp")` first requests
/// `…/<uuid>.webp.meta`. Serving image bytes for that request would hand
/// Bevy a "meta file" it then fails to parse as RON, failing the load;
/// a 404 is what makes it fall back to the default meta and proceed.
pub(crate) fn parse_asset_id(segment: &str) -> Option<Uuid> {
    const IMAGE_EXTENSIONS: [&str; 2] = ["webp", "png"];

    let id = match segment.split_once('.') {
        None => segment,
        Some((id, ext)) if IMAGE_EXTENSIONS.contains(&ext) => id,
        Some(_) => return None,
    };
    Uuid::parse_str(id).ok()
}

async fn serve_canvas_asset(
    State(state): State<AppState>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    headers: HeaderMap,
    Path(asset_segment): Path<String>,
) -> Response {
    let user_id = auth_user.user_id;
    let is_admin = auth_user.is_admin;

    let Some(asset_id) = parse_asset_id(&asset_segment) else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };

    let mut conn = match crate::db::acquire(&state.pg).await {
        Ok(conn) => conn,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "database unavailable").into_response();
        }
    };

    let lookup = sqlx::query!(
        "SELECT world_id, scene_id, storage_path FROM canvas_image_assets
         WHERE asset_id = $1 LIMIT 1",
        asset_id
    )
    .fetch_optional(&mut *conn)
    .await;

    let Ok(Some(row)) = lookup else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };
    let (world_id, scene_id, storage_path) = (row.world_id, row.scene_id, row.storage_path);

    // FR-014, FR-019: same authorization rule as canvasImageAssetsForScene.
    // Membership first (FR-014, FR-019), then scene visibility (T045c). Both
    // run on the one connection: the second question is only ever asked of
    // someone the first already admitted.
    let authz = async {
        let role = crate::world::twins::require_world_member(&mut conn, user_id, world_id).await?;
        let is_dm = thunderforge_authz::Actor {
            role: thunderforge_authz::Role::from_stored(&role),
            is_site_admin: is_admin,
        }
        .runs_the_world();
        let visible = asset_scene_visible_pg(&mut conn, is_dm, scene_id)
            .await
            .map_err(|e| WorldMembershipError::Database(e.to_string()))?;
        // Scene levels: a floor's background is readable exactly when the
        // floor is. Refused the same way as a hidden scene's, below.
        let visible = visible
            && asset_level_readable_pg(&mut conn, user_id, is_dm, asset_id)
                .await
                .map_err(|e| WorldMembershipError::Database(e.to_string()))?;
        Ok::<bool, WorldMembershipError>(visible)
    }
    .await;
    drop(conn);
    match authz {
        Ok(true) => {}
        // T045c: the asset hangs off a scene this caller cannot see. Answered
        // as 404 rather than 403, and worded exactly like an unknown id,
        // because the two must be indistinguishable — the same reason
        // `ability_impl` refuses to tell a non-DM that a hidden ability
        // exists. A 403 here would confirm the asset is real, which is most
        // of what an id-guessing probe wants to learn.
        Ok(false) => {
            return (StatusCode::NOT_FOUND, "asset not found").into_response();
        }
        Err(WorldMembershipError::NotAMember) => {
            return (StatusCode::FORBIDDEN, "not a member of this world").into_response();
        }
        _ => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "authorization check failed",
            )
                .into_response();
        }
    }

    let cfg = RustFsConfig::resolve(&state).await;
    let extra = [
        (header::CONTENT_TYPE, "image/webp"),
        (header::CACHE_CONTROL, "private, max-age=3600"),
    ];
    match super::ranged::serve(&cfg, &storage_path, &headers, &extra).await {
        Ok(response) => response,
        Err(e) => {
            eprintln!("[canvas-assets] failed to read {storage_path}: {e}");
            (
                StatusCode::BAD_GATEWAY,
                "failed to fetch asset from storage",
            )
                .into_response()
        }
    }
}

/// `auth::scene_visibility::asset_scene_visible` through sqlx (area E's
/// twin of another area's read, for this route and `actor.rs`).
///
/// The takedown question goes through `moderation::effective_status_pg`, the
/// same rule `effective_status` wraps (it may restore a forwarded case lazily, and
/// a copy of that here would be a second implementation of it).
pub(crate) async fn asset_scene_visible_pg(
    conn: &mut PgConnection,
    is_dm: bool,
    scene_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let Some(scene_id) = scene_id else {
        return Ok(true);
    };
    // Before the DM short-circuit, deliberately: a takedown binds the owner
    // too.
    let entity = crate::graphql::types::ModerationEntityType::Scene.as_db_str();
    // On the caller's connection: the route still holds it, and a second
    // checkout here waits on itself under load (spec 109 T043).
    if crate::moderation::effective_status_pg(&mut *conn, entity, scene_id)
        .await
        .map_err(|_| sqlx::Error::Protocol("Failed to load moderation status".into()))?
        .is_some()
    {
        return Ok(false);
    }
    if is_dm {
        return Ok(true);
    }
    let row = sqlx::query!(
        "SELECT s.hidden, w.active_scene_id
         FROM scenes s INNER JOIN worlds w ON w.id = s.world_id
         WHERE s.scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await?;

    // A scene id matching no row answers `false`, the safe way to be wrong
    // about a dangling reference.
    Ok(match row {
        Some(row) => thunderforge_authz::scene_visible(
            is_dm,
            thunderforge_authz::Scene {
                hidden: row.hidden,
                is_world_active_scene: row.active_scene_id == Some(scene_id),
            },
        ),
        None => false,
    })
}

/// `auth::level_visibility::asset_level_readable` through sqlx (a twin of
/// another area's read, built on `world::twins::readable_levels`).
pub(crate) async fn asset_level_readable_pg(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_gm: bool,
    asset_id: Uuid,
) -> Result<bool, sqlx::Error> {
    if is_gm {
        return Ok(true);
    }
    let floors = sqlx::query!(
        "SELECT level_id, scene_id FROM scene_levels WHERE background_asset_id = $1",
        asset_id
    )
    .fetch_all(&mut *conn)
    .await?;
    if floors.is_empty() {
        return Ok(true);
    }
    for floor in floors {
        if crate::world::twins::readable_levels(conn, user_id, false, floor.scene_id)
            .await?
            .contains(&floor.level_id)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
pub(crate) mod tests {
    //! Integration tests against a real Postgres (DATABASE_URL) and a real
    //! RustFS (`docker compose up -d rustfs`) — no mocks, mirrors
    //! `graphql::mutations_assets::tests`'s convention.

    use super::*;
    use crate::graphql::mutations_assets::{GraphQLCanvasImageAssetKind, upload_canvas_image_impl};
    use crate::test_support::pg::*;
    use crate::test_support::{test_app_state, tiny_png_bytes};
    use axum::body::to_bytes;
    use axum::extract::{Extension, Path, State};

    pub(crate) fn fake_auth_user(user_id: Uuid) -> AuthenticatedUser {
        AuthenticatedUser {
            user_id,
            session_id: Uuid::now_v7(),
            expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
            is_admin: false,
            role: "Player".to_string(),
            disabled: false,
        }
    }

    /// A world member can fetch an asset that belongs to their world; the
    /// bytes served back are exactly what was uploaded (transcoded to WebP).
    #[tokio::test]
    async fn serve_canvas_asset_returns_bytes_for_authorized_world_member() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(owner_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should be readable");
        assert!(!body.is_empty(), "served asset bytes should not be empty");
    }

    /// Spec 109 T043: serving finishes on a pool of one connection. The
    /// scene's takedown status is read on the connection the route already
    /// holds; a second checkout would wait on itself under load, and the
    /// route would answer 500 "authorization check failed" instead.
    #[tokio::test]
    async fn serve_canvas_asset_answers_on_a_pool_of_one_connection() {
        let mut state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        state.pg = crate::test_support::pool_of_one();
        for (who, expected) in [
            (owner_id, StatusCode::OK),
            // The scene is not the one being played: hidden from a player.
            (player_id, StatusCode::NOT_FOUND),
        ] {
            let response = serve_canvas_asset(
                State(state.clone()),
                Extension(fake_auth_user(who)),
                HeaderMap::new(),
                Path(asset.asset_id.to_string()),
            )
            .await;
            assert_eq!(response.status(), expected);
        }
    }

    /// A user who is not a member of the asset's world is rejected, even
    /// though the asset exists (FR-014/FR-019 parity with
    /// `canvasImageAssetsForScene`).
    #[tokio::test]
    async fn serve_canvas_asset_rejects_non_world_member() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let outsider_id = insert_test_user(&mut conn);

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(outsider_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    /// The `{asset_id}` segment parses bare and with an image extension,
    /// but a `.meta` probe (which Bevy issues before every image load) is
    /// rejected so the route 404s and Bevy falls back to its default meta.
    #[test]
    fn parse_asset_id_accepts_image_extensions_and_rejects_meta() {
        let id = Uuid::now_v7();

        assert_eq!(parse_asset_id(&id.to_string()), Some(id));
        assert_eq!(parse_asset_id(&format!("{id}.webp")), Some(id));
        assert_eq!(parse_asset_id(&format!("{id}.png")), Some(id));

        assert_eq!(parse_asset_id(&format!("{id}.webp.meta")), None);
        assert_eq!(parse_asset_id(&format!("{id}.meta")), None);
        assert_eq!(parse_asset_id("not-a-uuid.webp"), None);
    }

    /// T045c: a player member is refused the bytes of an asset attached to a
    /// scene they cannot see — and refused *indistinguishably* from an asset
    /// that does not exist, so ids cannot be probed for existence.
    ///
    /// `scenes.hidden` defaults to **true** (spec 022), so `insert_test_scene`
    /// produces a hidden scene without saying so. That default is why the
    /// reveal in the next test is the control: without it, a green result here
    /// could just as well mean the player was refused for not being a member.
    #[tokio::test]
    async fn serve_canvas_asset_hides_a_hidden_scenes_asset_from_a_player() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let hidden = serve_canvas_asset(
            State(state.clone()),
            Extension(fake_auth_user(player_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;
        assert_eq!(
            hidden.status(),
            StatusCode::NOT_FOUND,
            "a player must not be served art from a scene they cannot see"
        );

        // The GM of the same world may have it: the refusal is about scene
        // visibility, not about the asset being unreachable to everyone.
        let as_gm = serve_canvas_asset(
            State(state.clone()),
            Extension(fake_auth_user(owner_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;
        assert_eq!(
            as_gm.status(),
            StatusCode::OK,
            "the GM sees their own scene"
        );

        // Indistinguishable from an unknown id, body included — a 403, or a
        // different message, would confirm to a probe that the asset is real.
        let unknown = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(player_id)),
            HeaderMap::new(),
            Path(Uuid::now_v7().to_string()),
        )
        .await;
        assert_eq!(unknown.status(), hidden.status());
        let hidden_body = to_bytes(hidden.into_body(), usize::MAX).await.unwrap();
        let unknown_body = to_bytes(unknown.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            hidden_body, unknown_body,
            "hidden and nonexistent must be indistinguishable, or ids can be probed"
        );
    }

    /// The control for the test above: reveal the scene and the same player,
    /// the same asset id and the same route now answer with the bytes. This is
    /// what proves the 404 above was `scenes.hidden` and nothing else.
    #[tokio::test]
    async fn serve_canvas_asset_serves_a_revealed_scenes_asset_to_a_player() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let revealed = sqlx::query!(
            "UPDATE scenes SET hidden = false WHERE scene_id = $1",
            scene_id
        )
        .execute(&state.pg)
        .await
        .expect("revealing the scene should succeed")
        .rows_affected();
        assert_eq!(revealed, 1, "the reveal must actually have updated a row");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(player_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert!(!body.is_empty(), "served asset bytes should not be empty");
    }

    /// A world-scoped asset — `scene_id IS NULL` — belongs to no scene and so
    /// has no scene visibility to inherit. Any member may read it. Without
    /// this case the visibility check could be written as "deny unless a
    /// visible scene says otherwise" and pass every other test here while
    /// silently breaking every asset that is not attached to a scene.
    #[tokio::test]
    async fn serve_canvas_asset_serves_a_world_scoped_asset_to_a_player() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        // Uploaded against a scene (the only path that writes real bytes to
        // RustFS), then detached — the upload API has no world-scoped mode.
        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let detached = sqlx::query!(
            "UPDATE canvas_image_assets SET scene_id = NULL WHERE asset_id = $1",
            asset.asset_id
        )
        .execute(&state.pg)
        .await
        .expect("detaching the asset should succeed")
        .rows_affected();
        assert_eq!(detached, 1, "the detach must actually have updated a row");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(player_id)),
            HeaderMap::new(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        assert_eq!(
            response.status(),
            StatusCode::OK,
            "a world-scoped asset is visible to any member"
        );
    }

    /// A nonexistent asset id returns 404, not a 500 or an authorization
    /// error — the not-found check happens before any authz lookup.
    #[tokio::test]
    async fn serve_canvas_asset_returns_not_found_for_unknown_asset() {
        let state = test_app_state();
        let mut conn = test_db();
        let user_id = insert_test_user(&mut conn);

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(user_id)),
            HeaderMap::new(),
            Path(Uuid::now_v7().to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    /// Spec 080 T014: a member asking for a range gets exactly those bytes,
    /// with the route's own type and caching kept.
    #[tokio::test]
    async fn a_member_asking_for_a_range_gets_a_part() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(owner_id)),
            super::super::ranged::first_ten_bytes(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        let h = response.headers();
        assert_eq!(h[header::CONTENT_TYPE], "image/webp");
        assert_eq!(h[header::CACHE_CONTROL], "private, max-age=3600");
        assert!(
            h[header::CONTENT_RANGE]
                .to_str()
                .unwrap()
                .starts_with("bytes 0-9/")
        );
        assert!(h.get(header::ETAG).is_some());
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.len(), 10);
    }

    /// Spec 080 T028 (SC-006): a range changes nothing about who is refused,
    /// and the refusal says nothing about the file.
    #[tokio::test]
    async fn a_range_from_a_non_member_is_refused_without_a_hint() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let outsider_id = insert_test_user(&mut conn);
        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await
        .expect("upload should succeed");

        let response = serve_canvas_asset(
            State(state),
            Extension(fake_auth_user(outsider_id)),
            super::super::ranged::first_ten_bytes(),
            Path(asset.asset_id.to_string()),
        )
        .await;

        super::super::ranged::assert_refused_without_leak(&response, StatusCode::FORBIDDEN);
    }
}
