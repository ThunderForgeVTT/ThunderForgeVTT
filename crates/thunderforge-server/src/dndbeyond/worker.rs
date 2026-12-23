//! The in-process worker (research R4): claims a job, downloads and reads the
//! sheet, and waits for review; on acceptance, applies it through spec 048.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::fetch::{self, FetchError};
use super::jobs::{self, JobRow};
use super::{IDLE_POLL, REVIEW_LIFETIME, WORKERS, link};
use crate::sheet_import::apply::{ApplyInput, apply_sheet_import_impl, read_natively};
use crate::sheet_import::error::SheetImportError;
use crate::sheet_import::preview::{parse_corrections, plan_for};
use crate::sheet_import::snapshot;
use crate::state::AppState;
use crate::user_credentials::{self, DNDBEYOND_SESSION};

/// The words for an expired or refused session (FR-123).
pub const SESSION_EXPIRED: &str = "Sign-in to D&D Beyond expired: update it on Connections.";

/// What a person accepted, kept on the job until the worker applies it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedReview {
    pub plan_hash: String,
    #[serde(default)]
    pub corrections: Option<Value>,
    #[serde(default)]
    pub overwrite_play_state: Vec<String>,
    #[serde(default)]
    pub clear_description: bool,
}

/// Spec 127 US6: under the process's supervisor, restarted if it ever ends
/// or panics; a heartbeat on each claim or idle wait feeds `/api/healthz`.
pub fn spawn(state: AppState) {
    use crate::resilience::supervisor::{LoopName, Supervisor};
    Supervisor::global().spawn_loop(LoopName::DndbeyondWorker, IDLE_POLL * 5, move |heartbeat| {
        let state = state.clone();
        async move {
            let permits = Arc::new(Semaphore::new(WORKERS));
            loop {
                heartbeat.beat();
                let Ok(permit) = permits.clone().acquire_owned().await else {
                    return;
                };
                match claim_one(&state, None).await {
                    Ok(Some(job)) => {
                        let state = state.clone();
                        tokio::spawn(async move {
                            run_job(&state, job).await;
                            drop(permit);
                        });
                    }
                    Ok(None) => {
                        drop(permit);
                        let _ = tokio::time::timeout(IDLE_POLL, state.dndbeyond.woken()).await;
                    }
                    Err(e) => {
                        drop(permit);
                        tracing::warn!(error = %e, "D&D Beyond import worker could not claim");
                        tokio::time::sleep(IDLE_POLL * 5).await;
                    }
                }
            }
        }
    });
}

/// Claim the next job, if the feature is on. `only_user` is for tests.
pub async fn claim_one(
    state: &AppState,
    only_user: Option<Uuid>,
) -> Result<Option<JobRow>, String> {
    if !super::enabled(state).await? {
        return Ok(None);
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| e.to_string())?;
    let job = jobs::claim(&mut conn, only_user)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(job) = &job {
        state.dndbeyond.changed(job.id);
    }
    Ok(job)
}

/// Work one claimed job to its next resting state.
pub async fn run_job(state: &AppState, job: JobRow) {
    let outcome = match job.state.as_str() {
        jobs::DOWNLOADING => download_and_read(state, &job).await,
        jobs::IMPORTING => apply(state, &job).await,
        _ => Ok(()),
    };
    if let Err((code, message)) = outcome {
        if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
            let _ = jobs::fail(&mut conn, job.id, &code, &message).await;
        }
        super::telemetry::job_ended(jobs::FAILED, Some(&code), job.used_session);
    }
    state.dndbeyond.changed(job.id);
}

type Failure = (String, String);

/// Spec 120 FR-033 (owner, 2026-12-19): D&D Beyond serves a sheet's PDF only
/// after it has been made on the character's page, so a missing sheet is
/// most often one nobody has exported yet. The steps lead; privacy is the
/// other cause.
pub(crate) const NOT_FOUND_MESSAGE: &str = "D&D Beyond hasn't made this sheet's PDF yet, or the character isn't public. On D&D Beyond, open the character, select the anvil icon, then What's Next, then Export as PDF, and try again. If it still isn't found, the character may be private: make it public on D&D Beyond, or check the link and your username on Connections. A Game Master's username reaches characters in their own D&D Beyond campaign.";

fn failure(code: &str, message: &str) -> Failure {
    (code.to_string(), message.to_string())
}

fn sheet_failure(e: SheetImportError) -> Failure {
    (e.code(), e.message())
}

fn fetch_failure(e: &FetchError) -> Failure {
    let message = match e {
        FetchError::NotFound => NOT_FOUND_MESSAGE,
        FetchError::SessionRefused => SESSION_EXPIRED,
        FetchError::Busy => "D&D Beyond asked us to slow down. Try again in a few minutes.",
        FetchError::Unavailable => "D&D Beyond could not be reached. Try again later.",
        FetchError::NotAPdf => "D&D Beyond did not answer with a character sheet PDF.",
        FetchError::TooLarge => "The sheet is larger than this server accepts.",
        FetchError::TimedOut => "D&D Beyond took too long to answer. Try again later.",
        FetchError::Blocked => "That address is not one this server will fetch.",
    };
    failure(e.code(), message)
}

fn db_failure(e: impl std::fmt::Display) -> Failure {
    tracing::warn!(error = %e, "D&D Beyond import: database");
    failure(
        "UNAVAILABLE",
        "This server could not finish the import. Try again.",
    )
}

