//! A generated picture arriving: `PUT /api/image-uploads/{ticket}` on a
//! ticket of the `generation` kind (contracts/worker-protocol.md §1).
//!
//! The picture is checked by the job target's rules (its size limit, and
//! that it decodes as a raster image), stored under `generated/<job id>`,
//! and the job becomes `finished`, waiting 24 hours to be used. Nothing
//! reaches the target until its requester accepts it ([`super::accept`]).

use axum::Json;
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::jobs::{self, JobRow};
use super::targets::{Target, TargetKind};
use super::{CANDIDATE_LIFETIME, candidate_key};
use crate::image_upload_tickets::image_content_type;
use crate::state::AppState;
use crate::storage::rustfs::{self, RustFsConfig};
use thunderforge_imagegen::protocol::SEED_USED_HEADER;

fn refused(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "code": code, "message": message }))).into_response()
}

fn server_error() -> Response {
    refused(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        "The picture could not be stored. The worker may try again.",
    )
}

fn job_ended() -> Response {
    refused(
        StatusCode::GONE,
        "JOB_ENDED",
        "This picture's job has ended; nothing was stored.",
    )
}

/// The job's target, as its row names it.
pub fn target_of(job: &JobRow) -> Option<Target> {
    let kind = TargetKind::parse(&job.target_kind)?;
    Target::new(kind, job.target_id, job.target_role.clone()).ok()
}

/// Ends a job as `failed` because its picture was unusable.
async fn unusable(state: &AppState, job_id: Uuid, message: &str) {
    if let Ok(mut conn) = crate::db::acquire(&state.pg).await
        && jobs::end(
            &mut conn,
            job_id,
            &[jobs::RUNNING],
            jobs::FAILED,
            Some("unusable_picture"),
            Some(message),
            true,
        )
        .await
        .unwrap_or(false)
    {
        drop(conn);
        state.image_generation.changed(job_id);
    }
}

/// Whether `bytes` decode as a raster image of a format the targets take.
pub fn decodes(bytes: &[u8]) -> bool {
    // Spec 127 (research.md R7): bounded like every other decode.
    crate::storage::transcode::decode_bounded(bytes).is_ok_and(|(_, format)| {
        matches!(
            format,
            image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
        )
    })
}

/// Receives one generated picture on a claimed generation ticket.
pub async fn receive(
    state: &AppState,
    ticket_id: Uuid,
    job_id: Uuid,
    headers: &HeaderMap,
    body: Body,
) -> Response {
    let job = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return server_error();
        };
        match jobs::load(&mut conn, job_id).await {
            Ok(Some(job)) => job,
            Ok(None) => return job_ended(),
            Err(_) => return server_error(),
        }
    };
    if job.state != jobs::RUNNING {
        return job_ended();
    }
    let Some(target) = target_of(&job) else {
        return server_error();
    };

    let Some(content_type) = image_content_type(headers) else {
        let message = "The generator returned something that is not a picture.";
        unusable(state, job_id, message).await;
        return refused(StatusCode::UNSUPPORTED_MEDIA_TYPE, "NOT_AN_IMAGE", message);
    };
    let max = target.max_bytes();
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());
    let too_large = "The generated picture is larger than its target takes.";
    if declared.is_some_and(|n| n > max) {
        unusable(state, job_id, too_large).await;
        return refused(StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE", too_large);
    }
    let Ok(bytes) = axum::body::to_bytes(body, max).await else {
        unusable(state, job_id, too_large).await;
        return refused(StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE", too_large);
    };
    let bytes = bytes.to_vec();
    let (ok, bytes) = match tokio::task::spawn_blocking(move || (decodes(&bytes), bytes)).await {
        Ok(pair) => pair,
        Err(_) => return server_error(),
    };
    if !ok {
        let message = "The generated picture could not be read.";
        unusable(state, job_id, message).await;
        return refused(StatusCode::UNPROCESSABLE_ENTITY, "UNREADABLE", message);
    }
    let seed_used = headers
        .get(SEED_USED_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .and_then(|v| i64::try_from(v).ok());

    let key = candidate_key(job_id);
    let cfg = RustFsConfig::resolve(state).await;
    if rustfs::write_object(&cfg, &key, bytes, &content_type)
        .await
        .is_err()
    {
        return server_error();
    }

    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    let finished = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'finished', stage = NULL, candidate_key = $2,
             candidate_content_type = $3, candidate_expires_at = $4, seed_used = $5,
             finished_at = now(), updated_at = now()
         WHERE id = $1 AND state = 'running'",
        job_id,
        key,
        content_type,
        Utc::now() + CANDIDATE_LIFETIME,
        seed_used,
    )
    .execute(&mut *conn)
    .await;
    let _ = crate::image_upload_tickets::complete(&mut conn, ticket_id, job_id).await;
    drop(conn);
    match finished {
        Ok(r) if r.rows_affected() == 1 => {
            super::metrics::job("finished", None);
            super::metrics::duration(
                "finished",
                (Utc::now() - job.created_at).num_milliseconds() as f64 / 1000.0,
            );
            state.image_generation.changed(job_id);
            (
                StatusCode::CREATED,
                Json(json!({ "kind": "generation", "jobId": job_id })),
            )
                .into_response()
        }
        Ok(_) => {
            // Cancelled while the picture was arriving: drop what was stored.
            let _ = rustfs::delete_object(&cfg, &key).await;
            job_ended()
        }
        Err(_) => server_error(),
    }
}

/// The candidate's bytes and content type.
pub async fn read(state: &AppState, job: &JobRow) -> Result<(Vec<u8>, String), String> {
    // Spec 129: a waiting sheet or view shows its character or place, so it
    // is read under the rights of now, not of when it was asked for.
    if !still_theirs(state, job).await {
        return Err("This picture is gone".to_owned());
    }
    let key = job
        .candidate_key
        .as_deref()
        .ok_or_else(|| "This picture is gone".to_owned())?;
    let cfg = RustFsConfig::resolve(state).await;
    let bytes = rustfs::read_object(&cfg, key)
        .await
        .map_err(|e| e.to_string())?;
    Ok((
        bytes,
        job.candidate_content_type
            .clone()
            .unwrap_or_else(|| "image/png".to_owned()),
    ))
}

/// Whether whoever asked for a reference picture may still change its owner;
/// true for every other picture.
async fn still_theirs(state: &AppState, job: &JobRow) -> bool {
    if !target_of(job).is_some_and(|t| t.is_reference()) {
        return true;
    }
    let Some(user_id) = job.requested_by else {
        return false;
    };
    let is_admin = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return false;
        };
        sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", user_id)
            .fetch_optional(&mut *conn)
            .await
    };
    let Ok(Some(is_admin)) = is_admin else {
        return false;
    };
    let who = crate::picture_references::Caller::person(user_id, is_admin);
    super::provenance::may_change_reference(state, who, job).await == Some(true)
}

