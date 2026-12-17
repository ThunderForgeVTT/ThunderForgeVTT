//! Spec 110: an upload ticket, so an assistant can put an image on a lore
//! entry without the image's bytes passing through its conversation.
//!
//! 1. `requestLoreImageUpload` (scope `lore:write`) checks the caller may
//!    upload to the entry, exactly as `uploadLoreImage` does, and [`issue`]s
//!    a ticket: a one-time URL, good for [`LIFETIME`].
//! 2. `PUT /api/lore-image-uploads/{ticket}` takes the raw bytes with an
//!    `image/*` `Content-Type`, and no other credential. It [`claim`]s the
//!    ticket, then runs the app's own upload (`upload_lore_image_impl`) as
//!    the person who asked, so their rights, the pause, the size limit and
//!    transcoding are all checked again, here and now.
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
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::graphql::mutations_lore_images::{UploadLoreImageError, upload_lore_image_impl};
use crate::graphql::types::GraphQLLoreImageAsset;
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::play_pause::gate::GateError;
use crate::state::AppState;
use crate::storage::transcode::MAX_LORE_IMAGE_UPLOAD_BYTES;

/// How long a ticket works.
pub const LIFETIME: chrono::Duration = chrono::Duration::minutes(10);

/// Where a ticket is used, under `/api`.
pub const ROUTE_PREFIX: &str = "/lore-image-uploads";

/// The path a ticket's URL ends in, `/api` included.
pub fn upload_path(token: &str) -> String {
    format!("/api{ROUTE_PREFIX}/{token}")
}

