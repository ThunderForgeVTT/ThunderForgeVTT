//! Spec 110 and 111: an upload ticket, so an assistant can put an image on a
//! lore entry, an actor, a world or a scene without the image's bytes
//! passing through its conversation.
//!
//! 1. A request tool (`requestLoreImageUpload`, `requestActorImageUpload`,
//!    `requestWorldImageUpload`, `requestSceneImageUpload`) checks the caller
//!    may upload to its [`Target`], exactly as the app's upload does, and
//!    [`issue`]s a ticket: a one-time URL, good for [`LIFETIME`].
//! 2. `PUT /api/image-uploads/{ticket}` (and spec 110's
//!    `/api/lore-image-uploads/{ticket}`) takes the raw bytes with an
//!    `image/*` `Content-Type`, and no other credential. It [`claim`]s the
//!    ticket, then runs the target's own upload as the person who asked, so
//!    their rights, the pause, the size limit and transcoding are all checked
//!    again, here and now.
//! 3. A stored image [`complete`]s the ticket; a refused upload
//!    [`release`]s it, so a wrong file can be corrected within the window.
//!
//! The secret is shown once, in the URL, and stored only as its SHA-256
//! hash. Traces record the route template, never the path, so it is not
//! logged either.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::graphql::mutations_actor_images::{UploadActorImageError, upload_actor_image_impl};
use crate::graphql::mutations_assets::{
    GraphQLCanvasImageAssetKind, UploadCanvasImageError, upload_canvas_image_impl,
};
use crate::graphql::mutations_lore_images::{UploadLoreImageError, upload_lore_image_impl};
use crate::graphql::mutations_world_images::{
    GraphQLWorldImage, WorldImageError, WorldImageRole, store_world_image,
};
use crate::graphql::types::{GraphQLActorImage, GraphQLLoreImageAsset};
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::picture_references::depicted::Depicted;
use crate::play_pause::gate::{GateError, WORLD_PLAY_PAUSED};
use crate::state::AppState;
use crate::storage::transcode::{MAX_LORE_IMAGE_UPLOAD_BYTES, MAX_UPLOAD_BYTES};

/// How long a ticket works.
pub const LIFETIME: chrono::Duration = chrono::Duration::minutes(10);

/// Where a ticket is used, under `/api`.
pub const ROUTE_PREFIX: &str = "/image-uploads";
/// Spec 110's path, still taking any ticket: a URL handed out before spec
/// 111 works until it expires.
pub const LORE_ROUTE_PREFIX: &str = "/lore-image-uploads";

/// The path a ticket's URL ends in, `/api` included.
pub fn upload_path(token: &str) -> String {
    format!("/api{ROUTE_PREFIX}/{token}")
}

/// A ticket's whole URL: `origin` (an assistant's call has one) before the
/// path, or the path alone.
pub fn upload_url(origin: Option<&str>, token: &str) -> String {
    let origin = origin.unwrap_or_default().trim_end_matches('/');
    format!("{origin}{}", upload_path(token))
}

/// What a ticket uploads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A lore entry; the image is the entry's to use as cover, lead or in
    /// its text.
    Lore { entry_id: Uuid },
    /// An actor's image in one role (`portrait` or `token`), replacing any.
    Actor { actor_id: Uuid, role: String },
    /// One of the world's own images, replacing any in that role.
    World {
        world_id: Uuid,
        role: WorldImageRole,
    },
    /// A scene's art: a background to set, or pasted art.
    Scene {
        scene_id: Uuid,
        kind: GraphQLCanvasImageAssetKind,
    },
    /// Spec 112: a generated picture, returned by the requester's local AI
    /// suite for one job. Stored as a candidate, never on the target yet.
    Generation { job_id: Uuid },
    /// Spec 129: a character's reference sheet, with the short description
    /// and the answer (spec 131) it is stored with; a ticket issued before
    /// the question has none.
    ActorSheet {
        actor_id: Uuid,
        subject: String,
        depicted: Option<Depicted>,
    },
    /// Spec 129: the picture of one of a location's views.
    PlaceView { view_id: Uuid },
}

fn canvas_kind_str(kind: GraphQLCanvasImageAssetKind) -> &'static str {
    match kind {
        GraphQLCanvasImageAssetKind::Background => "background",
        GraphQLCanvasImageAssetKind::Pasted => "pasted",
    }
}

