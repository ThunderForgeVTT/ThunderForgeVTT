//! The worker routes, `/api/local-ai/*` (contracts/worker-protocol.md §1).
//!
//! Mounted outside the signed-in layer: the worker key in `Authorization`
//! is the credential, and these are the only routes that read one. Every
//! handler takes one connection at a time and holds none while it waits.

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::prompt_guidance::{HONOURED, IGNORED};
use super::reference_support::ReferenceCapability;
use super::worker_keys::{self, Bearer};
use super::{CLAIM_WAIT, CONNECTED_WITHIN, HEARTBEAT, SILENCE, jobs};
use crate::image_upload_tickets::{self, Target as TicketTarget};
use crate::picture_references::{ask, serve, uses};
use crate::sharing::queue::{self, Candidate};
use crate::state::AppState;
use thunderforge_imagegen::protocol::{
    self, ClaimAnswer, ClaimedJob, ClaimedReference, Fail, Hello, HelloAnswer, Progress,
    ProgressAnswer, UploadTicket,
};

/// The routes, relative to `/api`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/local-ai/hello", post(hello))
        .route("/local-ai/claim", post(claim))
        .route("/local-ai/jobs/{id}/progress", post(progress))
        .route("/local-ai/jobs/{id}/references/{n}", get(reference))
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
    let references = hello.references.map(|s| s.as_str());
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
             reported_negative_prompt = $7, reported_references = $8, last_seen_at = now(), updated_at = now()
         WHERE id = $1 AND revoked_at IS NULL",
        bearer.key_id,
        label,
        fingerprint,
        version,
        &capabilities,
        capacity,
        negative_prompt,
        references,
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
    /// Spec 129: this job's references could no longer be used, so it was
    /// ended; the next job is offered at once.
    Lost(Uuid),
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
    // Read before the connection is taken: never two at once.
    let sharing_on = crate::sharing::flag_on(state).await;
    let timeout_seconds = match super::resolve(state).await {
        Ok((_, limits)) => limits.timeout_seconds,
        Err(_) => super::Limits::from_settings(&Default::default()).timeout_seconds,
    };
    let mut conn = crate::db::acquire(&state.pg).await?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    // Spec 124 (R2): the key is checked again in the transaction that hands
    // out the job, and held (FOR SHARE) so a revoke waits for it: a key
    // revoked, or an owner disabled, while the claim waited gets nothing.
    let live = sqlx::query_scalar!(
        r#"SELECT k.reported_references FROM local_ai_keys k
           WHERE k.id = $1 AND k.revoked_at IS NULL
             AND NOT EXISTS (SELECT 1 FROM account_terminations t
                             WHERE t.account_id = k.user_id AND t.closed_at IS NULL
                               AND t.disables_account = true)
           FOR SHARE OF k"#,
        bearer.key_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(reported_references) = live else {
        return Ok(Claimed::KeyGone);
    };
    // Spec 129 (FR-013): a job with references waits for a key that can use
    // them; one that said nothing cannot.
    let paints_from_references = ReferenceCapability::of_stored(reported_references.as_deref())
        == ReferenceCapability::Supported;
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
    // It applies to the owner's own jobs only: a shared job is pinned to the
    // one shared key (spec 125 D1).
    //
    // Spec 125 (research D1, D7): the key takes its owner's own jobs, and
    // jobs admitted through a live share of this very key whose approval is
    // not awaited, while sharing is on. Up to 32 are read, and the queue
    // picks one: members take turns, a sharer-first share yields to its
    // sharer's own.
    let honours = bearer.negative_prompt.as_deref() == Some(HONOURED);
    let eligible = sqlx::query!(
        r#"SELECT j.id, j.requested_by, j.queued_at, s.sharer_first AS "sharer_first?"
           FROM image_generation_jobs j
           LEFT JOIN shared_requests r ON r.id = j.shared_request_id
           LEFT JOIN connection_shares s ON s.id = r.share_id
           WHERE j.state = 'waiting'
             AND ($6 OR NOT EXISTS (SELECT 1 FROM image_generation_references f
                                    WHERE f.job_id = j.id))
             AND ((j.requested_by = $1 AND j.shared_request_id IS NULL
                   AND ($3 OR j.negative_prompt = '' OR NOT EXISTS (
                     SELECT 1 FROM local_ai_keys k
                     WHERE k.user_id = $1 AND k.id <> $2 AND k.revoked_at IS NULL
                       AND k.reported_negative_prompt = 'honoured'
                       AND k.last_seen_at > now() - make_interval(secs => $4)
                       AND (SELECT count(*) FROM image_generation_jobs x
                            WHERE x.local_ai_key_id = k.id AND x.state = 'running') < k.capacity)))
               OR ($5 AND j.shared_request_id IS NOT NULL
                   AND s.ended_at IS NULL AND s.kind = 'local_ai' AND s.connection_id = $2
                   AND r.approval IN ('not_needed', 'approved')))
           ORDER BY j.queued_at
           LIMIT 32"#,
        bearer.user_id,
        bearer.key_id,
        honours,
        CONNECTED_WITHIN.num_seconds() as f64,
        sharing_on,
        paints_from_references,
    )
    .fetch_all(&mut *tx)
    .await?;
    // Turns already had this round (D7, SC-005): what this key took for each
    // asker since the oldest job waiting now was queued.
    let served: std::collections::HashMap<Uuid, usize> = match eligible.first() {
        Some(oldest) if eligible.iter().any(|r| r.sharer_first.is_some()) => sqlx::query!(
            r#"SELECT requested_by AS "asker!", count(*) AS "n!"
                   FROM image_generation_jobs
                   WHERE local_ai_key_id = $1 AND claimed_at >= $2 AND requested_by IS NOT NULL
                   GROUP BY requested_by"#,
            bearer.key_id,
            oldest.queued_at
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| (r.asker, r.n as usize))
        .collect(),
        _ => Default::default(),
    };
    let mut candidates: Vec<Candidate> = eligible
        .into_iter()
        .map(|row| {
            let asker = row.requested_by.unwrap_or_default();
            Candidate {
                job_id: row.id,
                asker,
                queued_at: row.queued_at,
                sharer_first: row.sharer_first,
                served: served.get(&asker).copied().unwrap_or(0),
            }
        })
        .collect();
    // The pick, locked; if another claim took it meanwhile, pick once more.
    let mut job = None;
    for _ in 0..2 {
        let Some(chosen) = queue::pick(&candidates) else {
            break;
        };
        job = sqlx::query!(
            r#"SELECT id, requested_by, prompt, painted_prompt, negative_prompt, width, height, seed_requested,
                      shared_request_id
               FROM image_generation_jobs
               WHERE id = $1 AND state = 'waiting'
               FOR UPDATE SKIP LOCKED"#,
            chosen
        )
        .fetch_optional(&mut *tx)
        .await?;
        if job.is_some() {
            break;
        }
        candidates.retain(|c| c.job_id != chosen);
    }
    let Some(job) = job else {
        return Ok(Claimed::Nothing);
    };
    // Spec 129 (FR-022): the rights of now, not of when it was asked for.
    let failed = |e: async_graphql::Error| sqlx::Error::Protocol(e.message);
    let references = uses::positions(&mut tx, job.id).await?;
    if !references.is_empty() {
        let gone = match ask::asker_now(&mut tx, job.requested_by)
            .await
            .map_err(failed)?
        {
            Some(asker) => uses::recheck(&mut tx, asker, job.id)
                .await
                .map_err(failed)?
                .err(),
            None => Some(uses::Gone { name: None }),
        };
        if let Some(gone) = gone {
            jobs::end(
                &mut tx,
                job.id,
                &[jobs::WAITING],
                jobs::FAILED,
                Some(protocol::REFERENCE_UNAVAILABLE),
                Some(&gone.message()),
                false,
            )
            .await?;
            tx.commit().await?;
            return Ok(Claimed::Lost(job.id));
        }
    }
    // The deadline runs from when the work starts (D8), not from when it
    // was asked for: a job may have queued.
    let deadline = sqlx::query_scalar!(
        "UPDATE image_generation_jobs
         SET state = 'running', stage = 'queued_locally', local_ai_key_id = $2,
             worker_name = $3, model_label = $4, workflow_fingerprint = $5,
             negative_prompt_support = $6,
             deadline_at = now() + make_interval(secs => $7),
             claimed_at = now(), heartbeat_at = now(), updated_at = now()
         WHERE id = $1
         RETURNING deadline_at",
        job.id,
        bearer.key_id,
        bearer.name,
        bearer.model_label,
        bearer.workflow_fingerprint,
        bearer.negative_prompt,
        (timeout_seconds + SILENCE.num_seconds()) as f64,
    )
    .fetch_one(&mut *tx)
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
        prompt: job.painted_prompt.unwrap_or(job.prompt),
        // Spec 116: kept on the job, never sent to a model that ignores it.
        negative_prompt: if bearer.negative_prompt.as_deref() == Some(IGNORED) {
            String::new()
        } else {
            job.negative_prompt
        },
        width: u32::try_from(job.width).unwrap_or(1024),
        height: u32::try_from(job.height).unwrap_or(1024),
        seed: job.seed_requested.and_then(|s| u64::try_from(s).ok()),
        deadline,
        upload: UploadTicket {
            url: image_upload_tickets::upload_path(&ticket.token),
            expires_at: ticket.expires_at,
            max_bytes: TicketTarget::Generation { job_id: job.id }.max_bytes() as u64,
        },
        references: references
            .into_iter()
            .map(|position| ClaimedReference {
                position,
                path: protocol::reference_path(job.id, position),
            })
            .collect(),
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
            Ok(Claimed::Lost(job_id)) => {
                state.image_generation.changed(job_id);
                continue;
            }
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

/// `GET /api/local-ai/jobs/{id}/references/{n}` (spec 129): one picture a
/// running job of this key is painted from. Everything it may not have, for
/// any reason, is the one [`job_unknown`].
async fn reference(
    State(state): State<AppState>,
    Path((id, n)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> Response {
    let bearer = match admit(&state, &headers).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let found = {
        let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
            return server_error();
        };
        if let Err(r) = within_limit(&mut conn, &bearer).await {
            return r;
        }
        let found = match n.parse::<i16>() {
            Ok(n) => serve::object_of_job(&mut conn, bearer.key_id, id, n).await,
            Err(_) => Ok(None),
        };
        if matches!(found, Ok(None)) {
            not_this_keys(&mut conn, &bearer, "worker.reference").await;
        }
        found
    };
    match found {
        Ok(Some(key)) => match serve::png(&state, &key).await {
            Ok(Some(png)) => (
                [
                    (header::CONTENT_TYPE, "image/png"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                png,
            )
                .into_response(),
            Ok(None) => job_unknown(),
            Err(()) => server_error(),
        },
        Ok(None) => job_unknown(),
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
