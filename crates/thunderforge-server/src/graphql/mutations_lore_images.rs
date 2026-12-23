//! Spec 012: `uploadLoreImage` — paste/drop image upload for lore
//! entries (FR-008/009/010). See
//! `specs/012-lore-wiki/contracts/lore-images.md`. Mirrors
//! `mutations_assets.rs`'s `uploadCanvasImage` shape/ordering (authorize
//! → transcode → write → persist), reusing the existing RustFS
//! `write_object` path unchanged (ADR-039) and the extended
//! `transcode_to_lore_renditions` (spec 012, research.md §5).

use async_graphql::{
    Context, Error, ErrorExtensions, Result as GraphQLResult, SimpleObject, Upload,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::assets_serve::lore::{full_key, thumb_key};
use crate::auth::lore_permissions::require_lore_permission;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreImageAsset};
use crate::graphql::{app_state, authenticated_user};
use crate::models::{LoreImageAsset, NewLoreImageAsset};
use crate::play_pause::gate::{GateError, refuse_if_paused_pg};
use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, write_object};
use crate::storage::transcode::{TranscodeError, transcode_to_lore_renditions};

#[derive(Debug, thiserror::Error)]
pub enum UploadLoreImageError {
    #[error("insufficient permission to upload images to this lore entry")]
    Forbidden,
    #[error("upload exceeds maximum size of {max} bytes (got {actual})")]
    TooLarge { max: usize, actual: usize },
    #[error("failed to decode/transcode image: {0}")]
    Transcode(String),
    #[error("failed to write object to storage: {0}")]
    Storage(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("play paused")]
    Paused(GateError),
}

pub(crate) fn to_graphql_error(e: UploadLoreImageError) -> Error {
    if let UploadLoreImageError::Paused(refused) = e {
        return refused.into();
    }
    let msg = e.to_string();
    if matches!(e, UploadLoreImageError::Forbidden) {
        Error::new(msg).extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
    } else {
        Error::new(msg)
    }
}

/// May `user_id` upload an image to `lore_entry_id` right now: Editor or
/// above (the same edit gate as `updateLoreEntry`), and the entry's world
/// not paused. Shared by the upload itself and by the upload ticket (spec
/// 110), so the two refuse alike. Takes and drops its own connections; call
/// it holding none.
pub async fn authorize_lore_image_upload(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
) -> Result<(), UploadLoreImageError> {
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .map_err(|_| UploadLoreImageError::Forbidden)?;

    // Before the object store is written: the entry's world, then the gate.
    let mut gate_conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| UploadLoreImageError::Database(e.to_string()))?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_one(&mut *gate_conn)
    .await
    .map_err(|e| UploadLoreImageError::Database(e.to_string()))?;
    refuse_if_paused_pg(&mut gate_conn, world_id)
        .await
        .map_err(UploadLoreImageError::Paused)
}

