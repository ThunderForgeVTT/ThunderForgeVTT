//! Spec 002: GraphQL surface for canvas image assets — `uploadCanvasImage`
//! (FR-011..FR-017) and `canvasImageAssetsForScene` (FR-014, FR-019). See
//! `specs/002-canvas-authoring-asset-storage/contracts/asset-storage.graphql`.
//!
//! The `#[async_graphql::Object]`/`#[async_graphql::Object]` methods
//! below are thin wrappers around `upload_canvas_image_impl` /
//! `canvas_image_assets_for_scene_impl`, which take plain arguments
//! instead of a GraphQL `Context` — this keeps the authorization-then-
//! transcode-then-write ordering (FR-016) directly unit-testable without
//! constructing a full `async_graphql::Schema` execution.

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, Result as GraphQLResult, SimpleObject, Upload,
};
use chrono::Utc;
use uuid::Uuid;

use crate::auth::world_membership::WorldMembershipError;
use crate::db_types::CanvasImageAssetKindEnum;
use crate::graphql::{app_state, authenticated_user};
use crate::models::CanvasImageAsset;
use crate::play_pause::gate::{GateError, refuse_if_paused_pg};
use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, object_key, write_object};
use crate::storage::transcode::transcode_to_webp;
use crate::world::twins::require_world_member;

#[derive(Enum, Debug, Copy, Clone, Eq, PartialEq)]
pub enum GraphQLCanvasImageAssetKind {
    Background,
    Pasted,
}

