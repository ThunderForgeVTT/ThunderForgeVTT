//! Spec 105 (FR-030, FR-033, FR-035): a world's look.
//!
//! Four optional images, one per role: an icon, a header, a background and
//! a map. Only whoever runs the world sets them, and not while play is
//! paused. Each upload is transcoded to WebP within its role's longest edge
//! (icon 512, header and background 2048, map 4096) with a 256 px
//! thumbnail, under the lore image's 25 MiB cap.
//!
//! The order matches lore images: authorise, transcode (an undecodable or
//! oversized file is refused before anything is written), write both
//! objects, then record the row. A replacement swaps the rows in one
//! transaction, so the world always has one image or the other, and only
//! then deletes the old objects; a failed delete leaves an orphan behind,
//! never a broken image.

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, Result as GraphQLResult, SimpleObject, Upload,
};
use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::assets_serve::world::{full_key, thumb_key};
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::GraphQLWorld;
use crate::graphql::{app_state, authenticated_user};
use crate::models::{World, WorldImage};
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{world_images, worlds};
use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, delete_object, write_object};
use crate::storage::transcode::{TranscodeError, transcode_to_renditions_within};

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum WorldImageRole {
    Icon,
    Header,
    Background,
    Map,
}

impl WorldImageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Header => "header",
            Self::Background => "background",
            Self::Map => "map",
        }
    }

    /// The longest edge the stored image may have.
    pub fn max_dimension(self) -> u32 {
        match self {
            Self::Icon => 512,
            Self::Header | Self::Background => 2048,
            Self::Map => 4096,
        }
    }
}

/// One of a world's images, as a member's browser fetches it.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "WorldImage")]
pub struct GraphQLWorldImage {
    pub id: Uuid,
    pub url: String,
    pub thumb_url: String,
    pub width: i32,
    pub height: i32,
}

impl From<WorldImage> for GraphQLWorldImage {
    fn from(image: WorldImage) -> Self {
        Self {
            id: image.id,
            url: format!("/api/world-assets/{}", image.id),
            thumb_url: format!("/api/world-assets/{}/thumb", image.id),
            width: image.width,
            height: image.height,
        }
    }
}

/// A world's four images; each is `null` until the Game Master sets it.
#[derive(SimpleObject, Clone, Debug, Default)]
#[graphql(name = "WorldImages")]
pub struct GraphQLWorldImages {
    pub icon: Option<GraphQLWorldImage>,
    pub header: Option<GraphQLWorldImage>,
    pub background: Option<GraphQLWorldImage>,
    pub map: Option<GraphQLWorldImage>,
}

impl GraphQLWorldImages {
    pub fn from_rows(rows: Vec<WorldImage>) -> Self {
        let mut images = Self::default();
        for row in rows {
            let slot = match row.role.as_str() {
                "icon" => &mut images.icon,
                "header" => &mut images.header,
                "background" => &mut images.background,
                "map" => &mut images.map,
                _ => continue,
            };
            *slot = Some(row.into());
        }
        images
    }
}

