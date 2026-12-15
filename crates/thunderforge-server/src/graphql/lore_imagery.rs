//! Spec 108 US1: an entry's cover (with its focal point), its lead image
//! and caption, and its drop cap.
//!
//! Both images are the entry's own uploaded lore images (research R1), so
//! storage, limits and the visibility check at `/lore-assets/{id}` are the
//! ones every lore image already has. The focal point is two numbers the
//! page turns into `object-position`, so every crop keeps it in frame
//! without a rendition per width.

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, MaybeUndefined, Result as GraphQLResult,
    SimpleObject,
};
use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::{GateError, carried, refuse_if_paused};
use crate::schema::{world_lore_entries, world_lore_image_assets};
use crate::state::AppState;

/// Longest caption, in characters.
pub const MAX_CAPTION_CHARS: usize = 280;

/// An entry's images, as stored.
#[derive(Debug, Clone, Default)]
pub struct Imagery {
    pub cover_asset_id: Option<Uuid>,
    pub cover_focal_x: f32,
    pub cover_focal_y: f32,
    pub lead_asset_id: Option<Uuid>,
    pub lead_caption: Option<String>,
}

impl Imagery {
    pub fn cover(&self) -> Option<LoreImage> {
        self.cover_asset_id.map(|id| LoreImage {
            asset_id: id,
            url: format!("/lore-assets/{id}"),
            thumbnail_url: format!("/lore-assets/{id}/thumb"),
            focal_x: f64::from(self.cover_focal_x),
            focal_y: f64::from(self.cover_focal_y),
        })
    }

    pub fn lead(&self) -> Option<LoreLeadImage> {
        self.lead_asset_id.map(|id| LoreLeadImage {
            asset_id: id,
            url: format!("/lore-assets/{id}"),
            thumbnail_url: format!("/lore-assets/{id}/thumb"),
            caption: self.lead_caption.clone(),
        })
    }
}

/// An entry's cover.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreImage {
    pub asset_id: Uuid,
    pub url: String,
    pub thumbnail_url: String,
    /// The focal point, 0 (left) to 1 (right).
    pub focal_x: f64,
    /// The focal point, 0 (top) to 1 (bottom).
    pub focal_y: f64,
}

/// The image beside an entry's opening paragraph.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreLeadImage {
    pub asset_id: Uuid,
    pub url: String,
    pub thumbnail_url: String,
    pub caption: Option<String>,
}