impl Target {
    /// The stored `target_kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Lore { .. } => "lore",
            Self::Actor { .. } => "actor",
            Self::World { .. } => "world",
            Self::Scene { .. } => "scene",
            Self::Generation { .. } => "generation",
            Self::ActorSheet { .. } => "actor_sheet",
            Self::PlaceView { .. } => "place_view",
        }
    }

    pub fn id(&self) -> Uuid {
        match self {
            Self::Lore { entry_id } => *entry_id,
            Self::Actor { actor_id, .. } => *actor_id,
            Self::World { world_id, .. } => *world_id,
            Self::Scene { scene_id, .. } => *scene_id,
            Self::Generation { job_id } => *job_id,
            Self::ActorSheet { actor_id, .. } => *actor_id,
            Self::PlaceView { view_id } => *view_id,
        }
    }

    /// The stored `role`: an actor's or world's role, a scene image's kind.
    pub fn role(&self) -> Option<String> {
        match self {
            Self::Lore { .. } => None,
            Self::Actor { role, .. } => Some(role.clone()),
            Self::World { role, .. } => Some(role.as_str().to_owned()),
            Self::Scene { kind, .. } => Some(canvas_kind_str(*kind).to_owned()),
            Self::Generation { .. } | Self::ActorSheet { .. } | Self::PlaceView { .. } => None,
        }
    }

    /// The stored `subject`: a reference sheet's short description.
    fn subject(&self) -> Option<&str> {
        match self {
            Self::ActorSheet { subject, .. } => Some(subject),
            _ => None,
        }
    }

    /// The stored answer beside it.
    fn depicted(&self) -> Option<&Depicted> {
        match self {
            Self::ActorSheet { depicted, .. } => depicted.as_ref(),
            _ => None,
        }
    }

    /// The row's columns back as a target; `None` for one no ticket makes.
    pub fn from_row(
        kind: &str,
        id: Uuid,
        role: Option<&str>,
        subject: Option<String>,
        depicted: Option<Depicted>,
    ) -> Option<Self> {
        Some(match (kind, role) {
            ("lore", _) => Self::Lore { entry_id: id },
            ("generation", _) => Self::Generation { job_id: id },
            ("place_view", _) => Self::PlaceView { view_id: id },
            ("actor_sheet", _) => Self::ActorSheet {
                actor_id: id,
                subject: subject?,
                depicted,
            },
            ("actor", Some(role)) => Self::Actor {
                actor_id: id,
                role: role.to_owned(),
            },
            ("world", Some(role)) => Self::World {
                world_id: id,
                role: WorldImageRole::parse(role)?,
            },
            ("scene", Some("background")) => Self::Scene {
                scene_id: id,
                kind: GraphQLCanvasImageAssetKind::Background,
            },
            ("scene", Some("pasted")) => Self::Scene {
                scene_id: id,
                kind: GraphQLCanvasImageAssetKind::Pasted,
            },
            _ => return None,
        })
    }

    /// The most bytes the target's own upload takes.
    pub fn max_bytes(&self) -> usize {
        match self {
            Self::Scene { .. } | Self::Generation { .. } => MAX_UPLOAD_BYTES,
            _ => MAX_LORE_IMAGE_UPLOAD_BYTES,
        }
    }
}

/// A ticket just issued. `token` is the secret; it is not stored.
#[derive(Debug, Clone)]
pub struct Issued {
    pub id: Uuid,
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

/// Issues a ticket for `user_id` to upload one image to `target`. The caller
/// has already checked they may.
pub async fn issue(
    conn: &mut PgConnection,
    user_id: Uuid,
    target: &Target,
    as_admin: bool,
    connection_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<Issued, sqlx::Error> {
    let id = Uuid::now_v7();
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO image_upload_tickets
           (id, token_hash, user_id, target_kind, target_id, role, as_admin, connection_id,
            expires_at, created_at, subject, depicted_as, depicted_words)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        id,
        hash_secret(&token),
        user_id,
        target.kind(),
        target.id(),
        target.role(),
        as_admin,
        connection_id,
        expires_at,
        now,
        target.subject(),
        target.depicted().map(|d| d.depicted_as.as_str()),
        target.depicted().and_then(|d| d.words.as_deref()),
    )
    .execute(&mut *conn)
    .await?;
    Ok(Issued {
        id,
        token,
        expires_at,
    })
}

/// A ticket claimed for one upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    pub id: Uuid,
    pub user_id: Uuid,
    pub target: Target,
    pub as_admin: bool,
}

