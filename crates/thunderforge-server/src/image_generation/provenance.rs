//! Spec 112 US5 (FR-018..FR-020): whether an image was generated, and how.
//!
//! An image is generated when an accepted job names it. Anyone who sees the
//! image sees `generated` and `generatedPictureId` (to report it, spec 124);
//! the record (`generation`) is for whoever may edit the image's target. An
//! uploaded image has none of them.

use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::Context;
use async_graphql::dataloader::{DataLoader, Loader};
use uuid::Uuid;

use super::graphql::ImageGeneration;
use super::jobs::JobRow;
use crate::state::AppState;

/// What a job's `asset_kind` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssetKind {
    Lore,
    Actor,
    World,
    Canvas,
    /// An approved reference picture (spec 129); the asset is its version.
    Reference,
}

impl AssetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lore => "lore_image",
            Self::Actor => "actor_image",
            Self::World => "world_image",
            Self::Canvas => "canvas_image",
            Self::Reference => "reference",
        }
    }
}

/// One image. `owner` is the actor for an actor image: actor images share
/// stored assets with their copies, so the asset alone does not say whose
/// image it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub kind: AssetKind,
    pub asset_id: Uuid,
    pub owner: Option<Uuid>,
}

impl Key {
    pub fn new(kind: AssetKind, asset_id: Uuid) -> Self {
        Self {
            kind,
            asset_id,
            owner: None,
        }
    }

    pub fn actor(asset_id: Uuid, actor_id: Uuid) -> Self {
        Self {
            kind: AssetKind::Actor,
            asset_id,
            owner: Some(actor_id),
        }
    }
}

/// Batches the records a response asks for. No cache: a record can appear
/// between requests.
pub struct ProvenanceLoader {
    pub state: AppState,
}

impl Loader<Key> for ProvenanceLoader {
    type Value = JobRow;
    type Error = Arc<String>;

    async fn load(&self, keys: &[Key]) -> Result<HashMap<Key, JobRow>, Self::Error> {
        let mut conn = crate::db::acquire(&self.state.pg)
            .await
            .map_err(|_| Arc::new("Failed to get DB connection".to_owned()))?;
        let kinds: Vec<String> = keys.iter().map(|k| k.kind.as_str().to_owned()).collect();
        let ids: Vec<Uuid> = keys.iter().map(|k| k.asset_id).collect();
        // Newest first, so the first match per key is the latest record.
        let rows = sqlx::query_as!(
            JobRow,
            "SELECT id, world_id, target_kind, target_id, target_role, requested_by,
                    requested_by_name, assistant_client, prompt, negative_prompt, shape, width,
                    height, seed_requested, seed_used, local_ai_key_id, worker_name, model_label,
                    workflow_fingerprint, negative_prompt_support, state, stage,
                    cancel_requested, reason_code,
                    reason_message, deadline_at, candidate_key, candidate_content_type,
                    candidate_expires_at, asset_kind, asset_id, created_at, finished_at,
                shared_request_id, shared_by_name, queued_at
             FROM image_generation_jobs
             WHERE state = 'accepted' AND asset_kind = ANY($1) AND asset_id = ANY($2)
             ORDER BY accepted_at DESC NULLS LAST, created_at DESC",
            &kinds,
            &ids,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| Arc::new(e.to_string()))?;
        Ok(keys
            .iter()
            .filter_map(|key| {
                rows.iter()
                    .find(|row| matches(key, row))
                    .map(|row| (*key, row.clone()))
            })
            .collect())
    }
}

fn matches(key: &Key, row: &JobRow) -> bool {
    row.asset_kind.as_deref() == Some(key.kind.as_str())
        && row.asset_id == Some(key.asset_id)
        && key.owner.is_none_or(|owner| row.target_id == owner)
}

/// The loader the app's schema carries.
pub fn loader(state: AppState) -> DataLoader<ProvenanceLoader> {
    DataLoader::new(ProvenanceLoader { state }, tokio::spawn)
}

/// The accepted job behind one image, batched when the schema carries the
/// loader, loaded alone otherwise.
pub async fn record(ctx: &Context<'_>, key: Key) -> async_graphql::Result<Option<JobRow>> {
    if let Some(loader) = ctx.data_opt::<DataLoader<ProvenanceLoader>>() {
        return loader
            .load_one(key)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()));
    }
    let state = ctx.data::<AppState>()?.clone();
    ProvenanceLoader { state }
        .load(&[key])
        .await
        .map(|mut found| found.remove(&key))
        .map_err(|e| async_graphql::Error::new(e.to_string()))
}

/// `generated`, for anyone who sees the image.
pub async fn generated(ctx: &Context<'_>, key: Key) -> async_graphql::Result<bool> {
    Ok(record(ctx, key).await?.is_some())
}

/// `generation`: the record, for whoever may edit the image's target (an
/// administrator only as anyone else would: spec 124 R3).
pub async fn generation(
    ctx: &Context<'_>,
    key: Key,
) -> async_graphql::Result<Option<ImageGeneration>> {
    let Some(job) = record(ctx, key).await? else {
        return Ok(None);
    };
    let Ok(user) = crate::graphql::authenticated_user(ctx) else {
        return Ok(None);
    };
    let state = ctx.data::<AppState>()?;
    // Spec 124 (R3): the reader's own rights. Being an administrator adds
    // nothing; an administrator reads a prompt only from a report.
    if may_edit(state, user.user_id, false, &job).await {
        Ok(Some(ImageGeneration::from(&job)))
    } else {
        Ok(None)
    }
}

