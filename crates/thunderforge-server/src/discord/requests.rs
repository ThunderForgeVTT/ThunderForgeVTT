//! Deciding what the Discord companion asks (spec 123 T008, FR-011, FR-012).
//!
//! The companion writes a `pending` row in `discord_requests`. This loop
//! claims it, decides it with the linked person's identity through the same
//! server functions the app uses, writes the outcome on the row and wakes the
//! companion with `pg_notify('discord_outcomes', id)`.
//!
//! # Decided once
//!
//! A claim moves the row `pending` → `deciding` in one statement (`FOR UPDATE
//! SKIP LOCKED`), so of several servers only one gets it; the outcome is
//! written only over `deciding`. The claim is not held as a transaction while
//! the request is decided: deciding calls the app's own functions, which take
//! connections of their own, and holding one connection while asking the pool
//! for another is the nested checkout that starves a pool (spec 109). A
//! server that stops mid-decision leaves the row `deciding`; after
//! [`AdjudicatorConfig::interrupted_after`] it is refused as `interrupted`,
//! never decided a second time.
//!
//! # Woken, and polled
//!
//! The server's one listener connection hears `discord_requests` and wakes
//! this loop (`network::listener`); a poll every second is the net, as the
//! world-event poll is. With the flag off, every request is refused with
//! `feature_off`.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use sqlx::PgConnection;
use thunderforge_discord_protocol::{
    BodyError, Outcome, RefusalReason, RequestBody, RequestState, channels,
};
use tokio::sync::{Notify, watch};
use uuid::Uuid;

use super::Refusal;
use crate::settings::features::DISCORD_COMPANION;
use crate::state::AppState;

/// A claimed request.
#[derive(Debug, Clone)]
pub struct Request {
    pub id: Uuid,
    pub interaction_id: String,
    pub kind: String,
    pub discord_user_id: String,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub body: Value,
}

impl Request {
    /// The stored kind and body, read together.
    pub fn body(&self) -> Result<RequestBody, BodyError> {
        RequestBody::from_parts(&self.kind, &self.body)
    }
}

/// Claim the oldest pending request (`only`: that one alone), moving it to
/// `deciding`. `None` when there is nothing to claim.
pub async fn claim(
    conn: &mut PgConnection,
    only: Option<Uuid>,
) -> Result<Option<Request>, sqlx::Error> {
    sqlx::query_as!(
        Request,
        "UPDATE discord_requests r
         SET state = 'deciding', claimed_at = now()
         WHERE r.id = (
             SELECT id FROM discord_requests
             WHERE state = 'pending' AND ($1::uuid IS NULL OR id = $1)
             ORDER BY created_at
             FOR UPDATE SKIP LOCKED
             LIMIT 1
         )
         RETURNING r.id, r.interaction_id, r.kind, r.discord_user_id, r.guild_id,
                   r.channel_id, r.body",
        only
    )
    .fetch_optional(conn)
    .await
}

