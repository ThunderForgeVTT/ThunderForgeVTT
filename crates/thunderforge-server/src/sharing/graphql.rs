//! Spec 125's GraphQL (contracts/graphql.md). Every field is also an
//! assistant tool (`@mcp`, Constitution VIII), with the scope the contract
//! names: `images:share` for the sharer's own shares, `images:generate` for
//! a member reading the world's shares.

use async_graphql::{
    ComplexObject, Context, Enum, Error, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{ShareRow, kinds};
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::image_generation::graphql::{ImageGenerationState, ImageGenerationTarget};
use crate::image_generation::reference_support::{self, ReferenceCapability};
use crate::image_generation::targets::TargetKind;
use crate::mcp::directive::mcp;

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

/// A kind of connection that may be shared.
#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
#[graphql(name = "ShareableKind")]
pub enum ShareableKindName {
    LocalAi,
}

impl ShareableKindName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalAi => crate::image_generation::shared::KIND,
        }
    }

    /// The only kind there is today; a second kind adds its arm here.
    fn of(_raw: &str) -> Self {
        Self::LocalAi
    }
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum ShareRunMode {
    AtOnce,
    WaitsForApproval,
}

impl From<ShareRunMode> for super::RunMode {
    fn from(m: ShareRunMode) -> Self {
        match m {
            ShareRunMode::AtOnce => Self::AtOnce,
            ShareRunMode::WaitsForApproval => Self::WaitsForApproval,
        }
    }
}

impl From<super::RunMode> for ShareRunMode {
    fn from(m: super::RunMode) -> Self {
        match m {
            super::RunMode::AtOnce => Self::AtOnce,
            super::RunMode::WaitsForApproval => Self::WaitsForApproval,
        }
    }
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum ShareTargets {
    /// A member's own characters' portraits and tokens.
    OwnCharacters,
    /// Whatever the member may already change in the world.
    WhatTheyMayChange,
}

impl From<ShareTargets> for super::Targets {
    fn from(t: ShareTargets) -> Self {
        match t {
            ShareTargets::OwnCharacters => Self::OwnCharacters,
            ShareTargets::WhatTheyMayChange => Self::WhatTheyMayChange,
        }
    }
}

impl From<super::Targets> for ShareTargets {
    fn from(t: super::Targets) -> Self {
        match t {
            super::Targets::OwnCharacters => Self::OwnCharacters,
            super::Targets::WhatTheyMayChange => Self::WhatTheyMayChange,
        }
    }
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum ShareEndReason {
    Stopped,
    StoppedByGm,
    SharingTurnedOff,
    ConnectionRevoked,
    SharerLeft,
}

impl From<super::EndReason> for ShareEndReason {
    fn from(r: super::EndReason) -> Self {
        match r {
            super::EndReason::Stopped => Self::Stopped,
            super::EndReason::StoppedByGm => Self::StoppedByGm,
            super::EndReason::SharingTurnedOff => Self::SharingTurnedOff,
            super::EndReason::ConnectionRevoked => Self::ConnectionRevoked,
            super::EndReason::SharerLeft => Self::SharerLeft,
        }
    }
}

/// How a share looks to one member, now.
#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum SharedGeneratorState {
    Online,
    Offline,
    Paused,
    AtLimit,
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum SharedRequestApproval {
    NotNeeded,
    Awaiting,
    Approved,
    Declined,
    Lapsed,
    Stopped,
}

impl From<super::Approval> for SharedRequestApproval {
    fn from(a: super::Approval) -> Self {
        match a {
            super::Approval::NotNeeded => Self::NotNeeded,
            super::Approval::Awaiting => Self::Awaiting,
            super::Approval::Approved => Self::Approved,
            super::Approval::Declined => Self::Declined,
            super::Approval::Lapsed => Self::Lapsed,
            super::Approval::Stopped => Self::Stopped,
        }
    }
}

/// A world, by id and name.
#[derive(SimpleObject, Debug, Clone)]
pub struct WorldSummary {
    pub id: Uuid,
    pub name: String,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct ConnectionShareRules {
    pub run_mode: ShareRunMode,
    /// Pictures each member may ask for in a rolling day; null: no cap.
    pub daily_cap: Option<i32>,
    pub targets: ShareTargets,
    /// The sharer's own pictures go ahead of shared ones not yet started.
    pub sharer_first: bool,
}

impl From<&ShareRow> for ConnectionShareRules {
    fn from(s: &ShareRow) -> Self {
        Self {
            run_mode: s.run_mode().into(),
            daily_cap: s.daily_cap,
            targets: s.targets().into(),
            sharer_first: s.sharer_first,
        }
    }
}

#[derive(InputObject, Debug, Clone)]
pub struct ConnectionShareRulesInput {
    pub run_mode: ShareRunMode,
    /// 1-200 pictures per member per rolling day; null: no cap.
    pub daily_cap: Option<i32>,
    pub targets: ShareTargets,
    pub sharer_first: bool,
}

impl From<ConnectionShareRulesInput> for super::Rules {
    fn from(r: ConnectionShareRulesInput) -> Self {
        Self {
            run_mode: r.run_mode.into(),
            daily_cap: r.daily_cap,
            targets: r.targets.into(),
            sharer_first: r.sharer_first,
        }
    }
}

#[derive(InputObject, Debug, Clone)]
pub struct ShareConnectionInput {
    pub kind: ShareableKindName,
    /// One of your own connections: for LOCAL_AI, a generator's id from
    /// your Connections page.
    pub connection_id: Uuid,
    /// A world you are a member of.
    pub world_id: Uuid,
    pub rules: ConnectionShareRulesInput,
}

/// A request through a share, as its sharer sees it: who asked, for what
/// kind of target, how it stands. Never its prompt, never its picture.
#[derive(SimpleObject, Debug, Clone)]
pub struct SharedRequestSummary {
    pub id: Uuid,
    pub asker_name: String,
    pub target_kind: TargetKind,
    pub state: ImageGenerationState,
    pub approval: SharedRequestApproval,
    pub created_at: DateTime<Utc>,
}

/// A share, as its sharer sees it.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct ConnectionShare {
    pub id: Uuid,
    pub kind: ShareableKindName,
    pub connection_id: Uuid,
    /// The connection's own label (the generator's name).
    pub connection_name: String,
    pub world: WorldSummary,
    pub rules: ConnectionShareRules,
    pub paused: bool,
    pub created_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub ended_reason: Option<ShareEndReason>,
}

#[ComplexObject]
impl ConnectionShare {
    /// Recent requests through this share: who, what kind of target, state.
    /// No prompt, no picture.
    async fn recent_requests(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 20)] limit: i32,
    ) -> GraphQLResult<Vec<SharedRequestSummary>> {
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        super::recent_requests(&mut conn, self.id, i64::from(limit.clamp(1, 100)))
            .await
            .map_err(db)
    }
}