/// Why a ticket did not open. Someone else's ticket is just as unknown as a
/// made-up one: the URL is the whole credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    Used,
    Expired,
    /// The assistant connection that asked for it has ended.
    Ended,
}

/// Claims `token` for one upload. One conditional update, so two uploads
/// racing on a ticket cannot both have it.
pub async fn claim(
    conn: &mut PgConnection,
    token: &str,
    now: DateTime<Utc>,
) -> Result<Result<Claimed, Refusal>, sqlx::Error> {
    let hash = hash_secret(token);
    let claimed = sqlx::query!(
        "UPDATE image_upload_tickets t SET used_at = $2
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2
           AND (connection_id IS NULL OR EXISTS (
               SELECT 1 FROM assistant_connections c
               WHERE c.id = t.connection_id AND c.revoked_at IS NULL))
         RETURNING id, user_id, target_kind, target_id, role, as_admin, subject,
                   depicted_as, depicted_words",
        hash,
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = claimed {
        let target = Target::from_row(
            &row.target_kind,
            row.target_id,
            row.role.as_deref(),
            row.subject,
            Depicted::from_row(row.depicted_as.as_deref(), row.depicted_words),
        )
        .ok_or_else(|| sqlx::Error::Protocol("a ticket with an unknown target".into()))?;
        return Ok(Ok(Claimed {
            id: row.id,
            user_id: row.user_id,
            target,
            as_admin: row.as_admin,
        }));
    }
    let row = sqlx::query!(
        r#"SELECT t.used_at, t.expires_at,
                  (t.connection_id IS NOT NULL AND c.revoked_at IS NOT NULL) AS "ended!"
           FROM image_upload_tickets t
           LEFT JOIN assistant_connections c ON c.id = t.connection_id
           WHERE t.token_hash = $1"#,
        hash,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(Err(match row {
        None => Refusal::Unknown,
        Some(r) if r.used_at.is_some() => Refusal::Used,
        Some(r) if r.expires_at <= now => Refusal::Expired,
        Some(r) if r.ended => Refusal::Ended,
        // Claimed by a racing upload between the two statements.
        Some(_) => Refusal::Used,
    }))
}

/// Gives a claimed ticket back after a refused upload.
pub async fn release(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE image_upload_tickets SET used_at = NULL
         WHERE id = $1 AND asset_id IS NULL",
        id,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// Records the image a claimed ticket stored; the ticket stays used.
pub async fn complete(
    conn: &mut PgConnection,
    id: Uuid,
    asset_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE image_upload_tickets SET asset_id = $2 WHERE id = $1",
        id,
        asset_id,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// The route, at both paths. No signed-in layer: the ticket is the
/// credential.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(&format!("{ROUTE_PREFIX}/{{ticket}}"), put(upload))
        .route(&format!("{LORE_ROUTE_PREFIX}/{{ticket}}"), put(upload))
}

fn refused(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "code": code, "message": message.into() })),
    )
        .into_response()
}

fn server_error() -> Response {
    refused(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        "The upload could not be stored. Try again shortly.",
    )
}

fn refusal_response(refusal: Refusal) -> Response {
    match refusal {
        Refusal::Unknown => refused(
            StatusCode::NOT_FOUND,
            "TICKET_UNKNOWN",
            "This upload URL is not a ticket. Ask for one with the request tool for what the \
             image is for (requestLoreImageUpload, requestActorImageUpload, \
             requestActorSheetUpload, requestPlaceViewUpload, requestWorldImageUpload or \
             requestSceneImageUpload).",
        ),
        Refusal::Used => refused(
            StatusCode::GONE,
            "TICKET_USED",
            "This upload URL has already been used. Ask for a new one.",
        ),
        Refusal::Expired => refused(
            StatusCode::GONE,
            "TICKET_EXPIRED",
            "This upload URL has expired. Ask for a new one.",
        ),
        Refusal::Ended => refused(
            StatusCode::GONE,
            "TICKET_EXPIRED",
            "The assistant connection that asked for this upload URL has ended.",
        ),
    }
}

/// Why a target's own upload refused, whichever target it was.
#[derive(Debug)]
enum Stopped {
    Forbidden(String),
    Paused,
    TooLarge {
        max: usize,
        actual: Option<usize>,
    },
    Unreadable(String),
    /// What was asked for is not something the target takes (an unknown
    /// actor role).
    BadRequest(String),
    /// No image `Content-Type`.
    NotAnImage,
    Failed(String),
}

