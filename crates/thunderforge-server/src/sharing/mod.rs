//! Spec 125: sharing a connection with a world.
//!
//! A person shares one of their connections (by this spec, only an image
//! generator, a spec 112 local AI key) with a world they are a member of;
//! the world's members ask it for work under the sharer's rules. Everything
//! that is the same for every kind lives here (research D4): shares and
//! their rules, shared requests, the fair queue order, ending, telemetry
//! and the GraphQL surface. A kind opts in through [`kinds::ShareableKind`];
//! the image generator's adapter is `image_generation::shared`.
//!
//! The only reach a share widens is the image worker's claim (research D1):
//! every other path keeps spec 124's requester-only rule.
//!
//! Every function here takes one pool connection at a time (spec 109).

pub mod admission;
pub mod approval;
pub mod graphql;
pub mod kinds;
pub mod metrics;
pub mod notices;
pub mod queue;
pub mod rules;

use async_graphql::{Error, ErrorExtensions as _};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::state::AppState;

/// How requests through a share run (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    AtOnce,
    WaitsForApproval,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AtOnce => "at_once",
            Self::WaitsForApproval => "waits_for_approval",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "at_once" => Some(Self::AtOnce),
            "waits_for_approval" => Some(Self::WaitsForApproval),
            _ => None,
        }
    }
}

/// What members may ask a share for (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Targets {
    /// Their own characters' portraits and tokens.
    OwnCharacters,
    /// Whatever spec 112 already lets them change in the world.
    WhatTheyMayChange,
}

impl Targets {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OwnCharacters => "own_characters",
            Self::WhatTheyMayChange => "what_they_may_change",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "own_characters" => Some(Self::OwnCharacters),
            "what_they_may_change" => Some(Self::WhatTheyMayChange),
            _ => None,
        }
    }
}

/// A shared request's approval (data-model.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    NotNeeded,
    Awaiting,
    Approved,
    Declined,
    Lapsed,
    Stopped,
}

impl Approval {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotNeeded => "not_needed",
            Self::Awaiting => "awaiting",
            Self::Approved => "approved",
            Self::Declined => "declined",
            Self::Lapsed => "lapsed",
            Self::Stopped => "stopped",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "not_needed" => Some(Self::NotNeeded),
            "awaiting" => Some(Self::Awaiting),
            "approved" => Some(Self::Approved),
            "declined" => Some(Self::Declined),
            "lapsed" => Some(Self::Lapsed),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }
}

/// Why a share ended (data-model.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Stopped,
    StoppedByGm,
    SharingTurnedOff,
    ConnectionRevoked,
    SharerLeft,
}

impl EndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::StoppedByGm => "stopped_by_gm",
            Self::SharingTurnedOff => "sharing_turned_off",
            Self::ConnectionRevoked => "connection_revoked",
            Self::SharerLeft => "sharer_left",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "stopped" => Some(Self::Stopped),
            "stopped_by_gm" => Some(Self::StoppedByGm),
            "sharing_turned_off" => Some(Self::SharingTurnedOff),
            "connection_revoked" => Some(Self::ConnectionRevoked),
            "sharer_left" => Some(Self::SharerLeft),
            _ => None,
        }
    }
}

/// One share, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareRow {
    pub id: Uuid,
    pub kind: String,
    pub connection_id: Uuid,
    pub world_id: Uuid,
    pub sharer_id: Option<Uuid>,
    pub sharer_name: String,
    pub run_mode: String,
    pub daily_cap: Option<i32>,
    pub targets: String,
    pub sharer_first: bool,
    pub paused_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub ended_reason: Option<String>,
}

impl ShareRow {
    pub fn live(&self) -> bool {
        self.ended_at.is_none()
    }

    pub fn run_mode(&self) -> RunMode {
        RunMode::parse(&self.run_mode).unwrap_or(RunMode::WaitsForApproval)
    }

