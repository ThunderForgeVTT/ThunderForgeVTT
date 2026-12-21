//! The worker routes, `/api/local-ai/*` (contracts/worker-protocol.md §1).
//!
//! Mounted outside the signed-in layer: the worker key in `Authorization`
//! is the credential, and these are the only routes that read one. Every
//! handler takes one connection at a time and holds none while it waits.

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::prompt_guidance::{HONOURED, IGNORED};
use super::worker_keys::{self, Bearer};
use super::{CLAIM_WAIT, CONNECTED_WITHIN, HEARTBEAT, jobs};
use crate::image_upload_tickets::{self, Target as TicketTarget};
use crate::state::AppState;
use thunderforge_imagegen::protocol::{
    self, ClaimAnswer, ClaimedJob, Fail, Hello, HelloAnswer, Progress, ProgressAnswer, UploadTicket,
};

/// The routes, relative to `/api`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/local-ai/hello", post(hello))
        .route("/local-ai/claim", post(claim))
        .route("/local-ai/jobs/{id}/progress", post(progress))
        .route("/local-ai/jobs/{id}/fail", post(fail))
}

fn refused(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "code": code, "message": message }))).into_response()
}

fn server_error() -> Response {
    refused(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL",
        "The server could not answer; try again.",
    )
}

fn feature_off() -> Response {
    refused(
        StatusCode::SERVICE_UNAVAILABLE,
        protocol::FEATURE_OFF,
        "Image generation is switched off on this instance.",
    )
}

fn job_unknown() -> Response {
    refused(
        StatusCode::NOT_FOUND,
        protocol::JOB_UNKNOWN,
        "This generator holds no such job.",
    )
}

/// Spec 124 (R5): a job id this key does not hold, recorded against its
/// owner. The answer stays [`job_unknown`], as for a job that does not exist.
async fn not_this_keys(conn: &mut sqlx::PgConnection, bearer: &Bearer, path: &'static str) {
    let _ = crate::connection_refusals::record(
        conn,
        Some(bearer.user_id),
        crate::connection_refusals::Kind::LocalAi,
        path,
    )
    .await;
}

/// Spec 124 (R5): a key whose owner is past the refusal limit gets the
/// limit's answer on the job routes until the window passes.
#[allow(clippy::result_large_err)] // the response itself, given as it is
async fn within_limit(conn: &mut sqlx::PgConnection, bearer: &Bearer) -> Result<(), Response> {
    match crate::connection_refusals::over_limit(conn, bearer.user_id, Utc::now()).await {
        Ok(false) => Ok(()),
        Ok(true) => Err(refused(
            StatusCode::TOO_MANY_REQUESTS,
            crate::connection_refusals::RATE_LIMITED,
            crate::connection_refusals::RATE_LIMITED_MESSAGE,
        )),
        Err(_) => Err(server_error()),
    }
}

/// The flag, then the key. `Err` is the response to give.
#[allow(clippy::result_large_err)] // the response itself, given as it is
async fn admit(state: &AppState, headers: &HeaderMap) -> Result<Bearer, Response> {
    let on = crate::settings::features::flag_on(state, crate::settings::features::IMAGE_GENERATION)
        .await
        .unwrap_or(false);
    if !on {
        return Err(feature_off());
    }
    let secret = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or_default();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| server_error())?;
    match worker_keys::authenticate(&mut conn, secret).await {
        Ok(Some(bearer)) => Ok(bearer),
        Ok(None) => Err(key_unknown()),
        Err(_) => Err(server_error()),
    }
}

/// `POST /api/local-ai/hello`.
async fn hello(State(state): State<AppState>, headers: HeaderMap, body: Json<Hello>) -> Response {
    let bearer = match admit(&state, &headers).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let hello = body.0;
    let capacity = i16::from(hello.capacity.clamp(1, protocol::MAX_CAPACITY));
    let label: String = hello.model_label.chars().take(120).collect();
    let fingerprint: Option<String> = hello
        .workflow_fingerprint
        .map(|f| f.chars().take(80).collect());
    let version: String = hello.version.chars().take(40).collect();
    let negative_prompt = hello.negative_prompt.map(|s| s.as_str());
    let capabilities: Vec<String> = hello
        .capabilities
        .into_iter()
        .take(16)
        .map(|c| c.chars().take(40).collect())
        .collect();
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    let stored = sqlx::query!(
        "UPDATE local_ai_keys
         SET reported_model_label = $2, reported_workflow_fingerprint = $3,
             reported_version = $4, reported_capabilities = $5, capacity = $6,
             reported_negative_prompt = $7, last_seen_at = now(), updated_at = now()
         WHERE id = $1 AND revoked_at IS NULL",
        bearer.key_id,
        label,
        fingerprint,
        version,
        &capabilities,
        capacity,
        negative_prompt,
    )
    .execute(&mut *conn)
    .await;
    if stored.is_err() {
        return server_error();
    }
    tracing::info!(key = %bearer.key_id, "local AI suite said hello");
    Json(HelloAnswer {
        heartbeat_seconds: HEARTBEAT.as_secs(),
        claim_wait_seconds: CLAIM_WAIT.as_secs(),
        key_name: bearer.name,
    })
    .into_response()
}

