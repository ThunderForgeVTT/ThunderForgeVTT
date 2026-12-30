//! A reference picture's bytes. Two readers only: a person who may change
//! what it shows, asked again each time (FR-020), and the worker holding a
//! job painted from it, while it holds it (FR-024; the route is with the
//! worker's others).

use axum::extract::{Extension, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{Caller, ENTITY_TYPE, may_change_sheet, may_change_views};
use crate::assets_serve::actor::actor_image_full_key;
use crate::auth_middleware::AuthenticatedUser;
use crate::moderation::effective_status_pg;
use crate::state::AppState;
use crate::storage::rustfs::{self, RustFsConfig};
use crate::storage::transcode::transcode_to_png_within;

/// The longest side a generator is sent (research R4).
pub const WORKER_MAX_SIDE: u32 = 1344;

/// `GET /api/picture-references/{id}`, behind the signed-in layer. Not
/// behind the flag: what was approved before the switch stays its owner's.
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route("/picture-references/{id}", get(serve))
}

/// The object `who` may read as `version_id`; none for any other reason.
pub(super) async fn object_for(
    conn: &mut PgConnection,
    who: Caller,
    version_id: Uuid,
) -> async_graphql::Result<Option<String>> {
    let row = sqlx::query!(
        r#"SELECT v.object_key, v.actor_id, p.lore_entry_id AS "lore_entry_id?"
           FROM picture_reference_versions v
           LEFT JOIN lore_place_views p ON p.id = v.view_id
           WHERE v.id = $1 AND v.removed_at IS NULL AND v.object_deleted_at IS NULL"#,
        version_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(super::database)?;
    let Some(row) = row else { return Ok(None) };
    let allowed = match (row.actor_id, row.lore_entry_id) {
        (Some(actor_id), _) => may_change_sheet(conn, who, actor_id).await?.is_ok(),
        (None, Some(entry_id)) => may_change_views(conn, who, entry_id).await?,
        (None, None) => false,
    };
    let down = effective_status_pg(conn, ENTITY_TYPE, version_id)
        .await
        .map_err(super::database)?
        .is_some();
    Ok((allowed && !down).then_some(row.object_key))
}

async fn serve(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(id): Path<String>,
) -> Response {
    // Not a uuid: the same 404, not the extractor's own answer.
    let Ok(id) = id.parse::<Uuid>() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let found = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        object_for(&mut conn, Caller::person(user.user_id, user.is_admin), id).await
    };
    let key = match found {
        Ok(Some(key)) => key,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let cfg = RustFsConfig::resolve(&state).await;
    match rustfs::read_object(&cfg, &key).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "image/webp"),
                (header::CACHE_CONTROL, "private, no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The object at place `position` of a job `key_id` is running; none for any
/// other key, job, state or place, and once it was removed or taken down.
pub async fn object_of_job(
    conn: &mut PgConnection,
    key_id: Uuid,
    job_id: Uuid,
    position: i16,
) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT r.version_id, j.target_id, i.asset_id AS "portrait?", v.object_key AS "object_key?"
           FROM image_generation_references r
           JOIN image_generation_jobs j ON j.id = r.job_id
           LEFT JOIN picture_reference_versions v
             ON v.id = r.version_id AND v.removed_at IS NULL AND v.object_deleted_at IS NULL
           LEFT JOIN world_actor_images i
             ON i.asset_id = r.portrait_asset_id AND i.actor_id = j.target_id
                AND i.role = 'portrait'
           WHERE r.job_id = $1 AND r.position = $2
             AND j.local_ai_key_id = $3 AND j.state = 'running'"#,
        job_id,
        position,
        key_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else { return Ok(None) };
    match (row.version_id, row.object_key, row.portrait) {
        (Some(version_id), Some(key), _) => {
            let down = effective_status_pg(conn, ENTITY_TYPE, version_id).await?;
            Ok(down.is_none().then_some(key))
        }
        (None, _, Some(asset_id)) => {
            let down = effective_status_pg(conn, "world_actor", row.target_id).await?;
            Ok(down.is_none().then(|| actor_image_full_key(asset_id)))
        }
        _ => Ok(None),
    }
}

/// A stored picture as the PNG a generator reads; none when its object is
/// gone, `Err` when it could not be converted.
pub(crate) async fn png(state: &AppState, key: &str) -> Result<Option<Vec<u8>>, ()> {
    let cfg = RustFsConfig::resolve(state).await;
    let Ok(stored) = rustfs::read_object(&cfg, key).await else {
        return Ok(None);
    };
    crate::resilience::blocking::decode(stored, |bytes| {
        transcode_to_png_within(bytes, WORKER_MAX_SIDE)
    })
    .await
    .map_err(|e| tracing::warn!(error = %e, "picture reference: not converted"))?
    .map(Some)
    .map_err(|e| tracing::warn!(error = %e, "picture reference: not converted"))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    use super::super::tests::{Room, room};
    use super::*;

    impl Room {
        async fn get(&self, who: Uuid, id: &str) -> (StatusCode, String, Vec<u8>) {
            let response = router()
                .layer(Extension(crate::sharing::tests::someone(who)))
                .with_state(self.state.clone())
                .oneshot(
                    Request::builder()
                        .uri(format!("/picture-references/{id}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let cache = response
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            (status, cache, bytes.to_vec())
        }
    }

    #[tokio::test]
    async fn only_who_may_change_it_reads_it_and_only_while_they_may() {
        let room = room();
        let sheet = room.sheet().await.id.to_string();
        let unknown = room.get(room.gm, &Uuid::now_v7().to_string()).await;
        assert_eq!(unknown.0, StatusCode::NOT_FOUND);
        assert_eq!(room.get(room.gm, "not-an-id").await, unknown);

        let (status, cache, bytes) = room.get(room.gm, &sheet).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache, "private, no-store");
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::WebP
        );

        let player = room.member();
        assert_eq!(room.get(player, &sheet).await, unknown);
        room.grant_actor(player).await;
        assert_eq!(room.get(player, &sheet).await.0, StatusCode::OK);
        sqlx::query!(
            "DELETE FROM world_actor_permissions WHERE user_id = $1",
            player
        )
        .execute(&room.state.pg)
        .await
        .unwrap();
        assert_eq!(room.get(player, &sheet).await, unknown);
    }

    #[tokio::test]
    async fn a_view_is_read_by_who_may_change_its_entry() {
        let room = room();
        room.set_kind("location").await;
        let (_, version) = room.view("The hall").await;
        let id = version.id.to_string();
        assert_eq!(room.get(room.gm, &id).await.0, StatusCode::OK);
        let player = room.member();
        assert_eq!(room.get(player, &id).await.0, StatusCode::NOT_FOUND);
        room.grant_lore(player).await;
        assert_eq!(room.get(player, &id).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_removed_or_taken_down_one_is_unknown() {
        let room = room();
        let unknown = room.get(room.gm, &Uuid::now_v7().to_string()).await;
        let first = room.sheet().await.id;
        room.take_down(first).await;
        assert_eq!(room.get(room.gm, &first.to_string()).await, unknown);
        let second = room.sheet().await.id;
        super::super::store::remove_sheet(&room.state, room.actor, room.gm)
            .await
            .unwrap();
        assert_eq!(room.get(room.gm, &second.to_string()).await, unknown);
    }

    #[test]
    fn a_generator_is_sent_a_png_no_larger_than_it_reads() {
        let mut wide = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2000, 1000)
            .write_to(&mut wide, image::ImageFormat::Png)
            .unwrap();
        let webp = crate::storage::transcode::transcode_to_webp(&wide.into_inner())
            .unwrap()
            .webp_bytes;
        let png = transcode_to_png_within(&webp, WORKER_MAX_SIDE).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (1344, 672));
    }
}