/// FR-008/009/010. Ordering is deliberate and load-bearing, mirroring
/// `upload_canvas_image_impl`: authorize (Editor-or-Owner, same edit
/// gate as `updateLoreEntry`) → transcode both renditions (reject
/// oversized/undecodable before any write) → write both objects via the
/// existing per-object STS-scoped `write_object` path → persist the row
/// only after both writes succeed, so the entry's content is never left
/// referencing a missing asset.
pub async fn upload_lore_image_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
    original_filename: Option<String>,
    content_type: String,
    file_bytes: Vec<u8>,
) -> Result<LoreImageAsset, UploadLoreImageError> {
    // 1. Authorize BEFORE any transcode/storage/DB work.
    authorize_lore_image_upload(state, user_id, is_admin, lore_entry_id).await?;

    // 2. Decode + produce both WebP renditions, enforcing
    //    MAX_LORE_IMAGE_UPLOAD_BYTES (FR-010).
    // Spec 127 US5: off the async workers.
    let byte_size = file_bytes.len() as i64;
    let renditions = crate::resilience::blocking::decode(file_bytes, transcode_to_lore_renditions)
        .await
        .map_err(|e| UploadLoreImageError::Transcode(e.to_string()))?
        .map_err(|e| match e {
            TranscodeError::TooLarge { max, actual } => {
                UploadLoreImageError::TooLarge { max, actual }
            }
            other => UploadLoreImageError::Transcode(other.to_string()),
        })?;

    // 3. Write both objects via the existing per-object-scoped credential path.
    let asset_id = Uuid::now_v7();
    let cfg = RustFsConfig::resolve(state).await;
    write_object(
        &cfg,
        &full_key(asset_id),
        renditions.full_webp_bytes,
        "image/webp",
    )
    .await
    .map_err(|e| UploadLoreImageError::Storage(e.to_string()))?;
    write_object(
        &cfg,
        &thumb_key(asset_id),
        renditions.thumbnail_webp_bytes,
        "image/webp",
    )
    .await
    .map_err(|e| UploadLoreImageError::Storage(e.to_string()))?;

    // 4. Persist the row — only reached after both writes succeed, so no
    //    partial asset is ever recorded.
    let new_asset = NewLoreImageAsset {
        id: asset_id,
        lore_entry_id,
        uploaded_by: user_id,
        original_filename,
        content_type,
        byte_size,
        created_at: Utc::now().naive_utc(),
    };

    sqlx::query_as!(
        LoreImageAsset,
        "INSERT INTO world_lore_image_assets
             (id, lore_entry_id, uploaded_by, original_filename, content_type, byte_size,
              created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, lore_entry_id, uploaded_by, original_filename, content_type,
                   byte_size, created_at",
        new_asset.id,
        new_asset.lore_entry_id,
        new_asset.uploaded_by,
        new_asset.original_filename,
        new_asset.content_type,
        new_asset.byte_size,
        new_asset.created_at,
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|e| UploadLoreImageError::Database(e.to_string()))
}

/// Spec 110: a one-time URL to upload one image to one lore entry.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreImageUploadTicket {
    /// The ticket's own id (not its secret).
    pub id: Uuid,
    pub lore_entry_id: Uuid,
    /// `PUT` the image's raw bytes here, with its `Content-Type`. The URL is
    /// the whole credential: send no other.
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

/// Spec 110 FR-001: refuses exactly as [`upload_lore_image_impl`] would,
/// then issues the ticket (spec 111: a `lore` ticket of the general
/// table). `origin` makes the URL whole; without one it is root-relative.
pub async fn request_lore_image_upload_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    connection_id: Option<Uuid>,
    origin: Option<&str>,
    lore_entry_id: Uuid,
) -> Result<LoreImageUploadTicket, UploadLoreImageError> {
    authorize_lore_image_upload(state, user_id, is_admin, lore_entry_id).await?;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| UploadLoreImageError::Database(e.to_string()))?;
    let issued = crate::image_upload_tickets::issue(
        &mut conn,
        user_id,
        &crate::image_upload_tickets::Target::Lore {
            entry_id: lore_entry_id,
        },
        is_admin,
        connection_id,
        Utc::now(),
    )
    .await
    .map_err(|e| UploadLoreImageError::Database(e.to_string()))?;
    Ok(LoreImageUploadTicket {
        id: issued.id,
        lore_entry_id,
        url: crate::image_upload_tickets::upload_url(origin, &issued.token),
        expires_at: issued.expires_at,
    })
}

#[derive(Default)]
pub struct LoreImageMutation;

