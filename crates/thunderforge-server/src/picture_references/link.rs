//! `pictureReferenceLink`: a link an assistant can hand on, or fetch, to see
//! an approved reference picture. The app shows the same picture behind the
//! person's session (`serve`); an assistant has none, so the secret in the
//! URL is the credential, good for ten minutes and one successful fetch, as
//! `image_generation::candidate_link`'s is.
//!
//! The person's rights are checked when the link is made and again when it
//! is fetched. Every refusal at the route is a bare 404.

use async_graphql::{Context, Object, Result as GraphQLResult, SimpleObject};
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::graphql::require_on;
use super::{ask, database, serve::object_for, unavailable};
use crate::graphql::app_state;
use crate::image_generation::admission::Requester;
use crate::image_generation::graphql::requester;
use crate::mcp::directive::mcp;
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::state::AppState;
use crate::storage::rustfs::{self, RustFsConfig};

/// How long a link works.
pub const LIFETIME: chrono::Duration = chrono::Duration::minutes(10);

/// Where a link is fetched, under `/api`.
pub const ROUTE_PREFIX: &str = "/picture-reference-links";

/// A link to an approved reference picture.
#[derive(SimpleObject, Debug, Clone)]
pub struct PictureReferenceLink {
    /// Fetch it once, within ten minutes, with no other credential.
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

fn link_url(origin: Option<&str>, token: &str) -> String {
    let origin = origin.unwrap_or_default().trim_end_matches('/');
    format!("{origin}/api{ROUTE_PREFIX}/{token}")
}

/// The object `who` may read as `version_id` now, through their connection's
/// own limits if they came through one.
async fn readable(
    conn: &mut PgConnection,
    who: &Requester,
    version_id: Uuid,
) -> GraphQLResult<Option<String>> {
    let world = sqlx::query_scalar!(
        "SELECT world_id FROM picture_reference_versions WHERE id = $1",
        version_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(world) = world else { return Ok(None) };
    let caller = ask::caller(conn, who, world).await?;
    object_for(conn, caller, version_id).await
}

async fn issue(
    conn: &mut PgConnection,
    who: &Requester,
    version_id: Uuid,
    now: DateTime<Utc>,
) -> GraphQLResult<(String, DateTime<Utc>)> {
    if readable(conn, who, version_id).await?.is_none() {
        return Err(unavailable());
    }
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO picture_reference_links
           (id, token_hash, version_id, user_id, connection_id, expires_at, created_at,
            updated_at, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $4, $4)",
        Uuid::now_v7(),
        hash_secret(&token),
        version_id,
        who.user_id,
        who.connection_id,
        expires_at,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok((token, expires_at))
}

struct Claimed {
    id: Uuid,
    version_id: Uuid,
    who: Requester,
}

/// Claims `token` for one fetch: unused, unexpired, its connection (if it
/// came through one) not ended, its person not disabled. One conditional
/// update, so two fetches racing on a link cannot both have it.
async fn claim(
    conn: &mut PgConnection,
    token: &str,
    now: DateTime<Utc>,
) -> GraphQLResult<Option<Claimed>> {
    let row = sqlx::query!(
        r#"UPDATE picture_reference_links l SET used_at = $2, updated_at = $2
         FROM users u
         WHERE l.token_hash = $1 AND l.used_at IS NULL AND l.expires_at > $2
           AND u.id = l.user_id
           AND (l.connection_id IS NULL OR EXISTS (
               SELECT 1 FROM assistant_connections c
               WHERE c.id = l.connection_id AND c.revoked_at IS NULL))
         RETURNING l.id, l.version_id, l.user_id, l.connection_id, u.is_admin"#,
        hash_secret(token),
        now,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(row) = row else { return Ok(None) };
    if crate::moderation::standing::is_disabled(conn, row.user_id)
        .await
        .map_err(|_| async_graphql::Error::new("Failed to reach the database"))?
    {
        return Ok(None);
    }
    Ok(Some(Claimed {
        id: row.id,
        version_id: row.version_id,
        who: Requester {
            user_id: row.user_id,
            // An assistant is never an administrator (`mcp::executor`).
            is_admin: row.is_admin && row.connection_id.is_none(),
            connection_id: row.connection_id,
            assistant_client: None,
        },
    }))
}

/// Gives a claimed link back after a fetch that served nothing.
async fn release(state: &AppState, id: Uuid) {
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return;
    };
    if let Err(e) = sqlx::query!(
        "UPDATE picture_reference_links SET used_at = NULL, updated_at = now() WHERE id = $1",
        id
    )
    .execute(&mut *conn)
    .await
    {
        tracing::warn!(error = %e, "picture reference link: not given back");
    }
}

/// The route. No signed-in layer: the link is the credential.
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route(
        &format!("{ROUTE_PREFIX}/{{token}}"),
        axum::routing::get(serve),
    )
}

async fn serve(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let not_found = || StatusCode::NOT_FOUND.into_response();
    let (id, key) = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        let Ok(Some(claimed)) = claim(&mut conn, &token, Utc::now()).await else {
            return not_found();
        };
        match readable(&mut conn, &claimed.who, claimed.version_id).await {
            Ok(Some(key)) => (claimed.id, key),
            // Removed, taken down or no longer theirs: the link ends with it.
            _ => return not_found(),
        }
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
        Err(_) => {
            release(&state, id).await;
            not_found()
        }
    }
}

#[derive(Default)]
pub struct PictureReferenceLinkMutation;

#[Object]
impl PictureReferenceLinkMutation {
    /// A link to see an approved sheet or view (`versionId`, from
    /// `actorReferenceSheet`, `placeViews` or `suggestedReferences`): the
    /// full picture, fetched once, within ten minutes, with no other
    /// credential. For whoever may change what it shows; keep it from
    /// players, who are not told that references exist.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn picture_reference_link(
        &self,
        ctx: &Context<'_>,
        version_id: Uuid,
    ) -> GraphQLResult<PictureReferenceLink> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        require_on(state).await?;
        let origin = ctx
            .data_opt::<crate::graphql::assistants::PublicOrigin>()
            .map(|o| o.0.clone());
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let (token, expires_at) = issue(&mut conn, &who, version_id, Utc::now()).await?;
        Ok(PictureReferenceLink {
            url: link_url(origin.as_deref(), &token),
            expires_at,
        })
    }
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