impl Stopped {
    fn into_response(self) -> Response {
        match self {
            Stopped::Forbidden(message) => refused(StatusCode::FORBIDDEN, "FORBIDDEN", message),
            Stopped::Paused => refused(
                StatusCode::CONFLICT,
                WORLD_PLAY_PAUSED,
                "Play in this world has been paused by an operator.",
            ),
            Stopped::TooLarge { max, actual } => {
                let message = match actual {
                    Some(actual) => {
                        format!("The image is {actual} bytes; the most this image may be is {max}.")
                    }
                    None => format!("The image is larger than {max} bytes, the most it may be."),
                };
                refused(StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE", message)
            }
            Stopped::Unreadable(detail) => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "UNREADABLE_IMAGE",
                format!("The bytes sent are not an image ThunderForge can read: {detail}"),
            ),
            Stopped::BadRequest(message) => {
                refused(StatusCode::BAD_REQUEST, "BAD_REQUEST", message)
            }
            Stopped::NotAnImage => refused(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "NOT_AN_IMAGE",
                "Send the image's bytes with its Content-Type, such as image/webp or image/png.",
            ),
            Stopped::Failed(detail) => {
                tracing::warn!(error = %detail, "image upload ticket: upload failed");
                server_error()
            }
        }
    }
}

fn gate(e: GateError) -> Stopped {
    match e {
        GateError::Paused(_) => Stopped::Paused,
        GateError::Unreadable(detail) => Stopped::Failed(detail),
    }
}

impl From<UploadLoreImageError> for Stopped {
    fn from(e: UploadLoreImageError) -> Self {
        match e {
            UploadLoreImageError::Forbidden => Stopped::Forbidden(
                "The person this ticket was issued to may no longer add images to this entry."
                    .into(),
            ),
            UploadLoreImageError::TooLarge { max, actual } => Stopped::TooLarge {
                max,
                actual: Some(actual),
            },
            UploadLoreImageError::Transcode(detail) => Stopped::Unreadable(detail),
            UploadLoreImageError::Paused(e) => gate(e),
            e @ (UploadLoreImageError::Storage(_) | UploadLoreImageError::Database(_)) => {
                Stopped::Failed(e.to_string())
            }
        }
    }
}

impl From<UploadActorImageError> for Stopped {
    fn from(e: UploadActorImageError) -> Self {
        match e {
            UploadActorImageError::Forbidden(refusal) => Stopped::Forbidden(format!(
                "The person this ticket was issued to may no longer change this character's \
                 images: {}",
                refusal.message()
            )),
            e @ (UploadActorImageError::UnknownRole(_) | UploadActorImageError::HeroSpec(_)) => {
                Stopped::BadRequest(e.to_string())
            }
            UploadActorImageError::TooLarge { max, actual } => Stopped::TooLarge {
                max,
                actual: Some(actual),
            },
            UploadActorImageError::Transcode(detail) => Stopped::Unreadable(detail),
            UploadActorImageError::Paused(e) => {
                let paused = e
                    .extensions
                    .as_ref()
                    .and_then(|ext| ext.get("code"))
                    .is_some_and(|code| *code == async_graphql::Value::from(WORLD_PLAY_PAUSED));
                if paused {
                    Stopped::Paused
                } else {
                    Stopped::Failed(e.message)
                }
            }
            e @ (UploadActorImageError::Storage(_) | UploadActorImageError::Database(_)) => {
                Stopped::Failed(e.to_string())
            }
        }
    }
}

impl From<WorldImageError> for Stopped {
    fn from(e: WorldImageError) -> Self {
        match e {
            WorldImageError::Forbidden => Stopped::Forbidden(
                "The person this ticket was issued to no longer runs this world.".into(),
            ),
            WorldImageError::Paused(e) => gate(e),
            WorldImageError::TooLarge { max, actual } => Stopped::TooLarge {
                max,
                actual: Some(actual),
            },
            WorldImageError::Unreadable(detail) => Stopped::Unreadable(detail),
            e @ (WorldImageError::Storage(_) | WorldImageError::Database(_)) => {
                Stopped::Failed(e.to_string())
            }
        }
    }
}