/// A share, as a member of its world sees it.
#[derive(SimpleObject, Debug, Clone)]
pub struct WorldConnectionShare {
    /// Pass it as `shareId` to `generateImage`.
    pub id: Uuid,
    pub kind: ShareableKindName,
    pub sharer_name: String,
    pub model_label: Option<String>,
    /// Whether it can paint from reference pictures; UNKNOWN is treated as no.
    pub references: ReferenceCapability,
    /// Where reference pictures sent through it go; null when it is yours.
    pub references_notice: Option<String>,
    pub rules: ConnectionShareRules,
    /// For the caller.
    pub state: SharedGeneratorState,
    /// For the caller; null: no cap.
    pub remaining_today: Option<i32>,
    /// When AT_LIMIT: when the caller may ask again.
    pub resets_at: Option<DateTime<Utc>>,
    /// The caller is the sharer.
    pub mine: bool,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct WorldConnectionSharing {
    /// Whether members may share with the world.
    pub allowed: bool,
    pub shares: Vec<WorldConnectionShare>,
}

impl From<super::WorldShareView> for WorldConnectionShare {
    fn from(v: super::WorldShareView) -> Self {
        Self {
            id: v.share.id,
            kind: ShareableKindName::of(&v.share.kind),
            sharer_name: v.share.sharer_name.clone(),
            model_label: v.model_label,
            references: ReferenceCapability::of_stored(v.references.as_deref()),
            references_notice: (!v.mine).then(|| reference_support::notice(&v.share.sharer_name)),
            rules: ConnectionShareRules::from(&v.share),
            state: v.state,
            remaining_today: v.remaining_today,
            resets_at: v.resets_at,
            mine: v.mine,
        }
    }
}

/// A share row, with what its sharer's lists name.
pub async fn connection_share(
    conn: &mut sqlx::PgConnection,
    share: ShareRow,
) -> Result<ConnectionShare, sqlx::Error> {
    let connection_name = match kinds::kind(&share.kind) {
        Some(kind) => kind.connection_name(conn, share.connection_id).await?,
        None => None,
    }
    .unwrap_or_default();
    let world_name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", share.world_id)
        .fetch_optional(&mut *conn)
        .await?
        .unwrap_or_default();
    Ok(ConnectionShare {
        id: share.id,
        kind: ShareableKindName::of(&share.kind),
        connection_id: share.connection_id,
        connection_name,
        world: WorldSummary {
            id: share.world_id,
            name: world_name,
        },
        rules: ConnectionShareRules::from(&share),
        paused: share.paused_at.is_some(),
        created_at: share.created_at,
        ended_at: share.ended_at,
        ended_reason: share
            .ended_reason
            .as_deref()
            .and_then(super::EndReason::parse)
            .map(Into::into),
    })
}

#[derive(Default)]
pub struct SharingQuery;

#[Object]
impl SharingQuery {
    /// The generators you share with worlds, newest first, each with its
    /// rules and its recent requests (who asked and for what kind of
    /// target; never a prompt or a picture). `includeEnded` adds the
    /// shares that ended.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn my_connection_shares(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = false)] include_ended: bool,
    ) -> GraphQLResult<Vec<ConnectionShare>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let mut rows = super::shares_of(&mut conn, user.user_id, include_ended)
            .await
            .map_err(db)?;
        if let Some(granted) = assistant_worlds(ctx, &mut conn).await? {
            rows.retain(|row| granted.contains(&row.world_id));
        }
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(connection_share(&mut conn, row).await.map_err(db)?);
        }
        Ok(out)
    }

    /// The image generators members have shared with this world, by whom,
    /// and how each stands for you now: ONLINE, OFFLINE, PAUSED or AT_LIMIT
    /// (with `resetsAt`). To ask one for a picture, pass its `id` as
    /// `shareId` to `generateImage`; the picture is made on the sharer's
    /// computer, which receives your description to draw it.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn world_connection_shares(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldConnectionSharing> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        world_sharing(state, user.user_id, world_id).await
    }

    /// Requests waiting for your decision on the generators you share,
    /// oldest first: who asked, in which world, for which picture, and
    /// their description. This is the only place you see a member's
    /// description, and only while it waits for you. Decide each with
    /// `approveSharedRequest` or `declineSharedRequest`; one left a day
    /// lapses.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn pending_shared_requests(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<Vec<PendingSharedRequest>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let mut rows = crate::image_generation::shared::pending_for(&mut conn, user.user_id)
            .await
            .map_err(db)?;
        if let Some(granted) = assistant_worlds(ctx, &mut conn).await? {
            rows.retain(|row| granted.contains(&row.world_id));
        }
        Ok(rows
            .into_iter()
            .map(|p| PendingSharedRequest {
                id: p.id,
                world: WorldSummary {
                    id: p.world_id,
                    name: p.world_name,
                },
                asker_name: p.asker_name,
                target: ImageGenerationTarget {
                    kind: TargetKind::parse(&p.target_kind).unwrap_or(TargetKind::Actor),
                    id: p.target_id,
                    role: p.target_role,
                },
                target_label: p.target_label,
                prompt: p.prompt,
                negative_prompt: p.negative_prompt,
                reference_count: p.reference_count as i32,
                created_at: p.created_at,
                lapses_at: p.created_at
                    + chrono::Duration::hours(super::approval::LAPSE_AFTER_HOURS),
            })
            .collect())
    }
}