async fn download_and_read(state: &AppState, job: &JobRow) -> Result<(), Failure> {
    let hub = &state.dndbeyond;
    let path = link::sheet_path(&job.sheet_owner, job.character_id)
        .map_err(|_| failure("BAD_LINK", link::BAD_LINK))?;

    let first = fetch::fetch_sheet(&hub.origin, &path, None, hub.limits).await;
    let bytes = match first {
        Ok(bytes) => bytes,
        Err(FetchError::NotFound) => {
            // A private character: try once with the person's own session,
            // if they saved one (FR-112).
            let session = match &hub.sealer {
                Some(sealer) => user_credentials::take_for_use(
                    &state.pg,
                    sealer.as_ref(),
                    job.user_id,
                    DNDBEYOND_SESSION,
                )
                .await
                .ok()
                .flatten(),
                None => None,
            };
            let Some(session) = session else {
                return Err(fetch_failure(&FetchError::NotFound));
            };
            if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                let _ = jobs::mark_used_session(&mut conn, job.id).await;
            }
            match fetch::fetch_sheet(&hub.origin, &path, Some(&session), hub.limits).await {
                Ok(bytes) => bytes,
                Err(FetchError::SessionRefused) => {
                    let _ =
                        user_credentials::mark_refused(&state.pg, job.user_id, DNDBEYOND_SESSION)
                            .await;
                    super::telemetry::session_event("refused");
                    return Err(fetch_failure(&FetchError::SessionRefused));
                }
                Err(e) => return Err(fetch_failure(&e)),
            }
        }
        Err(e) => return Err(fetch_failure(&e)),
    };

    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_failure)?;
    if !jobs::advance(&mut conn, job.id, jobs::DOWNLOADING, jobs::PARSING)
        .await
        .map_err(db_failure)?
    {
        return Ok(()); // cancelled meanwhile
    }
    hub.changed(job.id);

    let actor_id = job
        .actor_id
        .ok_or_else(|| failure("NO_ACTOR", "This import has no character to fill."))?;
    let ctx = snapshot::load(&mut conn, actor_id)
        .await
        .map_err(db_failure)?;
    let system = ctx
        .actor
        .game_system_id
        .clone()
        .ok_or_else(|| sheet_failure(SheetImportError::NoMapping))?;
    let read_bytes = bytes.clone();
    let (reading, reading_value) =
        tokio::task::spawn_blocking(move || read_natively(&system, &read_bytes))
            .await
            .map_err(db_failure)?
            .map_err(sheet_failure)?;
    let systems_dir = state.directories.systems_dir.clone();
    let corrections = parse_corrections(None).map_err(sheet_failure)?;
    let (_, plan) = plan_for(&mut conn, &systems_dir, &ctx, &reading, &corrections)
        .await
        .map_err(sheet_failure)?;
    let hash = thunderforge_sheet_import::plan_hash(&plan);
    let sha = thunderforge_sheet_import::hash::sha256_hex(&bytes);
    let until = chrono::Utc::now() + REVIEW_LIFETIME;
    jobs::ready_for_review(
        &mut conn,
        job.id,
        &bytes,
        &sha,
        &reading_value,
        &hash,
        until,
    )
    .await
    .map_err(db_failure)?;
    Ok(())
}

async fn apply(state: &AppState, job: &JobRow) -> Result<(), Failure> {
    let actor_id = job
        .actor_id
        .ok_or_else(|| failure("NO_ACTOR", "This import has no character to fill."))?;
    let accepted: AcceptedReview = job
        .apply_input
        .clone()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| failure("PLAN_CHANGED", "The review was not accepted. Start again."))?;
    let (bytes, is_admin) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db_failure)?;
        let bytes = jobs::pdf_of(&mut conn, job.id)
            .await
            .map_err(db_failure)?
            .ok_or_else(|| failure("EXPIRED", "The downloaded sheet is gone. Start again."))?;
        let is_admin = sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", job.user_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db_failure)?
            .unwrap_or(false);
        (bytes, is_admin)
    };
    let systems_dir = state.directories.systems_dir.clone();
    let input = ApplyInput {
        actor_id,
        bytes,
        corrections: accepted.corrections.clone(),
        overwrite_play_state: accepted.overwrite_play_state.clone(),
        plan_hash: accepted.plan_hash.clone(),
        clear_description: accepted.clear_description,
    };
    let record = apply_sheet_import_impl(state, &systems_dir, job.user_id, is_admin, input)
        .await
        .map_err(sheet_failure)?;

    let mut conn = crate::db::acquire(&state.pg).await.map_err(db_failure)?;
    let canonical = link::canonical_link(job.character_id);
    sqlx::query!(
        "UPDATE actor_imports
         SET source = 'dndbeyond', dndbeyond_character_id = $2,
             assistant_connection_id = $3, assistant_client = $4
         WHERE id = $1",
        record.id,
        job.character_id,
        job.assistant_connection_id,
        job.assistant_client
    )
    .execute(&mut *conn)
    .await
    .map_err(db_failure)?;
    sqlx::query!(
        "UPDATE world_actors SET dndbeyond_link = $2 WHERE id = $1",
        actor_id,
        canonical
    )
    .execute(&mut *conn)
    .await
    .map_err(db_failure)?;
    jobs::finish(&mut conn, job.id, record.id, actor_id)
        .await
        .map_err(db_failure)?;
    super::telemetry::job_ended(jobs::DONE, None, job.used_session);
    Ok(())
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
