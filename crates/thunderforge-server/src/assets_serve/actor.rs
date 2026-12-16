//! Spec 031 (T069, FR-036): reading an actor's portrait and token image back.
//!
//! `mutations_actor_images.rs` writes the bytes into RustFS, which is private,
//! server-credentialled storage (ADR-039) — a client is never handed a RustFS
//! URL. `GET /actor-assets/{asset_id}` and `/thumb` mirror
//! `assets_serve/lore.rs` exactly: authenticated by the same
//! `auth_middleware::require_authenticated_user` layer in `main.rs`, then
//! authorized by the *actor's* own effective permission rather than by world
//! membership, so a picture is readable by precisely the people who may read
//! the actor it belongs to (Constitution Principle III).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::mutations_actor_images::ROLE_TOKEN;
use crate::graphql::types::ActorPermissionLevel;
use crate::state::AppState;
use crate::storage::rustfs::RustFsConfig;

pub fn router() -> Router<AppState> {
    Router::new()
        // `{asset_id}` may end in `.webp` or `.png`, as the canvas route's
        // may: the engine picks an image loader by extension, and a token's
        // art is loaded by the engine (playtest 2026-09-10 P1). Parsed by
        // `canvas::parse_asset_id`, so Bevy's `.meta` probe is a 404 here too.
        // The parameter keeps its name because the `/thumb` route shares the
        // segment, and the router refuses two names for one position.
        .route("/actor-assets/{asset_id}", get(serve_actor_asset))
        .route(
            "/actor-assets/{asset_id}/thumb",
            get(serve_actor_asset_thumbnail),
        )
}

/// RustFS object key for an actor image's full-size rendition — shared with
/// `mutations_actor_images.rs`, which writes this same key on upload.
pub fn actor_image_full_key(asset_id: Uuid) -> String {
    format!("actors/{asset_id}.webp")
}

/// RustFS object key for an actor image's thumbnail rendition.
pub fn actor_image_thumb_key(asset_id: Uuid) -> String {
    format!("actors/{asset_id}-thumb.webp")
}

/// Which actor an asset belongs to, and in which role.
///
/// The asset id alone carries no authority — the row is what says whose
/// picture this is, and therefore who may look at it.
async fn load_asset_owner(state: &AppState, asset_id: Uuid) -> Option<(Uuid, String)> {
    let row = sqlx::query!(
        "SELECT actor_id, role FROM world_actor_images WHERE asset_id = $1 LIMIT 1",
        asset_id
    )
    .fetch_optional(&state.pg)
    .await
    .ok()??;
    Some((row.actor_id, row.role))
}

/// Whether this caller can see a scene on which `actor_id` has a token.
///
/// Playtest 2026-09-10 P1. A token's art is on the map for everybody who can
/// see the token, and who can see the map is exactly what `scene_visibility`
/// decides — so a character's **token** image (never its portrait, never
/// anything else) is readable by anyone to whom a scene carrying that token is
/// visible, by the same rule the scene's own art follows. Without it, a player
/// looking at an NPC's token was refused the image and saw nothing at all where
/// the token stood.
///
/// A membership refusal or a database error on one world is a `false` for
/// that world, not an error: the safe way to be wrong is to show a swatch.
pub(crate) async fn token_art_visible_pg(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let placed = sqlx::query!(
        "SELECT DISTINCT t.scene_id, s.world_id
         FROM tokens t INNER JOIN scenes s ON s.scene_id = t.scene_id
         WHERE t.actor_id = $1",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await?;

    for row in placed {
        let Ok(role) = crate::world::twins::require_world_member(conn, user_id, row.world_id).await
        else {
            continue;
        };
        let is_dm = thunderforge_authz::Actor {
            role: thunderforge_authz::Role::from_stored(&role),
            is_site_admin: is_admin,
        }
        .runs_the_world();
        if super::canvas::asset_scene_visible_pg(state, conn, is_dm, Some(row.scene_id)).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn token_art_visible(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> bool {
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return false;
    };
    token_art_visible_pg(state, &mut conn, user_id, is_admin, actor_id)
        .await
        .unwrap_or(false)
}

async fn authorize_and_read(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    asset_id: Uuid,
    key: String,
    headers: &HeaderMap,
) -> Response {
    let Some((actor_id, role)) = load_asset_owner(state, asset_id).await else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };

    let may_view_actor = require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Viewer,
    )
    .await
    .is_ok()
        // A hidden NPC's portrait is as hidden as its name.
        && crate::auth::npc_visibility::require_actor_visible(state, crate::auth::viewer::Viewer::caller(user_id, is_admin), actor_id)
            .await
            .is_ok();
    // The token image, and only it, follows the map — see
    // `token_art_visible_pg`.
    let may_view_token = !may_view_actor
        && role == ROLE_TOKEN
        && token_art_visible(state, user_id, is_admin, actor_id).await;

    if !(may_view_actor || may_view_token) {
        return (
            StatusCode::FORBIDDEN,
            "not permitted to view this actor's imagery",
        )
            .into_response();
    }

    let cfg = RustFsConfig::resolve(state).await;
    let extra = [(header::CONTENT_TYPE, "image/webp")];
    match super::ranged::serve(&cfg, &key, headers, &extra).await {
        Ok(response) => response,
        Err(_) => (StatusCode::NOT_FOUND, "asset object not found in storage").into_response(),
    }
}

async fn serve_actor_asset(
    State(state): State<AppState>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    headers: HeaderMap,
    Path(asset_segment): Path<String>,
) -> Response {
    // `<uuid>`, `<uuid>.webp` or `<uuid>.png`; anything else — Bevy's
    // `<uuid>.webp.meta` probe in particular — is a 404, as on the canvas
    // route and for the same reason.
    let Some(asset_id) = super::canvas::parse_asset_id(&asset_segment) else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };
    authorize_and_read(
        &state,
        auth_user.user_id,
        auth_user.is_admin,
        asset_id,
        actor_image_full_key(asset_id),
        &headers,
    )
    .await
}