impl From<UploadCanvasImageError> for Stopped {
    fn from(e: UploadCanvasImageError) -> Self {
        match e {
            UploadCanvasImageError::Forbidden => Stopped::Forbidden(
                "The person this ticket was issued to is no longer a member of this world.".into(),
            ),
            UploadCanvasImageError::TooLarge { max, actual } => Stopped::TooLarge {
                max,
                actual: Some(actual),
            },
            UploadCanvasImageError::Transcode(detail) => Stopped::Unreadable(detail),
            UploadCanvasImageError::Paused(e) => gate(e),
            e @ (UploadCanvasImageError::Storage(_) | UploadCanvasImageError::Database(_)) => {
                Stopped::Failed(e.to_string())
            }
        }
    }
}

/// The `Content-Type`'s media type, if it is an image's.
pub(crate) fn image_content_type(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
    let essence = value.split(';').next()?.trim().to_ascii_lowercase();
    essence
        .strip_prefix("image/")
        .is_some_and(|sub| !sub.is_empty())
        .then_some(essence)
}

/// Why a reference sheet or view was not stored, from the refusal's code.
fn reference_stopped(e: async_graphql::Error) -> Stopped {
    let code = match e.extensions.as_ref().and_then(|ext| ext.get("code")) {
        Some(async_graphql::Value::String(code)) => code.as_str(),
        _ => "",
    };
    match code {
        WORLD_PLAY_PAUSED => Stopped::Paused,
        "FORBIDDEN" | "FEATURE_OFF" => Stopped::Forbidden(e.message),
        "UNUSABLE_PICTURE" => Stopped::Unreadable(e.message),
        "BAD_INPUT" | "NOT_FOUND" | "NOT_A_PLACE" => Stopped::BadRequest(e.message),
        _ => Stopped::Failed(e.message),
    }
}

/// What a stored image answers with, and the id the ticket records.
struct Stored {
    asset_id: Uuid,
    answer: Value,
}

/// Runs the target's own upload, as the person the ticket was issued to.
async fn store(
    state: &AppState,
    claimed: &Claimed,
    is_admin: bool,
    content_type: String,
    bytes: Vec<u8>,
) -> Result<Stored, Stopped> {
    let user_id = claimed.user_id;
    match &claimed.target {
        Target::Generation { .. } => Err(Stopped::BadRequest(
            "A generated picture is received by its job, not stored here.".into(),
        )),
        Target::Lore { entry_id } => {
            let asset: GraphQLLoreImageAsset = upload_lore_image_impl(
                state,
                user_id,
                is_admin,
                *entry_id,
                None,
                content_type,
                bytes,
            )
            .await?
            .into();
            Ok(Stored {
                asset_id: asset.id,
                answer: json!({
                    "kind": "lore",
                    "id": asset.id,
                    "loreEntryId": asset.lore_entry_id,
                    "url": asset.url,
                    "thumbnailUrl": asset.thumbnail_url,
                    "byteSize": asset.byte_size,
                }),
            })
        }
        Target::Actor { actor_id, role } => {
            let image: GraphQLActorImage = upload_actor_image_impl(
                state,
                user_id,
                is_admin,
                *actor_id,
                role.clone(),
                bytes,
                None,
            )
            .await?
            .into();
            Ok(Stored {
                asset_id: image.asset_id,
                answer: json!({
                    "kind": "actor",
                    "id": image.id,
                    "actorId": image.actor_id,
                    "role": image.role,
                    "assetId": image.asset_id,
                    "url": image.url,
                    "thumbnailUrl": image.thumbnail_url,
                }),
            })
        }
        Target::ActorSheet {
            actor_id,
            subject,
            depicted,
        } => {
            let picture = crate::picture_references::graphql::store_upload(
                state,
                user_id,
                is_admin,
                *actor_id,
                subject,
                depicted.clone(),
                bytes,
            )
            .await
            .map_err(reference_stopped)?;
            Ok(Stored {
                asset_id: picture.version_id,
                answer: json!({
                    "kind": "actorSheet",
                    "id": picture.version_id,
                    "actorId": actor_id,
                    "version": picture.version,
                    "url": picture.url,
                    "width": picture.width,
                    "height": picture.height,
                }),
            })
        }
        Target::PlaceView { view_id } => {
            let picture = crate::picture_references::graphql_views::store_upload(
                state, user_id, is_admin, *view_id, bytes,
            )
            .await
            .map_err(reference_stopped)?;
            Ok(Stored {
                asset_id: picture.version_id,
                answer: json!({
                    "kind": "placeView",
                    "id": picture.version_id,
                    "viewId": view_id,
                    "version": picture.version,
                    "url": picture.url,
                    "width": picture.width,
                    "height": picture.height,
                }),
            })
        }
        Target::World { world_id, role } => {
            let image: GraphQLWorldImage = store_world_image(
                state,
                user_id,
                is_admin,
                *world_id,
                *role,
                content_type,
                bytes,
            )
            .await?
            .into();
            Ok(Stored {
                asset_id: image.id,
                answer: json!({
                    "kind": "world",
                    "id": image.id,
                    "worldId": world_id,
                    "role": role.as_str(),
                    "url": image.url,
                    "thumbUrl": image.thumb_url,
                    "width": image.width,
                    "height": image.height,
                }),
            })
        }
        Target::Scene { scene_id, kind } => {
            let world_id = {
                let mut conn = crate::db::acquire(&state.pg)
                    .await
                    .map_err(|e| Stopped::Failed(e.to_string()))?;
                sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|e| Stopped::Failed(e.to_string()))?
            };
            let Some(world_id) = world_id else {
                return Err(Stopped::Forbidden("This scene no longer exists.".into()));
            };
            let asset =
                upload_canvas_image_impl(state, user_id, world_id, *scene_id, *kind, bytes).await?;
            Ok(Stored {
                asset_id: asset.asset_id,
                answer: json!({
                    "kind": "scene",
                    "id": asset.asset_id,
                    "sceneId": scene_id,
                    "worldId": world_id,
                    "imageKind": canvas_kind_str(*kind).to_ascii_uppercase(),
                    "url": format!("/api/canvas-assets/{}.webp", asset.asset_id),
                    "width": asset.width_px,
                    "height": asset.height_px,
                    "byteSize": asset.byte_size,
                }),
            })
        }
    }
}

