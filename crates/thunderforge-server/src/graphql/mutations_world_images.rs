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
use uuid::Uuid;

use crate::assets_serve::world::{full_key, thumb_key};
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::GraphQLWorld;
use crate::graphql::{app_state, authenticated_user};
use crate::models::{World, WorldImage};
use crate::play_pause::gate::{GateError, refuse_if_paused_pg};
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

    /// The role [`Self::as_str`] names.
    pub fn parse(stored: &str) -> Option<Self> {
        [Self::Icon, Self::Header, Self::Background, Self::Map]
            .into_iter()
            .find(|role| role.as_str() == stored)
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
#[graphql(name = "WorldImage", complex)]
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
    let rows = sqlx::query_as!(
        WorldImage,
        r#"SELECT id, world_id, role, uploaded_by, content_type, byte_size, width, height,
                  created_at AT TIME ZONE 'UTC' AS "created_at!"
           FROM world_images WHERE world_id = $1"#,
        world_id
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|e| Error::new(e.to_string()))?;
    Ok(GraphQLWorldImages::from_rows(rows))
}

fn forbidden() -> Error {
    Error::new("Only the Game Master can change how this world looks")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// Why a world image was not stored, for the upload and its ticket (spec
/// 111) alike.
#[derive(Debug, thiserror::Error)]
pub enum WorldImageError {
    #[error("Only the Game Master can change how this world looks")]
    Forbidden,
    #[error("play paused")]
    Paused(GateError),
    #[error("That image is too large: the limit is {} MB", .max / (1024 * 1024))]
    TooLarge { max: usize, actual: usize },
    #[error("That file could not be read as an image (PNG, JPEG, WebP or GIF)")]
    Unreadable(String),
    #[error("Failed to store the image: {0}")]
    Storage(String),
    #[error("{0}")]
    Database(String),
}

/// Not a `From` impl: async-graphql's blanket one over `Display` would
/// conflict, and would drop the codes this keeps.
pub fn world_image_error(e: WorldImageError) -> Error {
    match e {
        WorldImageError::Forbidden => forbidden(),
        WorldImageError::Paused(refused) => refused.into(),
        other => Error::new(other.to_string()),
    }
}

/// May `user_id` change `world_id`'s images right now: whoever runs the
/// world, and play not paused. Shared by the upload, its ticket (spec 111)
/// and the removal. Takes and drops its own connections; call it holding
/// none.
pub async fn authorize_world_image_upload(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> Result<(), WorldImageError> {
    let runs = is_dm_of_world(state, user_id, is_admin, world_id)
        .await
        .map_err(|e| WorldImageError::Database(e.message))?;
    if !runs {
        return Err(WorldImageError::Forbidden);
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| WorldImageError::Database("Failed to get DB connection".into()))?;
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(WorldImageError::Paused)
}

/// Whoever runs the world, and play not paused.
async fn require_gm_unpaused(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<()> {
    authorize_world_image_upload(state, user_id, is_admin, world_id)
        .await
        .map_err(world_image_error)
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
    store_world_image(
        state,
        user_id,
        is_admin,
        world_id,
        role,
        content_type,
        bytes,
    )
    .await
    .map_err(world_image_error)
}

/// [`upload_world_image_impl`] with its refusals typed, so the upload ticket
/// (spec 111) can answer each with its own status.
pub async fn store_world_image(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    role: WorldImageRole,
    content_type: String,
    bytes: Vec<u8>,
) -> Result<WorldImage, WorldImageError> {
    authorize_world_image_upload(state, user_id, is_admin, world_id).await?;

    // Spec 127 US5: off the async workers.
    let max_dimension = role.max_dimension();
    let byte_size = bytes.len() as i64;
    let renditions = crate::resilience::blocking::decode(bytes, move |b| {
        transcode_to_renditions_within(b, max_dimension)
    })
    .await
    .map_err(|e| WorldImageError::Unreadable(e.to_string()))?
    .map_err(|e| match e {
        TranscodeError::TooLarge { max, actual } => WorldImageError::TooLarge { max, actual },
        other => WorldImageError::Unreadable(other.to_string()),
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
    .map_err(|e| WorldImageError::Storage(e.to_string()))?;
    write_object(
        &cfg,
        &thumb_key(image_id),
        renditions.thumbnail_webp_bytes,
        "image/webp",
    )
    .await
    .map_err(|e| WorldImageError::Storage(e.to_string()))?;

    let row = WorldImage {
        id: image_id,
        world_id,
        role: role.as_str().to_string(),
        uploaded_by: user_id,
        content_type,
        byte_size,
        width: renditions.full_width as i32,
        height: renditions.full_height as i32,
        created_at: Utc::now().naive_utc(),
    };
    let save = async {
        let mut conn = crate::db::acquire(&state.pg).await?;
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        let replaced = sqlx::query_scalar!(
            "DELETE FROM world_images WHERE world_id = $1 AND role = $2 RETURNING id",
            world_id,
            role.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?;
        let saved = sqlx::query_as!(
            WorldImage,
            "INSERT INTO world_images
                 (id, world_id, role, uploaded_by, content_type, byte_size, width, height,
                  created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id, world_id, role, uploaded_by, content_type, byte_size, width,
                       height, created_at AT TIME ZONE 'UTC' AS \"created_at!\"",
            row.id,
            row.world_id,
            row.role,
            row.uploaded_by,
            row.content_type,
            row.byte_size,
            row.width,
            row.height,
            row.created_at.and_utc(),
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>((saved, replaced))
    };
    let (saved, replaced) = save
        .await
        .map_err(|e| WorldImageError::Database(e.to_string()))?;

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
    let removed = sqlx::query_scalar!(
        "DELETE FROM world_images WHERE world_id = $1 AND role = $2 RETURNING id",
        world_id,
        role.as_str()
    )
    .fetch_optional(&state.pg)
    .await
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
    sqlx::query_as!(
        World,
        "UPDATE worlds SET link_previews = $2 WHERE id = $1
         RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                   updated_by, created_at, updated_at, session_notes,
                   allow_player_created_actors, genie_resource_carryover_enabled,
                   default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                   allow_player_actor_art, rolls_cleared_at, players_recap,
                   players_recap_updated_at, link_previews",
        world_id,
        enabled
    )
    .fetch_one(&state.pg)
    .await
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
    /// had none. See them with `worldImages`; a new one replaces the old
    /// through `requestWorldImageUpload`, so removing first is never needed.
    #[graphql(directive = crate::mcp::directive::mcp::apply("content:delete".to_owned(), None))]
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