/// Through an assistant, the worlds its connection was granted; `None` in
/// the app. `myConnectionShares` and `pendingSharedRequests` name no world,
/// so reach has nothing to check: each keeps to these itself, or an
/// assistant granted one world would read another's shares, members and
/// descriptions (spec 107 T021, spec 124).
async fn assistant_worlds(
    ctx: &Context<'_>,
    conn: &mut sqlx::PgConnection,
) -> GraphQLResult<Option<std::collections::BTreeSet<Uuid>>> {
    let Some(call) = ctx.data_opt::<crate::mcp::grant::McpCall>() else {
        return Ok(None);
    };
    let worlds = crate::graphql::assistants::connection_worlds(conn, call.connection_id)
        .await
        .map_err(db)?;
    Ok(Some(worlds.into_iter().map(|w| w.world_id).collect()))
}

/// A world's sharing, as `user` (a member) sees it.
async fn world_sharing(
    state: &crate::state::AppState,
    user: Uuid,
    world_id: Uuid,
) -> GraphQLResult<WorldConnectionSharing> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    super::require_member(&mut conn, user, world_id).await?;
    let allowed = sqlx::query_scalar!(
        "SELECT connection_sharing_allowed FROM worlds WHERE id = $1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    let on = super::flag_on(state).await;
    let views = if on {
        super::world_view(&mut conn, user, world_id)
            .await
            .map_err(db)?
    } else {
        Vec::new()
    };
    Ok(WorldConnectionSharing {
        allowed: allowed && on,
        shares: views.into_iter().map(Into::into).collect(),
    })
}