/// Runs one upload on a claimed ticket. The connection is not held across
/// it: the upload takes its own.
async fn upload_claimed(
    state: &AppState,
    claimed: &Claimed,
    headers: &HeaderMap,
    body: Body,
) -> Result<Stored, Stopped> {
    // The person's standing now, not when the ticket was issued.
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| Stopped::Failed(e.to_string()))?;
    let is_admin = sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", claimed.user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| Stopped::Failed(e.to_string()))?;
    let disabled = crate::moderation::standing::is_disabled(&mut conn, claimed.user_id)
        .await
        .map_err(|e| Stopped::Failed(e.to_string()))?;
    drop(conn);
    if disabled {
        return Err(Stopped::Forbidden(
            "The account this ticket was issued to may not upload images.".into(),
        ));
    }

    let Some(content_type) = image_content_type(headers) else {
        return Err(Stopped::NotAnImage);
    };
    let max = claimed.target.max_bytes();
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|n| n > max) {
        return Err(Stopped::TooLarge { max, actual: None });
    }
    // A body that stops partway is as refused as one that runs over.
    let bytes = axum::body::to_bytes(body, max)
        .await
        .map_err(|_| Stopped::TooLarge { max, actual: None })?;

    store(
        state,
        claimed,
        claimed.as_admin && is_admin,
        content_type,
        bytes.to_vec(),
    )
    .await
}

/// `PUT /api/image-uploads/{ticket}`, and spec 110's
/// `PUT /api/lore-image-uploads/{ticket}`.
async fn upload(
    State(state): State<AppState>,
    Path(ticket): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let claimed = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return server_error();
        };
        match claim(&mut conn, &ticket, Utc::now()).await {
            Ok(Ok(claimed)) => claimed,
            Ok(Err(refusal)) => return refusal_response(refusal),
            Err(_) => return server_error(),
        }
    };

    if let Target::Generation { job_id } = claimed.target {
        return crate::image_generation::candidate::receive(
            &state, claimed.id, job_id, &headers, body,
        )
        .await;
    }

    let outcome = upload_claimed(&state, &claimed, &headers, body).await;

    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    match outcome {
        Ok(stored) => {
            if complete(&mut conn, claimed.id, stored.asset_id)
                .await
                .is_err()
            {
                // The image is stored and the ticket stays used; only the
                // record of which image it stored is missing.
                tracing::warn!(ticket = %claimed.id, "image upload ticket not completed");
            }
            (StatusCode::CREATED, Json(stored.answer)).into_response()
        }
        Err(stopped) => {
            if release(&mut conn, claimed.id).await.is_err() {
                tracing::warn!(ticket = %claimed.id, "image upload ticket not released");
            }
            stopped.into_response()
        }
    }
}

#[cfg(test)]
#[path = "image_upload_tickets_tests.rs"]
mod tests;
