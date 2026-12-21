//! Spec 117 US4 (research R10): a link an assistant can hand on, or fetch,
//! to see a generated picture before it is used.
//!
//! The web app shows a candidate at `/api/image-generations/{job}/candidate`
//! behind the person's session. An assistant has no session, so
//! `imageCandidateLink` mints a URL whose secret is the credential: good
//! for ten minutes and one successful fetch, issued only to the person who
//! asked for the picture, and only while it waits to be used. The secret
//! is kept as its hash, as upload tickets keep theirs (spec 110), and never
//! logged.
//!
//! Every refusal at the route is a bare 404: an unknown, used, expired or
//! someone else's link, a job no longer waiting, an ended connection.

use async_graphql::{Context, Object, Result as GraphQLResult, SimpleObject};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::admission::refusal;
use super::jobs::{self, JobRow};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::state::AppState;

/// How long a link works.
pub const LIFETIME: chrono::Duration = chrono::Duration::minutes(10);

/// Where a link is fetched, under `/api`.
pub const ROUTE_PREFIX: &str = "/image-candidate-links";

/// A link's whole URL: `origin` (an assistant's call has one) before the
/// path, or the path alone.
pub fn link_url(origin: Option<&str>, token: &str) -> String {
    let origin = origin.unwrap_or_default().trim_end_matches('/');
    format!("{origin}/api{ROUTE_PREFIX}/{token}")
}

/// A picture `user_id` asked for that is waiting to be used.
fn waiting_for(job: &JobRow, user_id: Uuid, now: DateTime<Utc>) -> bool {
    job.requested_by == Some(user_id)
        && job.state == jobs::FINISHED
        && job.candidate_key.is_some()
        && job.candidate_expires_at.is_some_and(|t| t > now)
}

/// A link minted.
#[derive(SimpleObject, Debug, Clone)]
pub struct ImageCandidateLink {
    /// Fetch it once, within ten minutes, with no other credential.
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

/// Mints a link to `job_id`'s candidate for `user_id`, or `JOB_UNKNOWN`
/// when it is not a picture of theirs waiting to be used.
pub async fn issue(
    conn: &mut PgConnection,
    user_id: Uuid,
    job_id: Uuid,
    connection_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> GraphQLResult<(String, DateTime<Utc>)> {
    use crate::connection_refusals::{self as refusals, Kind};
    let db = |_: sqlx::Error| async_graphql::Error::new("Failed to reach the database");
    refusals::admit(conn, user_id).await.map_err(db)??;
    let job = jobs::load(conn, job_id).await.map_err(db)?;
    if !job.as_ref().is_some_and(|j| waiting_for(j, user_id, now)) {
        // Spec 124 (R5): recorded when it is not theirs (or nothing).
        if !job
            .as_ref()
            .is_some_and(|j| j.requested_by == Some(user_id))
        {
            let _ = refusals::record(
                conn,
                Some(user_id),
                Kind::LocalAi,
                "graphql.imageCandidateLink",
            )
            .await;
        }
        return Err(refusal("JOB_UNKNOWN", "No such picture"));
    }
    let token = new_secret();
    let expires_at = now + LIFETIME;
    sqlx::query!(
        "INSERT INTO image_candidate_links
           (id, token_hash, job_id, user_id, connection_id, expires_at, created_at,
            created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $4, $4)",
        Uuid::now_v7(),
        hash_secret(&token),
        job_id,
        user_id,
        connection_id,
        expires_at,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    Ok((token, expires_at))
}

/// A claimed link: which link, whose, to what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claimed {
    pub id: Uuid,
    pub user_id: Uuid,
    pub job_id: Uuid,
}

/// Claims `token` for one fetch: unused, unexpired, its connection (if it
/// came through one) not ended. One conditional update, so two fetches
/// racing on a link cannot both have it.
pub async fn claim(
    conn: &mut PgConnection,
    token: &str,
    now: DateTime<Utc>,
) -> Result<Option<Claimed>, sqlx::Error> {
    let row = sqlx::query!(
        "UPDATE image_candidate_links l SET used_at = $2
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2
           AND (connection_id IS NULL OR EXISTS (
               SELECT 1 FROM assistant_connections c
               WHERE c.id = l.connection_id AND c.revoked_at IS NULL))
         RETURNING id, user_id, job_id",
        hash_secret(token),
        now,
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|r| Claimed {
        id: r.id,
        user_id: r.user_id,
        job_id: r.job_id,
    }))
}

/// Gives a claimed link back after a fetch that served nothing.
pub async fn release(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE image_candidate_links SET used_at = NULL WHERE id = $1",
        id
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// The route. No signed-in layer: the link is the credential.
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route(
        &format!("{ROUTE_PREFIX}/{{token}}"),
        axum::routing::get(serve),
    )
}

async fn serve(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Path(token): axum::extract::Path<String>,
) -> Response {
    let now = Utc::now();
    let not_found = || StatusCode::NOT_FOUND.into_response();
    let (claimed, job) = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        let Ok(Some(claimed)) = claim(&mut conn, &token, now).await else {
            return not_found();
        };
        let job = jobs::load(&mut conn, claimed.job_id).await.ok().flatten();
        match job.filter(|j| waiting_for(j, claimed.user_id, now)) {
            Some(job) => (claimed, job),
            // Used, discarded or expired since: the link ends with it, and
            // stays claimed.
            None => return not_found(),
        }
    };
    match super::candidate::read(&state, &job).await {
        Ok((bytes, content_type)) => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "private, no-store".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => {
            if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                let _ = release(&mut conn, claimed.id).await;
            }
            not_found()
        }
    }
}

#[derive(Default)]
pub struct ImageCandidateLinkMutation;

#[Object]
impl ImageCandidateLinkMutation {
    /// A link to see a finished picture you asked for before you use or
    /// discard it: the full picture, fetched once, within ten minutes, with
    /// no other credential. Ask for another if it lapses. Refused
    /// (`JOB_UNKNOWN`) unless the picture is yours and still waiting.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn image_candidate_link(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<ImageCandidateLink> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let connection_id = ctx
            .data_opt::<crate::mcp::grant::McpCall>()
            .map(|call| call.connection_id);
        let origin = ctx
            .data_opt::<crate::graphql::assistants::PublicOrigin>()
            .map(|o| o.0.clone());
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to reach the database"))?;
        let (token, expires_at) =
            issue(&mut conn, user.user_id, job_id, connection_id, Utc::now()).await?;
        Ok(ImageCandidateLink {
            url: link_url(origin.as_deref(), &token),
            expires_at,
        })
    }
}

#[cfg(test)]
#[path = "candidate_link_tests.rs"]
mod tests;