/// A request waiting for the sharer's decision: the only place the sharer
/// sees an asker's description (FR-050).
#[derive(SimpleObject, Debug, Clone)]
pub struct PendingSharedRequest {
    /// Pass it as `sharedRequestId` to approve or decline it.
    pub id: Uuid,
    pub world: WorldSummary,
    pub asker_name: String,
    pub target: ImageGenerationTarget,
    /// The character's, lore entry's, world's or scene's name.
    pub target_label: String,
    pub prompt: String,
    pub negative_prompt: String,
    /// How many reference pictures would be sent to your machine with it.
    /// Not whose they are.
    pub reference_count: i32,
    pub created_at: DateTime<Utc>,
    /// When it lapses if you have not decided.
    pub lapses_at: DateTime<Utc>,
}

/// One request through a share, as its sharer sees it.
async fn request_summary(
    state: &crate::state::AppState,
    id: Uuid,
) -> GraphQLResult<SharedRequestSummary> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    super::request_summary(&mut conn, id)
        .await
        .map_err(db)?
        .ok_or_else(|| Error::new("No such request"))
}

#[derive(Default)]
pub struct SharingMutation;

#[Object]
impl SharingMutation {
    /// Share one of your own image generators with a world you are a member
    /// of, under your rules: whether requests run at once or wait for your
    /// approval, a per-member daily cap, what members may ask for, and
    /// whether your own pictures go first. Members then ask it for pictures
    /// with `generateImage`'s `shareId`; you never see their pictures, and
    /// their descriptions only while a request waits for your approval.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn share_connection(
        &self,
        ctx: &Context<'_>,
        input: ShareConnectionInput,
    ) -> GraphQLResult<ConnectionShare> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let row = super::share(
            state,
            user.user_id,
            super::ShareRequest {
                kind: input.kind.as_str(),
                connection_id: input.connection_id,
                world_id: input.world_id,
                rules: input.rules.into(),
            },
        )
        .await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        connection_share(&mut conn, row).await.map_err(db)
    }

    /// Change the rules of a generator you share (`rules`), or pause or
    /// resume it (`paused`). Requests already admitted keep their place,
    /// and those waiting for your approval keep waiting; a pause refuses
    /// new requests until you resume.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn update_connection_share(
        &self,
        ctx: &Context<'_>,
        share_id: Uuid,
        rules: Option<ConnectionShareRulesInput>,
        paused: Option<bool>,
    ) -> GraphQLResult<ConnectionShare> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let row =
            super::update(state, user.user_id, share_id, rules.map(Into::into), paused).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        connection_share(&mut conn, row).await.map_err(db)
    }

    /// Stop sharing one of your generators with a world. Its requests not
    /// yet started end, their askers told; pictures already being made
    /// finish.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn stop_connection_share(
        &self,
        ctx: &Context<'_>,
        share_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        super::stop(state, user.user_id, share_id, false).await
    }

    /// As a Game Master of the share's world, stop a member's generator
    /// being shared with it. The sharer is told; requests not yet started
    /// end.
    #[graphql(directive = mcp::apply("connections:write".to_owned(), None))]
    async fn stop_world_connection_share(
        &self,
        ctx: &Context<'_>,
        share_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        super::stop(state, user.user_id, share_id, true).await
    }

    /// Approve a request waiting for your decision (`sharedRequestId` from
    /// `pendingSharedRequests`): it joins your generator's queue now.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn approve_shared_request(
        &self,
        ctx: &Context<'_>,
        shared_request_id: Uuid,
    ) -> GraphQLResult<SharedRequestSummary> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let row = super::approval::approve(state, user.user_id, shared_request_id).await?;
        request_summary(state, row.id).await
    }

    /// Decline a request waiting for your decision, with an optional reason
    /// (at most 300 characters) the asker sees. It counts against no limit.
    #[graphql(directive = mcp::apply("images:share".to_owned(), None))]
    async fn decline_shared_request(
        &self,
        ctx: &Context<'_>,
        shared_request_id: Uuid,
        reason: Option<String>,
    ) -> GraphQLResult<SharedRequestSummary> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let row = super::approval::decline(state, user.user_id, shared_request_id, reason).await?;
        request_summary(state, row.id).await
    }

    /// As the world's Game Master, decide whether members may share their
    /// generators with it. Turning it off ends every share with the world
    /// (requests not yet started end) and tells each sharer.
    #[graphql(directive = mcp::apply("connections:write".to_owned(), None))]
    async fn set_world_connection_sharing(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        allowed: bool,
    ) -> GraphQLResult<WorldConnectionSharing> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        super::set_world_sharing(state, user.user_id, world_id, allowed).await?;
        world_sharing(state, user.user_id, world_id).await
    }
}