impl From<GraphQLCanvasImageAssetKind> for CanvasImageAssetKindEnum {
    fn from(k: GraphQLCanvasImageAssetKind) -> Self {
        match k {
            GraphQLCanvasImageAssetKind::Background => CanvasImageAssetKindEnum::Background,
            GraphQLCanvasImageAssetKind::Pasted => CanvasImageAssetKindEnum::Pasted,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct GraphQLCanvasImageAsset {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Option<Uuid>,
    pub owner_user_id: Uuid,
    pub storage_path: String,
    pub kind: GraphQLCanvasImageAssetKind,
    pub width_px: i32,
    pub height_px: i32,
    pub byte_size: i32,
    pub created_at: chrono::NaiveDateTime,
}

impl From<CanvasImageAsset> for GraphQLCanvasImageAsset {
    fn from(a: CanvasImageAsset) -> Self {
        Self {
            id: a.asset_id,
            world_id: a.world_id,
            scene_id: a.scene_id,
            owner_user_id: a.owner_user_id,
            storage_path: a.storage_path,
            kind: match a.kind {
                CanvasImageAssetKindEnum::Background => GraphQLCanvasImageAssetKind::Background,
                CanvasImageAssetKindEnum::Pasted => GraphQLCanvasImageAssetKind::Pasted,
            },
            width_px: a.width_px,
            height_px: a.height_px,
            byte_size: a.byte_size as i32,
            created_at: a.created_at,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UploadCanvasImageError {
    #[error("user is not a member of this world")]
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

/// Not a `From<UploadCanvasImageError> for Error` impl — async-graphql
/// already provides a blanket `From<T: Display + Send + Sync + 'static>`,
/// so a second impl would conflict (E0119). Called explicitly at each
/// GraphQL resolver call site instead, to attach the `FORBIDDEN`
/// extension code (FR-016) that a bare `?`-conversion would drop.
pub(crate) fn to_graphql_error(e: UploadCanvasImageError) -> Error {
    if let UploadCanvasImageError::Paused(refusal) = e {
        return refusal.into();
    }
    let msg = e.to_string();
    if matches!(e, UploadCanvasImageError::Forbidden) {
        Error::new(msg).extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
    } else {
        Error::new(msg)
    }
}

/// May `user_id` upload a canvas image to `world_id` right now: an owner or
/// accepted member (FR-016), and the world not paused. Shared by the upload
/// and by its ticket (spec 111), so the two refuse alike. Takes and drops
/// its own connection; call it holding none.
pub async fn authorize_canvas_image_upload(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
) -> Result<(), UploadCanvasImageError> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| UploadCanvasImageError::Database(e.to_string()))?;
    require_world_member(&mut conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => UploadCanvasImageError::Forbidden,
            WorldMembershipError::Database(msg) => UploadCanvasImageError::Database(msg),
        })?;
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(UploadCanvasImageError::Paused)
}

/// FR-011, FR-012, FR-013, FR-015, FR-016, FR-017. Ordering is
/// deliberate and load-bearing: authorize (T037/FR-016: reject before
/// any object is created) → transcode (FR-012/FR-013: reject oversized
/// before any write) → write via a single-object-scoped, server-held
/// credential (FR-017) → persist the row.
pub async fn upload_canvas_image_impl(
    state: &AppState,
    user_id: Uuid,
    world_id: Uuid,
    scene_id: Uuid,
    kind: GraphQLCanvasImageAssetKind,
    file_bytes: Vec<u8>,
) -> Result<CanvasImageAsset, UploadCanvasImageError> {
    // 1. Authorize BEFORE any transcode/storage/DB work (FR-016).
    authorize_canvas_image_upload(state, user_id, world_id).await?;

    // 2. Decode + transcode to WebP, enforcing MAX_UPLOAD_BYTES (FR-012, FR-013).
    // Spec 127 US5: off the async workers.
    let transcoded = crate::resilience::blocking::decode(file_bytes, transcode_to_webp)
        .await
        .map_err(|e| UploadCanvasImageError::Transcode(e.to_string()))?
        .map_err(|e| match e {
            crate::storage::transcode::TranscodeError::TooLarge { max, actual } => {
                UploadCanvasImageError::TooLarge { max, actual }
            }
            other => UploadCanvasImageError::Transcode(other.to_string()),
        })?;

    // 3. Write via a single-object-scoped, server-held credential (FR-017).
    let asset_id = Uuid::now_v7();
    let key = object_key(user_id, world_id, Some(scene_id), asset_id);
    let byte_size = transcoded.webp_bytes.len() as i64;

    // Spec 028 FR-005: fingerprint the bytes we are about to STORE, not the
    // ones that were uploaded. The client never receives the original — it
    // receives this WebP — so hashing the upload would produce a value no
    // client could ever verify against what it actually holds.
    //
    // Computed here, while the bytes are already in memory, rather than on
    // demand later: hashing on read would mean pulling every object back out
    // of RustFS on every sync, which is the exact server load this feature
    // exists to remove.
    let content_hash =
        thunderforge_cache_core::Fingerprint::of_bytes(&transcoded.webp_bytes).to_hex();

    // Reuse the object if these exact bytes are already stored. The new asset
    // row is still this world's, with its own id and its own permissions —
    // only the bytes are shared. See `storage::dedupe`.
    let existing_object = match crate::db::acquire(&state.pg).await {
        Ok(mut conn) => crate::storage::dedupe::object_holding_pg(&mut conn, &content_hash).await,
        Err(_) => None,
    };

    let key = match existing_object {
        Some(path) => path,
        None => {
            let cfg = RustFsConfig::resolve(state).await;
            write_object(&cfg, &key, transcoded.webp_bytes, "image/webp")
                .await
                .map_err(|e| UploadCanvasImageError::Storage(e.to_string()))?;
            key
        }
    };

    // 4. Persist the row — only reached after a successful write, so no
    //    partial asset is ever recorded (FR-013, data-model.md).
    let now = Utc::now().naive_utc();
    let kind: CanvasImageAssetKindEnum = kind.into();
    let inserted = sqlx::query_as!(
        CanvasImageAsset,
        r#"INSERT INTO canvas_image_assets
               (asset_id, world_id, scene_id, owner_user_id, storage_path, original_format,
                width_px, height_px, byte_size, kind, created_by, updated_by, created_at,
                updated_at, content_hash, base_map_id)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $4, $4, $11, $11, $12, NULL)
           RETURNING asset_id, world_id, scene_id, owner_user_id, storage_path,
                     original_format, width_px, height_px, byte_size,
                     kind AS "kind: CanvasImageAssetKindEnum", created_by, updated_by,
                     created_at, updated_at, content_hash, base_map_id"#,
        asset_id,
        world_id,
        Some(scene_id),
        user_id,
        key,
        transcoded.original_format,
        transcoded.width as i32,
        transcoded.height as i32,
        byte_size,
        kind as CanvasImageAssetKindEnum,
        now,
        Some(content_hash),
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|e| UploadCanvasImageError::Database(e.to_string()))?;

    Ok(inserted)
}

/// FR-014, FR-019: read-side authorization mirrors the write side —
/// rejects before any row is returned if the caller is not an
/// owner/accepted member of the scene's owning world.
pub async fn canvas_image_assets_for_scene_impl(
    state: &AppState,
    user_id: Uuid,
    scene_id: Uuid,
) -> Result<Vec<CanvasImageAsset>, UploadCanvasImageError> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| UploadCanvasImageError::Database(e.to_string()))?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| UploadCanvasImageError::Database(e.to_string()))?;