/// What one attempt at a claim found.
enum Claimed {
    Job(ClaimedJob),
    Nothing,
    /// The key was revoked, or its owner disabled, since it was presented.
    KeyGone,
}

fn key_unknown() -> Response {
    refused(
        StatusCode::UNAUTHORIZED,
        protocol::KEY_UNKNOWN,
        "This key is unknown or was revoked. Connect a new generator under Profile → Connections.",
    )
}

/// One attempt at taking a waiting job of the key owner's. Takes and drops
/// one connection.
async fn try_claim(state: &AppState, bearer: &Bearer) -> Result<Claimed, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    // Spec 124 (R2): the key is checked again in the transaction that hands
    // out the job, and held (FOR SHARE) so a revoke waits for it: a key
    // revoked, or an owner disabled, while the claim waited gets nothing.
    let live = sqlx::query_scalar!(
        r#"SELECT k.id FROM local_ai_keys k
           WHERE k.id = $1 AND k.revoked_at IS NULL
             AND NOT EXISTS (SELECT 1 FROM account_terminations t
                             WHERE t.account_id = k.user_id AND t.closed_at IS NULL
                               AND t.disables_account = true)
           FOR SHARE OF k"#,
        bearer.key_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    if live.is_none() {
        return Ok(Claimed::KeyGone);
    }
    let running = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM image_generation_jobs
           WHERE local_ai_key_id = $1 AND state = 'running'"#,
        bearer.key_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if running >= i64::from(bearer.capacity) {
        return Ok(Claimed::Nothing);
    }
    // Spec 116: a key whose model does not honour "leave out" text passes
    // over a job that has some while another of the person's connected keys
    // honours it and has a free slot; that key takes it on its next claim.
    let honours = bearer.negative_prompt.as_deref() == Some(HONOURED);
    let Some(job) = sqlx::query!(
        r#"SELECT j.id, j.prompt, j.negative_prompt, j.width, j.height, j.seed_requested,
                  j.deadline_at
           FROM image_generation_jobs j
           WHERE j.requested_by = $1 AND j.state = 'waiting'
             AND ($3 OR j.negative_prompt = '' OR NOT EXISTS (
                   SELECT 1 FROM local_ai_keys k
                   WHERE k.user_id = $1 AND k.id <> $2 AND k.revoked_at IS NULL
                     AND k.reported_negative_prompt = 'honoured'
                     AND k.last_seen_at > now() - make_interval(secs => $4)
                     AND (SELECT count(*) FROM image_generation_jobs r
                          WHERE r.local_ai_key_id = k.id AND r.state = 'running') < k.capacity))
           ORDER BY j.created_at
           LIMIT 1
           FOR UPDATE OF j SKIP LOCKED"#,
        bearer.user_id,
        bearer.key_id,
        honours,
        CONNECTED_WITHIN.num_seconds() as f64,
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(Claimed::Nothing);
    };
    sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'running', stage = 'queued_locally', local_ai_key_id = $2,
             worker_name = $3, model_label = $4, workflow_fingerprint = $5,
             negative_prompt_support = $6,
             claimed_at = now(), heartbeat_at = now(), updated_at = now()
         WHERE id = $1",
        job.id,
        bearer.key_id,
        bearer.name,
        bearer.model_label,
        bearer.workflow_fingerprint,
        bearer.negative_prompt,
    )
    .execute(&mut *tx)
    .await?;
    let now = Utc::now();
    let ticket = image_upload_tickets::issue(
        &mut tx,
        bearer.user_id,
        &TicketTarget::Generation { job_id: job.id },
        false,
        None,
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(Claimed::Job(ClaimedJob {
        kind: protocol::KIND_IMAGE_GENERATION.to_owned(),
        id: job.id,
        prompt: job.prompt,
        // Spec 116: kept on the job, never sent to a model that ignores it.
        negative_prompt: if bearer.negative_prompt.as_deref() == Some(IGNORED) {
            String::new()
        } else {
            job.negative_prompt
        },
        width: u32::try_from(job.width).unwrap_or(1024),
        height: u32::try_from(job.height).unwrap_or(1024),
        seed: job.seed_requested.and_then(|s| u64::try_from(s).ok()),
        deadline: job.deadline_at,
        upload: UploadTicket {
            url: image_upload_tickets::upload_path(&ticket.token),
            expires_at: ticket.expires_at,
            max_bytes: TicketTarget::Generation { job_id: job.id }.max_bytes() as u64,
        },
    }))
}