pub async fn world_images_of(
    state: &AppState,
    world_id: Uuid,
) -> GraphQLResult<GraphQLWorldImages> {
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let rows = tokio::task::spawn_blocking(move || {
        world_images::table
            .filter(world_images::world_id.eq(world_id))
            .select(WorldImage::as_select())
            .load::<WorldImage>(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|e| Error::new(e.to_string()))?;
    Ok(GraphQLWorldImages::from_rows(rows))
}

fn forbidden() -> Error {
    Error::new("Only the Game Master can change how this world looks")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// Whoever runs the world, and play not paused.
async fn require_gm_unpaused(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<()> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(forbidden());
    }
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || refuse_if_paused(&mut conn, world_id))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
        .map_err(Error::from)
}

/// Deletes an image's two objects. Failures are logged, not returned: the
/// row is already gone, so the worst case is an unreferenced object.
async fn delete_objects(state: &AppState, image_id: Uuid) {
    let cfg = RustFsConfig::resolve(state).await;
    for key in [full_key(image_id), thumb_key(image_id)] {
        if let Err(e) = delete_object(&cfg, &key).await {
            tracing::warn!(%image_id, key, error = %e, "world image object left behind");
        }
    }
}

pub async fn upload_world_image_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    role: WorldImageRole,
    content_type: String,
    bytes: Vec<u8>,
) -> GraphQLResult<WorldImage> {
    require_gm_unpaused(state, user_id, is_admin, world_id).await?;

    let renditions =
        transcode_to_renditions_within(&bytes, role.max_dimension()).map_err(|e| match e {
            TranscodeError::TooLarge { max, .. } => Error::new(format!(
                "That image is too large: the limit is {} MB",
                max / (1024 * 1024)
            )),
            _ => Error::new("That file could not be read as an image (PNG, JPEG, WebP or GIF)"),
        })?;

    let image_id = Uuid::now_v7();
    let cfg = RustFsConfig::resolve(state).await;
    write_object(
        &cfg,
        &full_key(image_id),
        renditions.full_webp_bytes,
        "image/webp",
    )
    .await
    .map_err(|e| Error::new(format!("Failed to store the image: {e}")))?;
    write_object(
        &cfg,
        &thumb_key(image_id),
        renditions.thumbnail_webp_bytes,
        "image/webp",
    )
    .await
    .map_err(|e| Error::new(format!("Failed to store the image: {e}")))?;

    let row = WorldImage {
        id: image_id,
        world_id,
        role: role.as_str().to_string(),
        uploaded_by: user_id,
        content_type,
        byte_size: bytes.len() as i64,
        width: renditions.full_width as i32,
        height: renditions.full_height as i32,
        created_at: Utc::now().naive_utc(),
    };
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let (saved, replaced) = tokio::task::spawn_blocking(move || {
        conn.transaction::<_, diesel::result::Error, _>(|conn| {
            let replaced = diesel::delete(
                world_images::table
                    .filter(world_images::world_id.eq(world_id))
                    .filter(world_images::role.eq(role.as_str())),
            )
            .returning(world_images::id)
            .get_result::<Uuid>(conn)
            .optional()?;
            let saved = diesel::insert_into(world_images::table)
                .values(&row)
                .returning(WorldImage::as_returning())
                .get_result::<WorldImage>(conn)?;
            Ok((saved, replaced))
        })
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|e| Error::new(e.to_string()))?;

    if let Some(old) = replaced {
        delete_objects(state, old).await;
    }
    Ok(saved)
}

pub async fn remove_world_image_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    role: WorldImageRole,
) -> GraphQLResult<bool> {
    require_gm_unpaused(state, user_id, is_admin, world_id).await?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let removed = tokio::task::spawn_blocking(move || {
        diesel::delete(
            world_images::table
                .filter(world_images::world_id.eq(world_id))
                .filter(world_images::role.eq(role.as_str())),
        )
        .returning(world_images::id)
        .get_result::<Uuid>(&mut conn)
        .optional()
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|e| Error::new(e.to_string()))?;

    match removed {
        Some(id) => {
            delete_objects(state, id).await;
            Ok(true)
        }
        None => Ok(false),
    }
}

pub async fn set_world_link_previews_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    enabled: bool,
) -> GraphQLResult<World> {
    // A world setting, refused while play is paused like the others.
    require_gm_unpaused(state, user_id, is_admin, world_id).await?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || {
        diesel::update(worlds::table.find(world_id))
            .set(worlds::link_previews.eq(enabled))
            .returning(World::as_returning())
            .get_result::<World>(&mut conn)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|e| Error::new(e.to_string()))
}

#[derive(Default)]
pub struct WorldImageMutation;

#[async_graphql::Object]
impl WorldImageMutation {
    /// Spec 105 (FR-030): set one of the world's images, replacing any it had.
    async fn upload_world_image(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        role: WorldImageRole,
        file: Upload,
    ) -> GraphQLResult<GraphQLWorldImage> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let upload = file.value(ctx).map_err(|e| Error::new(e.to_string()))?;
        let content_type = upload
            .content_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut upload.into_read(), &mut bytes)
            .map_err(|e| Error::new(format!("failed to read upload: {e}")))?;
        let image = upload_world_image_impl(
            state,
            user.user_id,
            user.is_admin,
            world_id,
            role,
            content_type,
            bytes,
        )
        .await?;
        Ok(image.into())
    }

    /// Spec 105 (FR-030): clear one of the world's images. `false` if it
    /// had none.
    async fn remove_world_image(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        role: WorldImageRole,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        remove_world_image_impl(state, user.user_id, user.is_admin, world_id, role).await
    }

    /// Spec 105 (FR-035): whether a shared link to this world unfurls as a
    /// card with its name, description, icon and header.
    async fn set_world_link_previews(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        enabled: bool,
    ) -> GraphQLResult<GraphQLWorld> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let world =
            set_world_link_previews_impl(state, user.user_id, user.is_admin, world_id, enabled)
                .await?;
        Ok(world.into())
    }
}

#[cfg(test)]
#[path = "mutations_world_images_tests.rs"]
mod tests;