    let Some(world_id) = world_id else {
        return Err(UploadCanvasImageError::Database(
            "scene not found".to_string(),
        ));
    };

    require_world_member(&mut conn, user_id, world_id)
        .await
        .map_err(|e| match e {
            WorldMembershipError::NotAMember => UploadCanvasImageError::Forbidden,
            WorldMembershipError::Database(msg) => UploadCanvasImageError::Database(msg),
        })?;

    let assets = sqlx::query_as!(
        CanvasImageAsset,
        r#"SELECT asset_id, world_id, scene_id, owner_user_id, storage_path,
                  original_format, width_px, height_px, byte_size,
                  kind AS "kind: CanvasImageAssetKindEnum", created_by, updated_by,
                  created_at, updated_at, content_hash, base_map_id
           FROM canvas_image_assets WHERE scene_id = $1"#,
        scene_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| UploadCanvasImageError::Database(e.to_string()))?;

    Ok(assets)
}

#[derive(Default)]
pub struct AssetMutation;

#[async_graphql::Object]
impl AssetMutation {
    async fn upload_canvas_image(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        scene_id: Uuid,
        kind: GraphQLCanvasImageAssetKind,
        file: Upload,
    ) -> GraphQLResult<GraphQLCanvasImageAsset> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let upload_value = file.value(ctx).map_err(|e| Error::new(e.to_string()))?;
        let mut content = upload_value.into_read();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut content, &mut bytes)
            .map_err(|e| Error::new(format!("failed to read upload: {e}")))?;

        let asset =
            upload_canvas_image_impl(state, auth_user.user_id, world_id, scene_id, kind, bytes)
                .await
                .map_err(to_graphql_error)?;
        Ok(asset.into())
    }
}

#[derive(Default)]
pub struct AssetQuery;