/// A ticket just issued. `token` is the secret; it is not stored.
#[derive(Debug, Clone)]
pub struct Issued {
    pub id: Uuid,
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

/// Issues a ticket for `user_id` to upload one image to `lore_entry_id`.
/// The caller has already checked they may.
pub async fn issue(
    conn: &mut PgConnection,
    user_id: Uuid,
    lore_entry_id: Uuid,
    as_admin: bool,
    connection_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<Issued, sqlx::Error> {
    let id = Uuid::now_v7();
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO lore_image_upload_tickets
           (id, token_hash, user_id, lore_entry_id, as_admin, connection_id, expires_at,
            created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        id,
        hash_secret(&token),
        user_id,
        lore_entry_id,
        as_admin,
        connection_id,
        expires_at,
        now,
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
    pub lore_entry_id: Uuid,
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
    let claimed = sqlx::query_as!(
        Claimed,
        "UPDATE lore_image_upload_tickets t SET used_at = $2
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2
           AND (connection_id IS NULL OR EXISTS (
               SELECT 1 FROM assistant_connections c
               WHERE c.id = t.connection_id AND c.revoked_at IS NULL))
         RETURNING id, user_id, lore_entry_id, as_admin",
        hash,
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(claimed) = claimed {
        return Ok(Ok(claimed));
    }
    let row = sqlx::query!(
        r#"SELECT t.used_at, t.expires_at,
                  (t.connection_id IS NOT NULL AND c.revoked_at IS NOT NULL) AS "ended!"
           FROM lore_image_upload_tickets t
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
        "UPDATE lore_image_upload_tickets SET used_at = NULL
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
        "UPDATE lore_image_upload_tickets SET asset_id = $2 WHERE id = $1",
        id,
        asset_id,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// The route. No signed-in layer: the ticket is the credential.
pub fn router() -> Router<AppState> {
    Router::new().route(&format!("{ROUTE_PREFIX}/{{ticket}}"), put(upload))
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
            "This upload URL is not a ticket. Ask for one with requestLoreImageUpload.",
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

fn upload_error_response(e: UploadLoreImageError) -> Response {
    match e {
        UploadLoreImageError::Forbidden => refused(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "The person this ticket was issued to may no longer add images to this entry.",
        ),
        UploadLoreImageError::TooLarge { max, actual } => too_large(Some((max, actual))),
        UploadLoreImageError::Transcode(detail) => refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "UNREADABLE_IMAGE",
            format!("The bytes sent are not an image ThunderForge can read: {detail}"),
        ),
        UploadLoreImageError::Paused(GateError::Paused(_)) => refused(
            StatusCode::CONFLICT,
            crate::play_pause::gate::WORLD_PLAY_PAUSED,
            "Play in this world has been paused by an operator.",
        ),
        UploadLoreImageError::Paused(GateError::Unreadable(_))
        | UploadLoreImageError::Storage(_)
        | UploadLoreImageError::Database(_) => {
            tracing::warn!(error = %e, "lore image upload ticket: upload failed");
            server_error()
        }
    }
}

fn too_large(sizes: Option<(usize, usize)>) -> Response {
    let message = match sizes {
        Some((max, actual)) => {
            format!("The image is {actual} bytes; the most a lore image may be is {max}.")
        }
        None => format!(
            "The image is larger than {MAX_LORE_IMAGE_UPLOAD_BYTES} bytes, the most a lore \
             image may be."
        ),
    };
    refused(StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE", message)
}

/// The `Content-Type`'s media type, if it is an image's.
fn image_content_type(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
    let essence = value.split(';').next()?.trim().to_ascii_lowercase();
    essence
        .strip_prefix("image/")
        .is_some_and(|sub| !sub.is_empty())
        .then_some(essence)
}

/// Runs one upload on a claimed ticket. The connection is not held across
/// it: the upload takes its own.
async fn upload_claimed(
    state: &AppState,
    claimed: &Claimed,
    headers: &HeaderMap,
    body: Body,
) -> Result<GraphQLLoreImageAsset, Box<Response>> {
    // The person's standing now, not when the ticket was issued.
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Box::new(server_error()))?;
    let is_admin = sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", claimed.user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Box::new(server_error()))?;
    let disabled = crate::moderation::standing::is_disabled(&mut conn, claimed.user_id)
        .await
        .map_err(|_| Box::new(server_error()))?;
    drop(conn);
    if disabled {
        return Err(Box::new(upload_error_response(
            UploadLoreImageError::Forbidden,
        )));
    }

    let Some(content_type) = image_content_type(headers) else {
        return Err(Box::new(refused(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "NOT_AN_IMAGE",
            "Send the image's bytes with its Content-Type, such as image/webp or image/png.",
        )));
    };
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|n| n > MAX_LORE_IMAGE_UPLOAD_BYTES) {
        return Err(Box::new(too_large(None)));
    }
    // A body that stops partway is as refused as one that runs over.
    let bytes = axum::body::to_bytes(body, MAX_LORE_IMAGE_UPLOAD_BYTES)
        .await
        .map_err(|_| Box::new(too_large(None)))?;

    upload_lore_image_impl(
        state,
        claimed.user_id,
        claimed.as_admin && is_admin,
        claimed.lore_entry_id,
        None,
        content_type,
        bytes.to_vec(),
    )
    .await
    .map(GraphQLLoreImageAsset::from)
    .map_err(|e| Box::new(upload_error_response(e)))
}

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

    let outcome = upload_claimed(&state, &claimed, &headers, body).await;

    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    match outcome {
        Ok(asset) => {
            if complete(&mut conn, claimed.id, asset.id).await.is_err() {
                // The image is stored and the ticket stays used; only the
                // record of which image it stored is missing.
                tracing::warn!(ticket = %claimed.id, "lore image upload ticket not completed");
            }
            (
                StatusCode::CREATED,
                Json(json!({
                    "id": asset.id,
                    "loreEntryId": asset.lore_entry_id,
                    "url": asset.url,
                    "thumbnailUrl": asset.thumbnail_url,
                    "byteSize": asset.byte_size,
                })),
            )
                .into_response()
        }
        Err(response) => {
            if release(&mut conn, claimed.id).await.is_err() {
                tracing::warn!(ticket = %claimed.id, "lore image upload ticket not released");
            }
            *response
        }
    }
}

#[cfg(test)]
#[path = "lore_upload_tickets_tests.rs"]
mod tests;