/// What to change about an entry's look. A field left out stays as it is;
/// an image set to null is taken off the entry.
#[derive(InputObject, Debug, Clone)]
pub struct LoreEntryImageryInput {
    pub lore_entry_id: Uuid,
    pub cover_asset_id: MaybeUndefined<Uuid>,
    pub cover_focal_x: Option<f64>,
    pub cover_focal_y: Option<f64>,
    pub lead_asset_id: MaybeUndefined<Uuid>,
    pub lead_caption: MaybeUndefined<String>,
    pub drop_cap: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImageryError {
    #[error("database error: {0}")]
    Database(String),
    #[error("lore entry not found")]
    NotFound,
    #[error("that image belongs to another entry; upload it to this one first")]
    OtherEntry,
    #[error("a focal point is a number from 0 to 1")]
    BadFocalPoint,
    #[error("a caption is at most {MAX_CAPTION_CHARS} characters")]
    CaptionTooLong,
    #[error("play paused")]
    Paused(GateError),
}

impl From<diesel::result::Error> for ImageryError {
    fn from(e: diesel::result::Error) -> Self {
        match carried(&e) {
            Some(refused) => ImageryError::Paused(refused),
            None => ImageryError::Database(e.to_string()),
        }
    }
}

fn to_graphql_error(e: ImageryError) -> Error {
    let msg = e.to_string();
    match e {
        ImageryError::Paused(refused) => refused.into(),
        ImageryError::NotFound => {
            Error::new(msg).extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
        }
        _ => Error::new(msg),
    }
}

fn focal(value: Option<f64>) -> Result<Option<f32>, ImageryError> {
    match value {
        None => Ok(None),
        Some(v) if v.is_finite() && (0.0..=1.0).contains(&v) => Ok(Some(v as f32)),
        Some(_) => Err(ImageryError::BadFocalPoint),
    }
}

/// Testable core of `setLoreEntryImagery`: whoever may edit the entry sets
/// its cover, focal point, lead image, caption and drop cap, from images
/// uploaded to this entry.
pub async fn set_lore_entry_imagery_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: LoreEntryImageryInput,
) -> Result<LoreEntry, ImageryError> {
    require_lore_permission(
        state,
        user_id,
        is_admin,
        input.lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .map_err(|_| ImageryError::NotFound)?;

    let focal_x = focal(input.cover_focal_x)?;
    let focal_y = focal(input.cover_focal_y)?;
    let caption = match &input.lead_caption {
        MaybeUndefined::Value(text) => {
            let text = text.trim();
            if text.chars().count() > MAX_CAPTION_CHARS {
                return Err(ImageryError::CaptionTooLong);
            }
            MaybeUndefined::Value((!text.is_empty()).then(|| text.to_string()))
        }
        MaybeUndefined::Null => MaybeUndefined::Value(None),
        MaybeUndefined::Undefined => MaybeUndefined::Undefined,
    };

    let entry_id = input.lore_entry_id;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|e| ImageryError::Database(e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        conn.transaction::<LoreEntry, ImageryError, _>(|conn| {
            let existing = world_lore_entries::table
                .find(entry_id)
                .select(LoreEntry::as_select())
                .first::<LoreEntry>(conn)
                .optional()?
                .ok_or(ImageryError::NotFound)?;
            refuse_if_paused(conn, existing.world_id).map_err(ImageryError::Paused)?;

            let mut own_image = |asset: Option<Uuid>| -> Result<Option<Uuid>, ImageryError> {
                let Some(asset) = asset else { return Ok(None) };
                let owner = world_lore_image_assets::table
                    .find(asset)
                    .select(world_lore_image_assets::lore_entry_id)
                    .first::<Uuid>(conn)
                    .optional()?;
                match owner {
                    Some(owner) if owner == entry_id => Ok(Some(asset)),
                    _ => Err(ImageryError::OtherEntry),
                }
            };
            let cover = match input.cover_asset_id {
                MaybeUndefined::Undefined => existing.cover_asset_id,
                MaybeUndefined::Null => None,
                MaybeUndefined::Value(id) => own_image(Some(id))?,
            };
            let lead = match input.lead_asset_id {
                MaybeUndefined::Undefined => existing.lead_asset_id,
                MaybeUndefined::Null => None,
                MaybeUndefined::Value(id) => own_image(Some(id))?,
            };
            let caption = match caption {
                MaybeUndefined::Value(text) => text,
                _ => existing.lead_caption.clone(),
            };

            diesel::update(world_lore_entries::table.find(entry_id))
                .set((
                    world_lore_entries::cover_asset_id.eq(cover),
                    world_lore_entries::cover_focal_x.eq(focal_x.unwrap_or(existing.cover_focal_x)),
                    world_lore_entries::cover_focal_y.eq(focal_y.unwrap_or(existing.cover_focal_y)),
                    world_lore_entries::lead_asset_id.eq(lead),
                    world_lore_entries::lead_caption.eq(caption),
                    world_lore_entries::drop_cap.eq(input.drop_cap.unwrap_or(existing.drop_cap)),
                    world_lore_entries::updated_at.eq(Utc::now().naive_utc()),
                ))
                .execute(conn)?;
            world_lore_entries::table
                .find(entry_id)
                .select(LoreEntry::as_select())
                .first::<LoreEntry>(conn)
                .map_err(ImageryError::from)
        })
    })
    .await
    .map_err(|_| ImageryError::Database("Failed to spawn blocking task".to_string()))?
}

#[derive(Default)]
pub struct LoreImageryMutation;

#[async_graphql::Object]
impl LoreImageryMutation {
    /// Set an entry's cover and its focal point, its lead image and
    /// caption, and its drop cap, from images already uploaded to the
    /// entry. A field left out stays as it is; an image set to null is
    /// taken off.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn set_lore_entry_imagery(
        &self,
        ctx: &Context<'_>,
        input: LoreEntryImageryInput,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        set_lore_entry_imagery_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLLoreEntry::from)
            .map_err(to_graphql_error)
    }
}

#[cfg(test)]
#[path = "lore_imagery_tests.rs"]
mod tests;