#[async_graphql::Object]
impl AssetQuery {
    async fn canvas_image_assets_for_scene(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLCanvasImageAsset>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let assets = canvas_image_assets_for_scene_impl(state, auth_user.user_id, scene_id)
            .await
            .map_err(to_graphql_error)?;
        Ok(assets.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod tests {
    //! Integration tests against a real Postgres (DATABASE_URL) and a
    //! real RustFS (`docker compose up -d rustfs`) — no mocks. Run with
    //! `cargo test`; each test creates its own throwaway user/world/scene
    //! fixtures via `crate::test_support`.

    use super::*;
    use crate::test_support::pg::*;
    use crate::test_support::{test_app_state, tiny_png_bytes};

    /// T021 (FR-011, FR-012, SC-005): happy path — a non-WebP (PNG)
    /// upload from the world's owner produces a CanvasImageAsset row and
    /// a WebP object in RustFS.
    #[tokio::test]
    async fn upload_canvas_image_happy_path_produces_webp_asset() {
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
        .expect("owner's upload should succeed");

        assert_eq!(asset.world_id, world_id);
        assert_eq!(asset.scene_id, Some(scene_id));
        assert_eq!(asset.original_format, "png");
        assert!(asset.storage_path.ends_with(".webp"));

        // **Not** the key derived from this asset's own id.
        //
        // That is what this asserted, and it encoded the pre-deduplication
        // invariant "one row, one freshly written object". `storage::dedupe`
        // made it false on purpose: an upload whose bytes are already stored
        // references that object instead of writing another, so the path can
        // legitimately belong to an asset uploaded months ago in a different
        // world. This test image is the same every run, so after the first it
        // is always the reused case.
        //
        // What must still hold is that the row names an object holding exactly
        // these bytes — which is what `content_hash` means, and what the
        // reload below checks.
        // Verify the row is really persisted (SC-005: format is verified
        // by inspecting the stored asset).
        let reloaded = sqlx::query!(
            "SELECT original_format, storage_path, content_hash
             FROM canvas_image_assets WHERE asset_id = $1",
            asset.asset_id
        )
        .fetch_one(&state.pg)
        .await
        .expect("row should exist");
        assert_eq!(reloaded.original_format, "png");

        // The object it names holds exactly these bytes.
        //
        // This is the assertion deduplication actually needs, and it is
        // stronger than the one it replaces. A path pointing at somebody
        // else's image would be the worst possible failure of reuse — one
        // world silently showing another's picture — and comparing the stored
        // object's digest against the row's own `content_hash` is what rules
        // it out, whether the object was written by this upload or found.
        let stored =
            crate::storage::rustfs::read_object(&RustFsConfig::from_env(), &reloaded.storage_path)
                .await
                .expect("the object the row names must exist");

        assert_eq!(
            thunderforge_cache_core::Fingerprint::of_bytes(&stored).to_hex(),
            reloaded
                .content_hash
                .as_deref()
                .expect("an uploaded asset records its hash"),
            "the object this row names must hold this row's bytes"
        );
    }

    /// Spec 028 T019 (FR-005): the persisted `content_hash` is the hash of
    /// the bytes we STORED, not the bytes that were uploaded.
    ///
    /// This distinction is the whole reason the column exists. A client never
    /// receives the original — it receives the transcoded WebP — so a hash of
    /// the upload would be a value no client could ever verify against what
    /// it actually holds, and every cache check would miss forever while
    /// looking perfectly valid in the database.
    #[tokio::test]
    async fn upload_records_hash_of_stored_bytes_not_uploaded_bytes() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);

        let uploaded = tiny_png_bytes();
        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            uploaded.clone(),
        )
        .await
        .expect("owner's upload should succeed");

        let hash = asset
            .content_hash
            .as_deref()
            .expect("upload must record a fingerprint; NULL is only for un-backfilled rows");

        // Well-formed. The CHECK constraint enforces this at the database,
        // but asserting here localises a failure to the code that wrote it.
        assert_eq!(hash.len(), 64, "lowercase hex SHA-256");
        assert!(
            hash.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        );

        // Not the upload's hash — the transcode makes these differ.
        let uploaded_hash = thunderforge_cache_core::Fingerprint::of_bytes(&uploaded).to_hex();
        assert_ne!(
            hash, uploaded_hash,
            "hashing the uploaded bytes would produce a value no client could verify"
        );

        // The stored object's hash: what a client computes over what it
        // actually receives, and therefore the only value that can ever hit.
        let stored = crate::storage::rustfs::read_object(
            &crate::storage::rustfs::RustFsConfig::from_env(),
            &asset.storage_path,
        )
        .await
        .expect("stored object should be readable");
        assert_eq!(
            hash,
            thunderforge_cache_core::Fingerprint::of_bytes(&stored).to_hex(),
            "content_hash must match the bytes the client will actually receive"
        );
    }