/// Whether someone may change the owner of a reference picture (spec 129), a
/// character or a place; `None` for a job that makes any other picture.
pub(super) async fn may_change_reference(
    state: &AppState,
    who: crate::picture_references::Caller,
    job: &JobRow,
) -> Option<bool> {
    let target = super::candidate::target_of(job).filter(|t| t.is_reference())?;
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return Some(false);
    };
    Some(
        crate::picture_references::may_change_target(&mut conn, who, &target)
            .await
            .unwrap_or(false),
    )
}

/// Whether someone may edit the image's target, as the app lets them edit it
/// (a play pause does not hide a record from the Game Master).
async fn may_edit(state: &AppState, user_id: Uuid, is_admin: bool, job: &JobRow) -> bool {
    let who = crate::picture_references::Caller::person(user_id, is_admin);
    if let Some(may) = may_change_reference(state, who, job).await {
        return may;
    }
    match job.target_kind.as_str() {
        "lore_entry" => crate::auth::lore_permissions::require_lore_permission(
            state,
            user_id,
            is_admin,
            job.target_id,
            crate::graphql::types::ActorPermissionLevel::Editor,
        )
        .await
        .is_ok(),
        "actor" => matches!(
            crate::auth::actor_imagery::may_change_actor_imagery(
                state,
                user_id,
                is_admin,
                job.target_id
            )
            .await,
            Ok(Ok(()))
        ),
        // A world's images and a scene's art: whoever runs the world, and
        // whoever asked for the picture.
        _ => {
            job.requested_by == Some(user_id) && !crate::auth::viewer::is_reading_as_player()
                || crate::auth::world_membership::is_dm_of_world(
                    state,
                    user_id,
                    is_admin,
                    job.world_id,
                )
                .await
                .unwrap_or(false)
        }
    }
}

/// FR-019: an image copied with its content keeps its record. Copies the
/// accepted records of `asset_kind` images on `source_target` naming
/// `source_asset` (any asset when `None`) to `new_target` in `world_id`, as
/// `new_asset` (the same asset when `None`). The copy names the requester by
/// name only: whoever copies the world is not the person who asked.
#[allow(clippy::too_many_arguments)]
pub async fn copy_records(
    conn: &mut sqlx::PgConnection,
    kind: AssetKind,
    source_target: Uuid,
    source_asset: Option<Uuid>,
    new_target: Uuid,
    new_asset: Option<Uuid>,
    world_id: Uuid,
    copied_by: Uuid,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO image_generation_jobs
             (id, world_id, target_kind, target_id, target_role, requested_by,
              requested_by_name, assistant_client, prompt, negative_prompt, shape, width,
              height, seed_requested, seed_used, worker_name, model_label,
              workflow_fingerprint, negative_prompt_support, state, deadline_at, counts_against_limit, asset_kind,
              asset_id, copied_from, created_at, updated_at, finished_at, accepted_at,
              created_by, updated_by)
         SELECT gen_random_uuid(), $5, target_kind, $3, target_role, NULL,
                requested_by_name, assistant_client, prompt, negative_prompt, shape, width,
                height, seed_requested, seed_used, worker_name, model_label,
                workflow_fingerprint, negative_prompt_support, 'accepted', deadline_at, false, asset_kind,
                COALESCE($4, asset_id), id, created_at, now(), finished_at, accepted_at,
                $6, $6
         FROM image_generation_jobs
         WHERE state = 'accepted' AND asset_kind = $1 AND target_id = $2
           AND ($7::uuid IS NULL OR asset_id = $7)",
        kind.as_str(),
        source_target,
        new_target,
        new_asset,
        world_id,
        copied_by,
        source_asset,
    )
    .execute(&mut *conn)
    .await?;
    crate::picture_references::record::copy_to_records(conn, kind.as_str(), new_target, copied_by)
        .await?;
    Ok(done.rows_affected())
}

// The two fields on each image type (contracts/graphql.md).
macro_rules! provenance_fields {
    ($ty:ty, $key:expr) => {
        #[async_graphql::ComplexObject]
        impl $ty {
            /// Made by the instance's image generator (spec 112).
            async fn generated(&self, ctx: &Context<'_>) -> async_graphql::Result<bool> {
                let key: fn(&$ty) -> Key = $key;
                generated(ctx, key(self)).await
            }

            /// The id to report it by (`reportGeneratedPicture`), for
            /// anyone who sees it. Null for an upload.
            async fn generated_picture_id(
                &self,
                ctx: &Context<'_>,
            ) -> async_graphql::Result<Option<Uuid>> {
                let key: fn(&$ty) -> Key = $key;
                Ok(record(ctx, key(self)).await?.map(|job| job.id))
            }

            /// How it was made. Null unless the reader may edit the image's
            /// target.
            async fn generation(
                &self,
                ctx: &Context<'_>,
            ) -> async_graphql::Result<Option<ImageGeneration>> {
                let key: fn(&$ty) -> Key = $key;
                generation(ctx, key(self)).await
            }
        }
    };
}

provenance_fields!(crate::graphql::types::GraphQLLoreImageAsset, |i| Key::new(
    AssetKind::Lore,
    i.id
));
provenance_fields!(crate::graphql::types::GraphQLActorImage, |i| {
    Key::actor(i.asset_id, i.actor_id)
});
provenance_fields!(
    crate::graphql::mutations_world_images::GraphQLWorldImage,
    |i| Key::new(AssetKind::World, i.id)
);
provenance_fields!(
    crate::graphql::mutations_assets::GraphQLCanvasImageAsset,
    |i| Key::new(AssetKind::Canvas, i.id)
);
provenance_fields!(crate::graphql::image_assets::SceneImage, |i| Key::new(
    AssetKind::Canvas,
    i.id
));