/// One generator a member may ask in a world (`ImageGenerationStatus`).
#[derive(SimpleObject, Debug, Clone)]
pub struct GeneratorChoice {
    /// Null: the caller's own generator.
    pub share_id: Option<Uuid>,
    /// "Your generator" or "{sharer}'s generator".
    pub label: String,
    pub state: SharedGeneratorState,
    /// Whether it can paint from reference pictures; UNKNOWN is treated as
    /// no. Null: your own, with none connected.
    pub references: Option<ReferenceCapability>,
    /// Where reference pictures sent to it go; null when it is yours.
    pub references_notice: Option<String>,
    pub remaining_today: Option<i32>,
    pub resets_at: Option<DateTime<Utc>>,
}

/// Adds the caller's choices of generator in `world_id` to their status:
/// their own, then each share with the world that is not theirs. The
/// status is available when their own generator is connected or any share
/// is listed (owner, 2026-12-22).
pub async fn add_generators(
    state: &crate::state::AppState,
    user: Uuid,
    world_id: Uuid,
    status: &mut crate::image_generation::graphql::ImageGenerationStatus,
) -> GraphQLResult<()> {
    let flag_reason = status.reason.as_deref() == Some("FEATURE_OFF");
    status.generators.push(GeneratorChoice {
        share_id: None,
        label: "Your generator".to_owned(),
        state: if status.available {
            SharedGeneratorState::Online
        } else {
            SharedGeneratorState::Offline
        },
        references: status.references,
        references_notice: None,
        remaining_today: Some(status.remaining_today),
        resets_at: None,
    });
    if flag_reason || !super::flag_on(state).await {
        return Ok(());
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let allowed = sqlx::query_scalar!(
        "SELECT connection_sharing_allowed FROM worlds WHERE id = $1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .unwrap_or(false);
    if !allowed {
        return Ok(());
    }
    for view in super::world_view(&mut conn, user, world_id)
        .await
        .map_err(db)?
    {
        if view.mine {
            continue;
        }
        status.generators.push(GeneratorChoice {
            share_id: Some(view.share.id),
            label: format!("{}'s generator", view.share.sharer_name),
            state: view.state,
            references: Some(ReferenceCapability::of_stored(view.references.as_deref())),
            references_notice: Some(reference_support::notice(&view.share.sharer_name)),
            remaining_today: view.remaining_today,
            resets_at: view.resets_at,
        });
    }
    // Owner, 2026-12-22: Generate stays offered while any share is listed,
    // whatever its state, so the dialog can say why it cannot be used now
    // (at the limit, paused, offline). Asking is still refused by admission.
    if !status.available && status.generators.iter().any(|g| g.share_id.is_some()) {
        status.available = true;
        status.reason = None;
        status.message = None;
    }
    Ok(())
}