/// `POST /api/local-ai/claim`: waits up to 25 s for one of the key owner's
/// jobs. Looks at once when woken, and once a second regardless, for jobs
/// admitted on another replica.
async fn claim(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let bearer = match admit(&state, &headers).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let hub = state.image_generation.clone();
    let Some(_guard) = hub.start_claim(bearer.key_id) else {
        return refused(
            StatusCode::TOO_MANY_REQUESTS,
            protocol::TOO_MANY_CLAIMS,
            "This generator already has a claim waiting.",
        );
    };
    let wake = hub.wake_for(bearer.user_id);
    let until = Instant::now() + CLAIM_WAIT;
    loop {
        let notified = wake.notified();
        match try_claim(&state, &bearer).await {
            Ok(Claimed::Job(job)) => {
                state.image_generation.changed(job.id);
                tracing::info!(job = %job.id, key = %bearer.key_id, "image job claimed");
                return Json(ClaimAnswer { job }).into_response();
            }
            Ok(Claimed::Nothing) => {}
            Ok(Claimed::KeyGone) => return key_unknown(),
            Err(_) => return server_error(),
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return StatusCode::NO_CONTENT.into_response();
        }
        let _ = tokio::time::timeout(left.min(std::time::Duration::from_secs(1)), notified).await;
    }
}

/// `POST /api/local-ai/jobs/{id}/progress`.
async fn progress(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Json<Progress>,
) -> Response {
    let bearer = match admit(&state, &headers).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let stage = protocol::STAGES
        .iter()
        .find(|s| **s == body.stage)
        .copied()
        .unwrap_or("sampling");
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    if let Err(r) = within_limit(&mut conn, &bearer).await {
        return r;
    }
    let row = sqlx::query!(
        "UPDATE image_generation_jobs
         SET heartbeat_at = now(),
             stage = CASE WHEN state = 'running' THEN $3 ELSE stage END,
             updated_at = CASE WHEN state = 'running' AND stage IS DISTINCT FROM $3
                               THEN now() ELSE updated_at END
         WHERE id = $1 AND local_ai_key_id = $2
         RETURNING state, cancel_requested",
        id,
        bearer.key_id,
        stage,
    )
    .fetch_optional(&mut *conn)
    .await;
    drop(conn);
    match row {
        Ok(Some(row)) => {
            state.image_generation.changed(id);
            Json(ProgressAnswer {
                cancel: row.state != jobs::RUNNING || row.cancel_requested,
            })
            .into_response()
        }
        Ok(None) => {
            if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                not_this_keys(&mut conn, &bearer, "worker.progress").await;
            }
            job_unknown()
        }
        Err(_) => server_error(),
    }
}

/// `POST /api/local-ai/jobs/{id}/fail`.
async fn fail(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Json<Fail>,
) -> Response {
    let bearer = match admit(&state, &headers).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let code = protocol::bounded_fail_code(&body.code);
    let message = protocol::bounded_fail_message(&body.message);
    // A worker that stopped because it was asked to is a cancellation the
    // requester already sees; anything else is a failure, counted.
    let (to, counts) = match code {
        "cancelled" => (jobs::CANCELLED, false),
        "timeout" => (jobs::TIMED_OUT, true),
        _ => (jobs::FAILED, true),
    };
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return server_error();
    };
    if let Err(r) = within_limit(&mut conn, &bearer).await {
        return r;
    }
    let held = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM image_generation_jobs
             WHERE id = $1 AND local_ai_key_id = $2) AS "held!""#,
        id,
        bearer.key_id
    )
    .fetch_one(&mut *conn)
    .await;
    match held {
        Ok(true) => {}
        Ok(false) => {
            not_this_keys(&mut conn, &bearer, "worker.fail").await;
            return job_unknown();
        }
        Err(_) => return server_error(),
    }
    let message = (!message.is_empty()).then_some(message);
    match jobs::end(
        &mut conn,
        id,
        &[jobs::RUNNING],
        to,
        Some(code),
        message.as_deref(),
        counts,
    )
    .await
    {
        Ok(_) => {
            drop(conn);
            state.image_generation.changed(id);
            tracing::info!(job = %id, code, "image job failed on the generator");
            StatusCode::NO_CONTENT.into_response()
        }
        Err(_) => server_error(),
    }
}