    pub fn targets(&self) -> Targets {
        Targets::parse(&self.targets).unwrap_or(Targets::OwnCharacters)
    }
}

/// One shared request, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedRequestRow {
    pub id: Uuid,
    pub share_id: Uuid,
    pub world_id: Uuid,
    pub asker_id: Option<Uuid>,
    pub asker_name: String,
    pub kind: String,
    pub subject_id: Uuid,
    pub approval: String,
    pub decided_at: Option<DateTime<Utc>>,
    pub decline_reason: Option<String>,
    pub counts: bool,
    pub created_at: DateTime<Utc>,
}

/// One share by id, live or ended.
pub async fn load_share(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<ShareRow>, sqlx::Error> {
    sqlx::query_as!(
        ShareRow,
        "SELECT id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, daily_cap,
                targets, sharer_first, paused_at, created_at, ended_at, ended_reason
         FROM connection_shares WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The live shares with one world, oldest first.
pub async fn live_shares_in_world(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Vec<ShareRow>, sqlx::Error> {
    sqlx::query_as!(
        ShareRow,
        "SELECT id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, daily_cap,
                targets, sharer_first, paused_at, created_at, ended_at, ended_reason
         FROM connection_shares WHERE world_id = $1 AND ended_at IS NULL
         ORDER BY created_at",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// The shares one person made, newest first; ended ones only when asked.
pub async fn shares_of(
    conn: &mut PgConnection,
    sharer_id: Uuid,
    include_ended: bool,
) -> Result<Vec<ShareRow>, sqlx::Error> {
    sqlx::query_as!(
        ShareRow,
        "SELECT id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, daily_cap,
                targets, sharer_first, paused_at, created_at, ended_at, ended_reason
         FROM connection_shares WHERE sharer_id = $1 AND ($2 OR ended_at IS NULL)
         ORDER BY created_at DESC",
        sharer_id,
        include_ended
    )
    .fetch_all(&mut *conn)
    .await
}

/// Ends a share (research D5): its queued jobs end `sharing_stopped`, its
/// requests awaiting approval end `stopped`, running ones finish. Returns
/// the jobs it ended, for `state.image_generation.changed(id)`; empty when
/// the share had already ended.
pub async fn end(
    conn: &mut PgConnection,
    share_id: Uuid,
    reason: EndReason,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let ended = sqlx::query_scalar!(
        r#"SELECT e AS "id!" FROM end_connection_share($1, $2) AS e"#,
        share_id,
        reason.as_str()
    )
    .fetch_all(&mut *conn)
    .await?;
    metrics::share_event("ended", Some(reason.as_str()));
    Ok(ended)
}

/// A refusal's code, as GraphQL's `extensions.code`.
pub fn refusal(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| ext.set("code", code))
}

/// The feature flag: sharing, under image generation.
pub async fn flag_on(state: &AppState) -> bool {
    crate::settings::features::flag_on(state, crate::settings::features::CONNECTION_SHARING)
        .await
        .unwrap_or(false)
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod rules_tests;

#[cfg(test)]
#[path = "queue_tests.rs"]
mod queue_tests;

#[cfg(test)]
pub(crate) mod tests;

/// A share's rules, as asked for (FR-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub run_mode: RunMode,
    pub daily_cap: Option<i32>,
    pub targets: Targets,
    pub sharer_first: bool,
}

/// What `share` is asked to share.
#[derive(Debug, Clone)]
pub struct ShareRequest<'a> {
    pub kind: &'a str,
    pub connection_id: Uuid,
    pub world_id: Uuid,
    pub rules: Rules,
}

/// The path a probe of someone else's connection through `shareConnection`
/// is recorded under.
pub const PATH_SHARE: &str = "graphql.shareConnection";

/// The words for a world the caller is not a member of: the world's usual
/// answer.
pub fn world_not_found() -> Error {
    Error::new("You do not have access to this world")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// The caller is a member of the world, or the world's usual answer.
pub async fn require_member(
    conn: &mut PgConnection,
    user: Uuid,
    world_id: Uuid,
) -> async_graphql::Result<String> {
    crate::auth::world_membership::require_world_member_pg(conn, user, world_id)
        .await
        .map_err(|_| world_not_found())
}

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

/// Shares one of `user`'s connections with a world (FR-001). The kind is
/// looked up first, so a kind that does not opt in is refused on every
/// path (FR-040); a connection that is not the caller's reads as one that
/// does not exist, recorded (spec 124).
pub async fn share(
    state: &AppState,
    user: Uuid,
    ask: ShareRequest<'_>,
) -> async_graphql::Result<ShareRow> {
    let Some(kind) = kinds::kind(ask.kind) else {
        return Err(refusal(
            "NOT_SHAREABLE",
            "This kind of connection cannot be shared",
        ));
    };
    if !flag_on(state).await {
        return Err(refusal(
            "FEATURE_OFF",
            "Sharing generators is switched off on this instance.",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    crate::connection_refusals::admit(&mut conn, user)
        .await
        .map_err(db)??;
    if !kind
        .owns(&mut conn, user, ask.connection_id)
        .await
        .map_err(db)?
    {
        let _ = crate::connection_refusals::record(
            &mut conn,
            Some(user),
            kind.refusal_kind(),
            PATH_SHARE,
        )
        .await;
        return Err(refusal("NOT_FOUND", "No such generator"));
    }
    require_member(&mut conn, user, ask.world_id).await?;
    let allowed = sqlx::query_scalar!(
        "SELECT connection_sharing_allowed FROM worlds WHERE id = $1",
        ask.world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    if !allowed {
        return Err(refusal(
            "SHARING_OFF",
            "The Game Master turned sharing off in this world",
        ));
    }
    check_rules(kind, &ask.rules)?;
    let name = sqlx::query_scalar!(
        "SELECT COALESCE(NULLIF(trim(concat_ws(' ', first_name, last_name)), ''), username)
           AS \"name!\" FROM users WHERE id = $1",
        user
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    let inserted = sqlx::query_as!(
        ShareRow,
        "INSERT INTO connection_shares
           (id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, daily_cap,
            targets, sharer_first, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $5, $5)
         ON CONFLICT (kind, connection_id, world_id) WHERE ended_at IS NULL DO NOTHING
         RETURNING id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode,
                   daily_cap, targets, sharer_first, paused_at, created_at, ended_at,
                   ended_reason",
        Uuid::now_v7(),
        kind.kind(),
        ask.connection_id,
        ask.world_id,
        user,
        name,
        ask.rules.run_mode.as_str(),
        ask.rules.daily_cap,
        ask.rules.targets.as_str(),
        ask.rules.sharer_first,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    let Some(row) = inserted else {
        return Err(refusal(
            "ALREADY_SHARED",
            "This generator is already shared with that world. Change that share instead.",
        ));
    };
    metrics::share_event("started", None);
    Ok(row)
}

/// The rules are ones the kind allows, in range.
pub fn check_rules(kind: &dyn kinds::ShareableKind, rules: &Rules) -> async_graphql::Result<()> {
    if rules.daily_cap.is_some_and(|c| !(1..=200).contains(&c)) {
        return Err(refusal(
            "BAD_RULES",
            "A daily cap is 1 to 200 pictures per member, or none",
        ));
    }
    if rules.run_mode == RunMode::WaitsForApproval && !kind.approval_possible() {
        return Err(refusal(
            "BAD_RULES",
            "This kind of connection cannot wait for approval",
        ));
    }
    if !kind.target_scopes().contains(&rules.targets) {
        return Err(refusal(
            "BAD_RULES",
            "This kind of connection cannot be shared for that",
        ));
    }
    Ok(())
}

/// A share's recent requests, newest first: never a prompt or a picture.
pub async fn recent_requests(
    conn: &mut PgConnection,
    share_id: Uuid,
    limit: i64,
) -> Result<Vec<graphql::SharedRequestSummary>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT r.id, r.asker_name, r.approval, r.created_at,
                  j.target_kind AS "target_kind?", j.state AS "state?"
           FROM shared_requests r
           LEFT JOIN image_generation_jobs j ON j.shared_request_id = r.id
           WHERE r.share_id = $1
           ORDER BY r.created_at DESC
           LIMIT $2"#,
        share_id,
        limit
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            summary(
                r.id,
                r.asker_name,
                &r.approval,
                r.created_at,
                r.target_kind,
                r.state,
            )
        })
        .collect())
}

/// One request, as [`recent_requests`] lists it.
pub async fn request_summary(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<graphql::SharedRequestSummary>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT r.id, r.asker_name, r.approval, r.created_at,
                  j.target_kind AS "target_kind?", j.state AS "state?"
           FROM shared_requests r
           LEFT JOIN image_generation_jobs j ON j.shared_request_id = r.id
           WHERE r.id = $1"#,
        id
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|r| {
        summary(
            r.id,
            r.asker_name,
            &r.approval,
            r.created_at,
            r.target_kind,
            r.state,
        )
    }))
}

fn summary(
    id: Uuid,
    asker_name: String,
    approval: &str,
    created_at: DateTime<Utc>,
    target_kind: Option<String>,
    state: Option<String>,
) -> graphql::SharedRequestSummary {
    use crate::image_generation::graphql::ImageGenerationState;
    use crate::image_generation::targets::TargetKind;
    let approval = Approval::parse(approval).unwrap_or(Approval::Stopped);
    graphql::SharedRequestSummary {
        id,
        asker_name,
        target_kind: target_kind
            .as_deref()
            .and_then(TargetKind::parse)
            .unwrap_or(TargetKind::Actor),
        // A request with no job of its own (another kind's) reads as
        // waiting while it awaits or runs, and as ended otherwise.
        state: ImageGenerationState::parse(state.as_deref().unwrap_or(match approval {
            Approval::NotNeeded | Approval::Awaiting | Approval::Approved => "waiting",
            Approval::Declined => "declined",
            Approval::Lapsed => "lapsed",
            Approval::Stopped => "interrupted",
        })),
        approval: approval.into(),
        created_at,
    }
}

/// A live share with one world, as one member sees it now (FR-004).
#[derive(Debug, Clone)]
pub struct WorldShareView {
    pub share: ShareRow,
    pub model_label: Option<String>,
    /// Spec 129: `supported` | `unsupported`; `None`: not said.
    pub references: Option<String>,
    pub state: graphql::SharedGeneratorState,
    pub remaining_today: Option<i32>,
    pub resets_at: Option<DateTime<Utc>>,
    pub mine: bool,
}

/// The live shares with `world_id` of kinds that opt in, each with its
/// state for `caller`: paused, offline, at their limit today, or online.
pub async fn world_view(
    conn: &mut PgConnection,
    caller: Uuid,
    world_id: Uuid,
) -> Result<Vec<WorldShareView>, sqlx::Error> {
    use graphql::SharedGeneratorState as S;
    let mut out = Vec::new();
    let now = Utc::now();
    for share in live_shares_in_world(conn, world_id).await? {
        let Some(kind) = kinds::kind(&share.kind) else {
            continue;
        };
        let (online, model_label) = kind.online(conn, share.connection_id).await?;
        let references = kind.references(conn, share.connection_id).await?;
        let mine = share.sharer_id == Some(caller);
        let counted = if mine {
            Vec::new()
        } else {
            sqlx::query_scalar!(
                "SELECT created_at FROM shared_requests
                 WHERE share_id = $1 AND asker_id = $2 AND counts
                   AND created_at > now() - interval '1 day'",
                share.id,
                caller
            )
            .fetch_all(&mut *conn)
            .await?
        };
        let cap = if mine { None } else { share.daily_cap };
        let (remaining_today, resets_at, at_limit) = match rules::check_cap(cap, &counted, now) {
            rules::CapCheck::Within { remaining } => {
                (remaining.map(|r| r.clamp(0, 200) as i32), None, false)
            }
            rules::CapCheck::Reached {
                retry_after_seconds,
            } => (
                Some(0),
                Some(now + chrono::Duration::seconds(retry_after_seconds)),
                true,
            ),
        };
        let state = if share.paused_at.is_some() {
            S::Paused
        } else if !online {
            S::Offline
        } else if at_limit {
            S::AtLimit
        } else {
            S::Online
        };
        out.push(WorldShareView {
            share,
            model_label,
            references,
            state,
            remaining_today,
            resets_at,
            mine,
        });
    }
    Ok(out)
}

// ── Spec 125 US2, US4, US5: changing, pausing and ending shares ─────────

/// The refusal for a share the caller cannot change or stop.
pub const NO_SUCH_SHARE: &str = "No such share";

/// The live share `share_id` if `user` is its sharer; else the refusal,
/// recorded under `path` (spec 124: no one learns a share exists by
/// probing it).
async fn own_live_share(
    conn: &mut PgConnection,
    user: Uuid,
    share_id: Uuid,
    path: &'static str,
) -> async_graphql::Result<ShareRow> {
    crate::connection_refusals::admit(conn, user)
        .await
        .map_err(db)??;
    match load_share(conn, share_id).await.map_err(db)? {
        Some(share) if share.live() && share.sharer_id == Some(user) => Ok(share),
        found => {
            let kind = found
                .as_ref()
                .and_then(|s| kinds::kind(&s.kind))
                .map_or(crate::connection_refusals::Kind::LocalAi, |k| {
                    k.refusal_kind()
                });
            let _ = crate::connection_refusals::record(conn, Some(user), kind, path).await;
            Err(refusal("NOT_FOUND", NO_SUCH_SHARE))
        }
    }
}

/// The sharer changes a share's rules, or pauses or resumes it (FR-003,
/// FR-020). Requests already admitted, and those awaiting a decision, keep
/// their place under a change of rules (US2-4) and under a pause (D19).
pub async fn update(
    state: &AppState,
    user: Uuid,
    share_id: Uuid,
    rules: Option<Rules>,
    paused: Option<bool>,
) -> async_graphql::Result<ShareRow> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let share = own_live_share(&mut conn, user, share_id, "graphql.updateConnectionShare").await?;
    if let Some(rules) = rules {
        let kind = kinds::kind(&share.kind)
            .ok_or_else(|| refusal("NOT_SHAREABLE", "This kind of connection cannot be shared"))?;
        check_rules(kind, &rules)?;
        sqlx::query!(
            "UPDATE connection_shares
             SET run_mode = $2, daily_cap = $3, targets = $4, sharer_first = $5,
                 updated_at = now(), updated_by = $6
             WHERE id = $1 AND ended_at IS NULL",
            share_id,
            rules.run_mode.as_str(),
            rules.daily_cap,
            rules.targets.as_str(),
            rules.sharer_first,
            user,
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
        metrics::share_event("changed", None);
    }
    if let Some(paused) = paused
        && paused != share.paused_at.is_some()
    {
        sqlx::query!(
            "UPDATE connection_shares
             SET paused_at = CASE WHEN $2 THEN now() ELSE NULL END,
                 updated_at = now(), updated_by = $3
             WHERE id = $1 AND ended_at IS NULL",
            share_id,
            paused,
            user,
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
        metrics::share_event(if paused { "paused" } else { "resumed" }, None);
    }
    let row = load_share(&mut conn, share_id)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", NO_SUCH_SHARE))?;
    drop(conn);
    if paused == Some(false) {
        // Resumed: anything queued may go again.
        state.image_generation.wake(user);
    }
    Ok(row)
}

/// Whether `user` runs `world_id` (its Owner or a Game Master).
async fn runs_world(
    conn: &mut PgConnection,
    user: Uuid,
    world_id: Uuid,
) -> Result<bool, sqlx::Error> {
    use std::str::FromStr as _;
    Ok(
        match crate::auth::world_membership::require_world_member_pg(conn, user, world_id).await {
            Ok(role) => thunderforge_core::models::invites::WorldMemberRole::from_str(&role)
                .is_ok_and(|r| r.can_change_roles()),
            Err(_) => false,
        },
    )
}

/// Ends a share and does what follows: the kind's own queued subjects end,
/// their followers are told, and (by a Game Master) the sharer gets a
/// notice.
async fn end_and_tell(
    state: &AppState,
    conn: &mut PgConnection,
    share: &ShareRow,
    reason: EndReason,
    by: Uuid,
) -> Result<(), sqlx::Error> {
    let mut changed = end(conn, share.id, reason).await?;
    if let Some(kind) = kinds::kind(&share.kind) {
        changed.extend(kind.end_queued(conn, share.id).await?);
    }
    if matches!(reason, EndReason::StoppedByGm | EndReason::SharingTurnedOff)
        && let Some(sharer) = share.sharer_id
        && sharer != by
    {
        notices::share_stopped(conn, sharer, share, reason).await?;
    }
    for id in changed {
        state.image_generation.changed(id);
    }
    Ok(())
}

/// Stops a share: its sharer's (`stopConnectionShare`), or a Game Master
/// of its world's (`stopWorldConnectionShare`, `as_gm`). Anyone else, and
/// a Game Master on the sharer's field, read it as no share, recorded.
pub async fn stop(
    state: &AppState,
    user: Uuid,
    share_id: Uuid,
    as_gm: bool,
) -> async_graphql::Result<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let (share, reason) = if as_gm {
        crate::connection_refusals::admit(&mut conn, user)
            .await
            .map_err(db)??;
        let found = load_share(&mut conn, share_id).await.map_err(db)?;
        let allowed = match &found {
            Some(share) if share.live() => runs_world(&mut conn, user, share.world_id)
                .await
                .map_err(db)?,
            _ => false,
        };
        match found {
            Some(share) if allowed => (share, EndReason::StoppedByGm),
            _ => {
                let _ = crate::connection_refusals::record(
                    &mut conn,
                    Some(user),
                    crate::connection_refusals::Kind::LocalAi,
                    "graphql.stopWorldConnectionShare",
                )
                .await;
                return Err(refusal("NOT_FOUND", NO_SUCH_SHARE));
            }
        }
    } else {
        let share =
            own_live_share(&mut conn, user, share_id, "graphql.stopConnectionShare").await?;
        (share, EndReason::Stopped)
    };
    end_and_tell(state, &mut conn, &share, reason, user)
        .await
        .map_err(db)?;
    Ok(true)
}

/// A Game Master turns sharing with their world on or off (FR-030). Off
/// ends every live share with it, each sharer told; on lets members share
/// again (nothing ended comes back).
pub async fn set_world_sharing(
    state: &AppState,
    user: Uuid,
    world_id: Uuid,
    allowed: bool,
) -> async_graphql::Result<()> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    require_member(&mut conn, user, world_id).await?;
    if !runs_world(&mut conn, user, world_id).await.map_err(db)? {
        return Err(refusal(
            "FORBIDDEN",
            "Only the world's Game Master decides whether members share generators with it",
        ));
    }
    sqlx::query!(
        "UPDATE worlds SET connection_sharing_allowed = $2 WHERE id = $1",
        world_id,
        allowed
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    if !allowed {
        for share in live_shares_in_world(&mut conn, world_id)
            .await
            .map_err(db)?
        {
            end_and_tell(state, &mut conn, &share, EndReason::SharingTurnedOff, user)
                .await
                .map_err(db)?;
        }
    }
    Ok(())
}