    /// Spec 028 T019: the same image uploaded twice fingerprints identically
    /// under two different asset ids.
    ///
    /// Content addressing depends on this: it is what lets a peer serve a
    /// blob by hash, and what lets a client recognise it already holds bytes
    /// another scene introduced.
    #[tokio::test]
    async fn identical_content_produces_identical_fingerprints() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);

        let bytes = tiny_png_bytes();
        let first = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            bytes.clone(),
        )
        .await
        .expect("first upload should succeed");
        let second = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            bytes,
        )
        .await
        .expect("second upload should succeed");

        assert_ne!(first.asset_id, second.asset_id, "distinct rows");
        assert_eq!(
            first.content_hash, second.content_hash,
            "identical content must fingerprint identically, or dedup and peer transfer cannot work"
        );
    }

    /// T022 (FR-013): oversized upload is rejected before any row or
    /// object is created — no partial asset persisted.
    #[tokio::test]
    async fn upload_canvas_image_rejects_oversized_upload_before_persisting() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);

        let oversized = vec![0u8; crate::storage::transcode::MAX_UPLOAD_BYTES + 1];
        let result = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            oversized,
        )
        .await;

        assert!(matches!(
            result,
            Err(UploadCanvasImageError::TooLarge { .. })
        ));

        let count: i64 = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM canvas_image_assets WHERE world_id = $1"#,
            world_id
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(count, 0, "no partial asset row should be persisted");
    }

    /// T033 (US4 Acceptance Scenario 1, SC-006): a non-member's write
    /// attempt is rejected before any object/row is created.
    #[tokio::test]
    async fn upload_canvas_image_rejects_non_member_before_any_write() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let outsider_id = insert_test_user(&mut conn); // owns nothing, invited to nothing

        let result = upload_canvas_image_impl(
            &state,
            outsider_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await;

        assert!(matches!(result, Err(UploadCanvasImageError::Forbidden)));

        let count: i64 = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM canvas_image_assets WHERE world_id = $1"#,
            world_id
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(count, 0, "no object should be created for a rejected write");
    }

    /// T034 (US4 Acceptance Scenarios 2-3, SC-007): after invite-accept
    /// (simulated: a world_members row is inserted), the same user's
    /// write succeeds; after membership removal, a subsequent write is
    /// rejected — both within one request each, no stale-permission
    /// window.
    #[tokio::test]
    async fn upload_canvas_image_respects_membership_grant_and_revoke() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let invited_id = insert_test_user(&mut conn);

        // Not yet a member: rejected.
        let result = upload_canvas_image_impl(
            &state,
            invited_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await;
        assert!(matches!(result, Err(UploadCanvasImageError::Forbidden)));

        // Grant membership (simulated invite-accept): write succeeds.
        let mut conn = test_db();
        insert_test_world_member(&mut conn, world_id, invited_id, "Player");
        let result = upload_canvas_image_impl(
            &state,
            invited_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await;
        assert!(
            result.is_ok(),
            "write should succeed once a member: {result:?}"
        );

        // Revoke membership: next write is rejected again.
        let mut conn = test_db();
        remove_test_world_member(&mut conn, world_id, invited_id);
        let result = upload_canvas_image_impl(
            &state,
            invited_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Pasted,
            tiny_png_bytes(),
        )
        .await;
        assert!(matches!(result, Err(UploadCanvasImageError::Forbidden)));
    }

    /// T036 (FR-014, FR-019): a non-member cannot read a world's assets
    /// via canvas_image_assets_for_scene_impl — rejected before any row
    /// is returned.
    #[tokio::test]
    async fn canvas_image_assets_for_scene_rejects_non_member_read() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let outsider_id = insert_test_user(&mut conn);

        // Owner can read (even with zero assets, this must not error).
        let owner_read = canvas_image_assets_for_scene_impl(&state, owner_id, scene_id).await;
        assert!(owner_read.is_ok());

        let outsider_read = canvas_image_assets_for_scene_impl(&state, outsider_id, scene_id).await;
        assert!(matches!(
            outsider_read,
            Err(UploadCanvasImageError::Forbidden)
        ));
    }
}