/// Write `outcome` over a request this server is deciding, and wake the
/// companion. Whether it was written: not when the request is no longer
/// `deciding` (another hand finished it).
pub async fn record(
    conn: &mut PgConnection,
    id: Uuid,
    outcome: &Outcome,
) -> Result<bool, sqlx::Error> {
    let written = sqlx::query!(
        "UPDATE discord_requests
         SET state = $2, outcome = $3, decided_at = now()
         WHERE id = $1 AND state = 'deciding'",
        id,
        outcome.state().as_str(),
        outcome.to_json(),
    )
    .execute(&mut *conn)
    .await?
    .rows_affected()
        == 1;
    if written {
        sqlx::query!(
            "SELECT pg_notify($1, $2)",
            channels::OUTCOMES,
            id.to_string()
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(written)
}

/// Refuse, as `interrupted`, requests left `deciding` for longer than
/// `after` (`only`: that one alone). How many.
pub async fn release_interrupted(
    conn: &mut PgConnection,
    after: Duration,
    only: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let outcome = Outcome::refused(RefusalReason::Interrupted);
    let seconds = after.as_secs_f64();
    let ids = sqlx::query_scalar!(
        "UPDATE discord_requests
         SET state = $1, outcome = $2, decided_at = now()
         WHERE state = 'deciding'
           AND claimed_at < now() - make_interval(secs => $3)
           AND ($4::uuid IS NULL OR id = $4)
         RETURNING id",
        RequestState::Refused.as_str(),
        outcome.to_json(),
        seconds,
        only,
    )
    .fetch_all(&mut *conn)
    .await?;
    for id in &ids {
        sqlx::query!(
            "SELECT pg_notify($1, $2)",
            channels::OUTCOMES,
            id.to_string()
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(ids.len() as u64)
}

/// Decide one request. Never fails: a failure is refused as `unavailable`.
pub async fn decide(state: &AppState, request: &Request, flag_on: bool) -> Outcome {
    let outcome = decide_uncounted(state, request, flag_on).await;
    super::telemetry::request_decided(&request.kind, &outcome);
    outcome
}

async fn decide_uncounted(state: &AppState, request: &Request, flag_on: bool) -> Outcome {
    if !flag_on {
        return Outcome::refused(RefusalReason::FeatureOff);
    }
    let body = match request.body() {
        Ok(body) => body,
        Err(BodyError::UnknownKind(_)) => return Outcome::refused(RefusalReason::UnknownKind),
        Err(BodyError::Malformed(..)) => return Outcome::refused(RefusalReason::Invalid),
    };
    match dispatch(state, request, &body).await {
        Ok(outcome) => outcome,
        Err(refusal) => refusal.into_outcome(),
    }
}

/// One handler per kind. Each acts for the person who linked
/// `request.discord_user_id` (`identity::resolve`) through the server's own
/// functions, and refuses with a fixed reason. Later phases fill in the rest
/// (tasks.md T034, T038, T042); a kind without one is refused, never left
/// pending. A handler takes one connection and holds no other.
async fn dispatch(
    state: &AppState,
    request: &Request,
    body: &RequestBody,
) -> Result<Outcome, Refusal> {
    use super::registration_requests as registration;
    let conn = || crate::db::acquire(&state.pg);
    match body {
        RequestBody::Register(b) => registration::register(&mut *conn().await?, request, b).await,
        RequestBody::Unregister(b) => {
            registration::unregister(&mut *conn().await?, request, b).await
        }
        RequestBody::ListWorlds(b) => registration::worlds(&mut *conn().await?, request, b).await,
        RequestBody::OpenRegistrations(b) => {
            registration::set_open(&mut *conn().await?, request, b, true).await
        }
        RequestBody::CloseRegistrations(b) => {
            registration::set_open(&mut *conn().await?, request, b, false).await
        }
        RequestBody::Roll(roll) => super::rolls::roll(state, request, roll).await,
        RequestBody::Check(check) => super::rolls::check(state, request, check).await,
        // Spec 123 US4, US5 (`invites`, `role_limits`).
        RequestBody::Invite(b) => {
            super::invites::invite_request(&mut *conn().await?, request, b).await
        }
        RequestBody::SelfJoin(b) => {
            super::role_limits::self_join_request(&mut *conn().await?, request, b).await
        }
        // Takes its own connections: a removal is the app's own.
        RequestBody::RoleLost(b) => super::role_limits::role_lost_request(state, request, b).await,
        RequestBody::DmUndeliverable(b) => {
            super::invites::undeliverable_request(&mut *conn().await?, request, b).await
        }
    }
}

/// Claim, decide and record one request. Its id, or `None` when nothing was
/// pending. `flag`: the flag's value, or `None` to read it.
pub async fn decide_one(
    state: &AppState,
    flag: Option<bool>,
    only: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    // The connection goes back before deciding: see "Decided once".
    let request = {
        let mut conn = crate::db::acquire(&state.pg).await?;
        claim(&mut conn, only).await?
    };
    let Some(request) = request else {
        return Ok(None);
    };
    let flag_on = match flag {
        Some(on) => on,
        None => crate::settings::flag_on(state, DISCORD_COMPANION)
            .await
            .unwrap_or(false),
    };
    let outcome = decide(state, &request, flag_on).await;
    let mut conn = crate::db::acquire(&state.pg).await?;
    record(&mut conn, request.id, &outcome).await?;
    Ok(Some(request.id))
}

/// How the loop runs.
#[derive(Debug, Clone)]
pub struct AdjudicatorConfig {
    /// The net under the wake.
    pub poll: Duration,
    /// A request `deciding` for longer than this was cut short.
    pub interrupted_after: Duration,
    /// Tests: decide this request alone.
    pub only: Option<Uuid>,
}

impl Default for AdjudicatorConfig {
    fn default() -> Self {
        Self {
            poll: Duration::from_secs(1),
            interrupted_after: Duration::from_secs(120),
            only: None,
        }
    }
}

/// Decide requests until `stop`: every pending one each time `wake` fires
/// or `poll` passes.
pub async fn run(
    state: AppState,
    wake: Arc<Notify>,
    cfg: AdjudicatorConfig,
    mut stop: watch::Receiver<bool>,
    beat: &(dyn Fn() + Send + Sync),
) {
    let mut failing = false;
    let mut since_release = cfg.interrupted_after;
    loop {
        if *stop.borrow() {
            return;
        }
        let pass = async {
            if since_release >= cfg.interrupted_after / 4 {
                let mut conn = crate::db::acquire(&state.pg).await?;
                release_interrupted(&mut conn, cfg.interrupted_after, cfg.only).await?;
                since_release = Duration::ZERO;
            }
            // The flag is read once per pass, and only when there is
            // something to decide: an instance without Discord pays one
            // indexed query per poll.
            let mut flag = None;
            loop {
                let request = {
                    let mut conn = crate::db::acquire(&state.pg).await?;
                    claim(&mut conn, cfg.only).await?
                };
                let Some(request) = request else {
                    return Ok::<_, sqlx::Error>(());
                };
                let flag_on = match flag {
                    Some(on) => on,
                    None => {
                        let on = crate::settings::flag_on(&state, DISCORD_COMPANION)
                            .await
                            .unwrap_or(false);
                        flag = Some(on);
                        on
                    }
                };
                let outcome = decide(&state, &request, flag_on).await;
                let mut conn = crate::db::acquire(&state.pg).await?;
                record(&mut conn, request.id, &outcome).await?;
            }
        }
        .await;
        match pass {
            Ok(()) if failing => {
                tracing::info!("Discord requests are being decided again");
                failing = false;
            }
            Ok(()) => {}
            Err(e) if !failing => {
                tracing::warn!(error = %e, "deciding Discord requests failed; retrying on the next poll");
                failing = true;
            }
            Err(_) => {}
        }
        // Spec 127 US6: the loop is alive, whether or not the database was.
        beat();
        tokio::select! {
            _ = wake.notified() => {}
            _ = tokio::time::sleep(cfg.poll) => {}
            _ = stop.changed() => return,
        }
        since_release += cfg.poll;
    }
}

/// Start the loop for the life of the server, woken by the listener.
///
/// Spec 127 US6: under the process's supervisor, restarted if it ever ends
/// or panics, its heartbeat feeding `/api/healthz`.
pub fn spawn_adjudicator(state: AppState, wake: Arc<Notify>) {
    use crate::resilience::supervisor::{LoopName, Supervisor};
    let cfg = AdjudicatorConfig::default();
    Supervisor::global().spawn_loop(LoopName::DiscordAdjudicator, cfg.poll, move |heartbeat| {
        let state = state.clone();
        let wake = wake.clone();
        let cfg = cfg.clone();
        async move {
            let (stop, stop_rx) = watch::channel(false);
            // Held for as long as the loop runs: dropping it would stop the loop.
            let _stop = stop;
            run(state, wake, cfg, stop_rx, &move || heartbeat.beat()).await;
        }
    });
}