/// Deletes a candidate's object, if it has one. Failures are logged and
/// left for the sweep's next purge.
pub async fn delete(state: &AppState, key: Option<&str>) {
    let Some(key) = key else { return };
    let cfg = RustFsConfig::resolve(state).await;
    if let Err(e) = rustfs::delete_object(&cfg, key).await {
        tracing::warn!(error = %e, "generated picture not deleted");
    }
}

/// `GET /api/image-generations/{job}/candidate`: the picture, to the person
/// who asked for it and nobody else (anyone else gets the 404 an unknown id
/// gets). Behind the signed-in layer; not behind the flag, so a candidate
/// made before the switch stays usable for its day.
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/image-generations/{job_id}/candidate",
        axum::routing::get(serve),
    )
}

async fn serve(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Extension(user): axum::Extension<crate::auth_middleware::AuthenticatedUser>,
    axum::extract::Path(job_id): axum::extract::Path<Uuid>,
) -> Response {
    use crate::connection_refusals::{self as refusals, Kind};
    let job = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return server_error();
        };
        // Spec 124 (R5): past the refusal limit, the limit's answer.
        match refusals::over_limit(&mut conn, user.user_id, Utc::now()).await {
            Ok(false) => {}
            Ok(true) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
            Err(_) => return server_error(),
        }
        let job = match jobs::load(&mut conn, job_id).await {
            Ok(job) => job,
            Err(_) => return server_error(),
        };
        // Someone else's, or nothing: the same 404 below, and recorded.
        if !job
            .as_ref()
            .is_some_and(|j| j.requested_by == Some(user.user_id))
        {
            let _ = refusals::record(
                &mut conn,
                Some(user.user_id),
                Kind::LocalAi,
                "http.imageGenerationCandidate",
            )
            .await;
        }
        job
    };
    let Some(job) = job.filter(|j| {
        j.requested_by == Some(user.user_id)
            && j.state == jobs::FINISHED
            && j.candidate_expires_at.is_some_and(|t| t > Utc::now())
    }) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match read(&state, &job).await {
        Ok((bytes, content_type)) => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "private, no-store".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Where the requester's browser fetches a candidate.
pub fn url(job_id: Uuid) -> String {
    format!("/api/image-generations/{job_id}/candidate")
}

#[cfg(test)]
mod unit {
    #[test]
    fn decodes_only_raster_pictures() {
        assert!(super::decodes(&crate::test_support::tiny_png_bytes()));
        assert!(!super::decodes(
            b"<svg xmlns='http://www.w3.org/2000/svg'/>"
        ));
        assert!(!super::decodes(b"not a picture"));
    }
}