async fn serve_actor_asset_thumbnail(
    State(state): State<AppState>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    headers: HeaderMap,
    Path(asset_id): Path<Uuid>,
) -> Response {
    authorize_and_read(
        &state,
        auth_user.user_id,
        auth_user.is_admin,
        asset_id,
        actor_image_thumb_key(asset_id),
        &headers,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{
        TestDb, insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
        insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// A GM's world with one scene and one NPC, and a player who is a member.
    struct Table {
        gm: Uuid,
        player: Uuid,
        scene: Uuid,
        npc: Uuid,
    }

    fn table(db: &mut TestDb) -> Table {
        let gm = insert_test_user(db);
        let player = insert_test_user(db);
        let world = insert_test_world(db, gm);
        insert_test_world_member(db, world, player, "Player");
        let scene = insert_test_scene(db, world, gm);
        let npc = insert_test_actor(db, world, scene, gm);
        Table {
            gm,
            player,
            scene,
            npc,
        }
    }

    async fn place_token(conn: &mut PgConnection, scene: Uuid, actor: Uuid) {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO tokens (token_id, scene_id, actor_id, x, y, rotation, scale,
                                 token_type, created_at, updated_at)
             VALUES ($1, $2, $3, 0.0, 0.0, 0.0, 1.0, 'npc', $4, $4)",
            Uuid::now_v7(),
            scene,
            actor,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("token placed");
    }

    async fn set_hidden(conn: &mut PgConnection, scene: Uuid, hidden: bool) {
        sqlx::query!(
            "UPDATE scenes SET hidden = $2 WHERE scene_id = $1",
            scene,
            hidden
        )
        .execute(&mut *conn)
        .await
        .expect("scene visibility set");
    }

    async fn visible(state: &AppState, conn: &mut PgConnection, user: Uuid, actor: Uuid) -> bool {
        token_art_visible_pg(state, conn, user, false, actor)
            .await
            .expect("answered")
    }

    /// Playtest 2026-09-10 P1: a player looking at an NPC's token may load its
    /// art, though they may not view the NPC itself.
    #[tokio::test]
    async fn a_player_may_see_the_art_of_a_token_on_a_scene_they_can_see() {
        let state = test_app_state();
        let mut conn = state.pg.acquire().await.expect("connection");
        let t = table(&mut test_db());
        place_token(&mut conn, t.scene, t.npc).await;
        set_hidden(&mut conn, t.scene, false).await;

        assert!(visible(&state, &mut conn, t.player, t.npc).await);
    }

    #[tokio::test]
    async fn a_hidden_scene_lends_its_tokens_no_art() {
        let state = test_app_state();
        let mut conn = state.pg.acquire().await.expect("connection");
        let t = table(&mut test_db());
        place_token(&mut conn, t.scene, t.npc).await;
        set_hidden(&mut conn, t.scene, true).await;

        assert!(
            !visible(&state, &mut conn, t.player, t.npc).await,
            "a token on a scene the player cannot see reveals nothing",
        );
        // The Game Master sees their own hidden scene, and so its tokens.
        assert!(visible(&state, &mut conn, t.gm, t.npc).await);
    }

    #[tokio::test]
    async fn a_stranger_sees_no_token_art() {
        let state = test_app_state();
        let mut conn = state.pg.acquire().await.expect("connection");
        let mut db = test_db();
        let t = table(&mut db);
        place_token(&mut conn, t.scene, t.npc).await;
        set_hidden(&mut conn, t.scene, false).await;
        let stranger = insert_test_user(&mut db);

        assert!(!visible(&state, &mut conn, stranger, t.npc).await);
    }

    #[tokio::test]
    async fn an_actor_with_no_token_on_the_map_lends_nothing() {
        let state = test_app_state();
        let mut conn = state.pg.acquire().await.expect("connection");
        let t = table(&mut test_db());
        set_hidden(&mut conn, t.scene, false).await;

        assert!(
            !visible(&state, &mut conn, t.player, t.npc).await,
            "only a token on the map lends its character's art",
        );
    }

    /// Spec 080 T028 (SC-006): a range from a stranger is refused as
    /// before, and the refusal says nothing about the picture.
    #[tokio::test]
    async fn a_range_from_a_stranger_is_refused_without_a_hint() {
        use crate::assets_serve::ranged::{assert_refused_without_leak, first_ten_bytes};
        use crate::graphql::mutations_actor_images::{ROLE_PORTRAIT, upload_actor_image_impl};

        let state = test_app_state();
        let mut db = test_db();
        let t = table(&mut db);
        let stranger = insert_test_user(&mut db);
        let image = upload_actor_image_impl(
            &state,
            t.gm,
            false,
            t.npc,
            ROLE_PORTRAIT.to_string(),
            crate::test_support::tiny_png_bytes(),
            None,
        )
        .await
        .expect("upload should succeed");

        let response = authorize_and_read(
            &state,
            stranger,
            false,
            image.asset_id,
            actor_image_full_key(image.asset_id),
            &first_ten_bytes(),
        )
        .await;

        assert_refused_without_leak(&response, StatusCode::FORBIDDEN);
    }
}
