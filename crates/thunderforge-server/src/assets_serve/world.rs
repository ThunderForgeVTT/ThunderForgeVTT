//! Spec 105 (FR-034, FR-035): a world's icon, header, background and map.
//!
//! `GET /world-assets/{image_id}` and `/world-assets/{image_id}/thumb`. A
//! member of the world, or an administrator, reads any of the four. Anyone
//! else, signed in or not, reads only the icon and the header, and only
//! while the Game Master has link previews on: those two are what a shared
//! link's card shows. Every other answer is "not found", so a stranger
//! learns nothing about a world from guessing at image ids.
//!
//! The one asset route without the signed-in layer, because a link card is
//! fetched by a chat service that has no session. It resolves the caller
//! itself instead, and treats a missing or broken session as a stranger.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use sqlx::PgConnection;
use tower_cookies::Cookies;
use uuid::Uuid;

use crate::state::AppState;
use crate::storage::rustfs::RustFsConfig;

/// Every world image's key starts here. `storage::rustfs` holds the same
/// string as a deletable prefix, and a test there pins the two together.
pub const STORAGE_PREFIX: &str = "world-images/";

/// The roles a link card may show to someone outside the world.
pub const PREVIEW_ROLES: &[&str] = &["icon", "header"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/world-assets/{image_id}", get(serve_full))
        .route("/world-assets/{image_id}/thumb", get(serve_thumb))
}

pub fn full_key(image_id: Uuid) -> String {
    format!("{STORAGE_PREFIX}{image_id}.webp")
}

pub fn thumb_key(image_id: Uuid) -> String {
    format!("{STORAGE_PREFIX}{image_id}-thumb.webp")
}

/// Whether `caller` (user id and admin flag, or `None` for a stranger) may
/// read image `image_id`. `false` for an image that does not exist.
pub async fn may_read_world_image(
    conn: &mut PgConnection,
    caller: Option<(Uuid, bool)>,
    image_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(row) = sqlx::query!(
        "SELECT wi.world_id, wi.role, w.link_previews
         FROM world_images wi
         INNER JOIN worlds w ON w.id = wi.world_id
         WHERE wi.id = $1
         LIMIT 1",
        image_id
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };

    if let Some((user_id, is_admin)) = caller
        && (is_admin
            || crate::world::twins::require_world_member(conn, user_id, row.world_id)
                .await
                .is_ok())
    {
        return Ok(true);
    }
    Ok(row.link_previews && PREVIEW_ROLES.contains(&row.role.as_str()))
}

async fn authorize_and_read(
    state: &AppState,
    cookies: &Cookies,
    image_id: Uuid,
    key: String,
    headers: &HeaderMap,
) -> Response {
    let caller = crate::auth_middleware::resolve_authenticated_user(state, cookies)
        .await
        .ok()
        .filter(|user| !user.disabled)
        .map(|user| (user.user_id, user.is_admin));

    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let allowed = may_read_world_image(&mut conn, caller, image_id)
        .await
        .unwrap_or(false);
    drop(conn);
    if !allowed {
        return (StatusCode::NOT_FOUND, "image not found").into_response();
    }

    let cfg = RustFsConfig::resolve(state).await;
    let extra = [(header::CONTENT_TYPE, "image/webp")];
    match super::ranged::serve(&cfg, &key, headers, &extra).await {
        Ok(response) => response,
        Err(_) => (StatusCode::NOT_FOUND, "image not found").into_response(),
    }
}

async fn serve_full(
    State(state): State<AppState>,
    cookies: Cookies,
    headers: HeaderMap,
    Path(image_id): Path<Uuid>,
) -> Response {
    authorize_and_read(&state, &cookies, image_id, full_key(image_id), &headers).await
}

async fn serve_thumb(
    State(state): State<AppState>,
    cookies: Cookies,
    headers: HeaderMap,
    Path(image_id): Path<Uuid>,
) -> Response {
    authorize_and_read(&state, &cookies, image_id, thumb_key(image_id), &headers).await
}

#[cfg(test)]
#[path = "world_tests.rs"]
mod tests;