#[async_graphql::Object]
impl LoreImageMutation {
    async fn upload_lore_image(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        file: Upload,
    ) -> GraphQLResult<GraphQLLoreImageAsset> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let upload_value = file.value(ctx).map_err(|e| Error::new(e.to_string()))?;
        let content_type = upload_value
            .content_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let original_filename = Some(upload_value.filename.clone());
        let mut content = upload_value.into_read();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut content, &mut bytes)
            .map_err(|e| Error::new(format!("failed to read upload: {e}")))?;

        let asset = upload_lore_image_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            lore_entry_id,
            original_filename,
            content_type,
            bytes,
        )
        .await
        .map_err(to_graphql_error)?;
        Ok(asset.into())
    }

    /// Put an image file on a lore entry without sending its bytes through
    /// this conversation. Three steps:
    ///
    /// 1. Call this with the entry's id. It answers with a `url`, good for
    ///    one upload within 10 minutes.
    /// 2. Upload the file's raw bytes to that URL with its content type,
    ///    for example `curl -X PUT --data-binary @tavern.webp -H
    ///    'Content-Type: image/webp' '<url>'`. The URL is the only
    ///    credential needed. The answer is JSON with the new image's `id`
    ///    (and its `url` and `thumbnailUrl`); a refusal says why in
    ///    `message` (expired or used URL: ask for a new one).
    /// 3. Call `setLoreEntryImagery` with that `id` as `coverAssetId` or
    ///    `leadAssetId`.
    ///
    /// Images up to 25 MB, in any common format; they are stored as WebP.
    #[graphql(directive = crate::mcp::directive::mcp::apply("lore:write".to_owned(), None))]
    async fn request_lore_image_upload(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<LoreImageUploadTicket> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let connection_id = ctx
            .data_opt::<crate::mcp::grant::McpCall>()
            .map(|call| call.connection_id);
        let origin = ctx
            .data_opt::<crate::graphql::assistants::PublicOrigin>()
            .map(|o| o.0.as_str());
        request_lore_image_upload_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            connection_id,
            origin,
            lore_entry_id,
        )
        .await
        .map_err(to_graphql_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
    use crate::test_support::pg::{
        insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::{test_app_state, tiny_png_bytes};

    /// FR-008/009: a happy-path upload produces a `LoreImageAsset` row.
    #[tokio::test]
    async fn upload_lore_image_happy_path_produces_asset() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .unwrap();

        let asset = upload_lore_image_impl(
            &state,
            owner_id,
            false,
            entry.id,
            Some("map.png".to_string()),
            "image/png".to_string(),
            tiny_png_bytes(),
        )
        .await
        .expect("owner's (implicit Owner) upload should succeed");

        assert_eq!(asset.lore_entry_id, entry.id);
        assert_eq!(asset.content_type, "image/png");

        let reloaded = sqlx::query_scalar!(
            "SELECT id FROM world_lore_image_assets WHERE id = $1",
            asset.id
        )
        .fetch_one(&state.pg)
        .await
        .expect("row should exist");
        assert_eq!(reloaded, asset.id);
    }

    /// FR-010: a Viewer-level (default) caller is rejected before any
    /// write.
    #[tokio::test]
    async fn upload_lore_image_rejects_viewer_level_caller() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let viewer_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, viewer_id, "Player");

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .unwrap();

        let result = upload_lore_image_impl(
            &state,
            viewer_id,
            false,
            entry.id,
            None,
            "image/png".to_string(),
            tiny_png_bytes(),
        )
        .await;
        assert!(matches!(result, Err(UploadLoreImageError::Forbidden)));

        let count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_lore_image_assets WHERE lore_entry_id = $1"#,
            entry.id
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(
            count, 0,
            "no partial asset row should be persisted for a rejected upload"
        );
    }

    /// FR-010: an oversized upload is rejected before any row is
    /// created.
    #[tokio::test]
    async fn upload_lore_image_rejects_oversized_upload() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .unwrap();

        let oversized = vec![0u8; crate::storage::transcode::MAX_LORE_IMAGE_UPLOAD_BYTES + 1];
        let result = upload_lore_image_impl(
            &state,
            owner_id,
            false,
            entry.id,
            None,
            "image/png".to_string(),
            oversized,
        )
        .await;
        assert!(matches!(result, Err(UploadLoreImageError::TooLarge { .. })));
    }
}
