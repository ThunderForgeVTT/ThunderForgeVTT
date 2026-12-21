//! Discord roles that limit who may be invited to a world, and what happens
//! when a member loses the role they joined through (spec 123 US5, FR-036 to
//! FR-038).
//!
//! - A world with no role limits may invite any member of its server. With
//!   limits, only holders of a limited role, in Discord, the app and MCP
//!   alike, decided by the member's roles when the invite is decided
//!   (FR-037): from Discord, as the interaction says; from the app, as the
//!   companion last reported (research D13).
//! - Each limit grants Player or Trusted Player on joining. Never Game
//!   Master: there is no such grant to choose, and the column refuses it.
//! - A limit may let its holders join by themselves (`/thunderforge join`):
//!   they get their own single-use invite.
//! - When a member who joined through a role loses it, the world's choice
//!   decides (FR-038): tell the Game Master with one action to remove them
//!   (the default), remove them (their character stays, unclaimed), or
//!   nothing. A Game Master is never removed this way.
//!
//! Setting the limits is membership administration: never an assistant tool
//! (owner, 2026-12-21). The role-loss choice is one (GM only).

use async_graphql::{Context, Enum, Error, Object, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use thunderforge_discord_protocol::state::is_discord_id;
use thunderforge_discord_protocol::{Outcome, RoleLossChoice, RoleLostBody, SelfJoinBody};
use uuid::Uuid;

use super::Refusal;
use super::graphql::{WorldDiscordConnection, require_enabled, world_connection};
use super::requests::Request;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::image_generation::admission::refusal;
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// The ThunderForge role a Discord role grants on joining. There is no Game
/// Master grant (FR-036).
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[graphql(name = "DiscordRoleGrant")]
pub enum Grant {
    Player,
    TrustedPlayer,
}

impl Grant {
    /// As stored, in `discord_role_limits.grants`, `discord_invites.role` and
    /// `world_members.role`.
    pub fn as_stored(self) -> &'static str {
        match self {
            Grant::Player => "Player",
            Grant::TrustedPlayer => "TrustedPlayer",
        }
    }

    /// A stored grant; anything else (a Game Master above all) is `None`.
    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "Player" => Some(Grant::Player),
            "TrustedPlayer" => Some(Grant::TrustedPlayer),
            _ => None,
        }
    }
}

/// One role limit of a world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleLimit {
    pub role_id: String,
    pub grants: Grant,
    pub self_join: bool,
}

/// Whether a member may be invited, by their roles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// The world has no role limits: anyone in the server.
    Open,
    /// Through this role, granting this.
    Through {
        role_id: String,
        grants: Grant,
    },
    NotAllowed,
}

/// Whether a member holding `roles` may be invited to a world limited by
/// `limits` (`self_join`: they ask for themselves, which only a self-join
/// role allows; with no limits at all, nobody joins by themselves). Of
/// several roles, the one granting most decides.
pub fn admit(_limits: &[RoleLimit], _roles: &[String], _self_join: bool) -> Admission {
    Admission::NotAllowed
}

/// What a role limit looks like on the Connections page.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordRoleLimit {
    pub role_id: String,
    /// The role's name in the server, as the companion last saw it.
    pub role_name: Option<String>,
    /// The role is gone from the server (or the companion has not seen it):
    /// nobody is let in through it.
    pub missing: bool,
    pub grants: Grant,
    pub self_join: bool,
}

/// A role of the world's server, to choose from.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordRole {
    pub id: String,
    pub name: String,
}

/// A world's role limits and its server's roles.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordRoleLimits {
    pub world_id: Uuid,
    pub limits: Vec<DiscordRoleLimit>,
    pub roles: Vec<DiscordRole>,
}

/// The role-loss choice, for GraphQL.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
#[graphql(name = "DiscordRoleLossChoice")]
pub enum RoleLoss {
    Tell,
    Remove,
    Nothing,
}

impl From<RoleLoss> for RoleLossChoice {
    fn from(c: RoleLoss) -> Self {
        match c {
            RoleLoss::Tell => RoleLossChoice::Tell,
            RoleLoss::Remove => RoleLossChoice::Remove,
            RoleLoss::Nothing => RoleLossChoice::Nothing,
        }
    }
}

/// A world's role limits.
pub async fn limits_of(
    _conn: &mut PgConnection,
    _world_id: Uuid,
) -> Result<Vec<RoleLimit>, sqlx::Error> {
    Ok(Vec::new())
}

/// `discordRoleLimits`.
pub async fn role_limits(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
) -> GraphQLResult<DiscordRoleLimits> {
    Err(Error::new("not yet"))
}

/// `setDiscordRoleLimit`: add or change one. `grants` as stored.
pub async fn set_limit(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
    _role_id: &str,
    _grants: &str,
    _self_join: bool,
) -> GraphQLResult<DiscordRoleLimits> {
    Err(Error::new("not yet"))
}

/// `clearDiscordRoleLimit`.
pub async fn clear_limit(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
    _role_id: &str,
) -> GraphQLResult<DiscordRoleLimits> {
    Err(Error::new("not yet"))
}

/// `setDiscordRoleLossChoice` (a tool, GM only).
pub async fn set_role_loss(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
    _choice: RoleLossChoice,
) -> GraphQLResult<WorldDiscordConnection> {
    Err(Error::new("not yet"))
}

/// `dismissDiscordRoleLoss`: the Game Master keeps a member who lost their
/// role.
pub async fn dismiss_role_loss(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _invite_id: Uuid,
) -> GraphQLResult<bool> {
    Err(Error::new("not yet"))
}

/// What a role loss came to, per world it touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleLossDone {
    pub world_id: Uuid,
    pub user_id: Uuid,
    pub choice: RoleLossChoice,
    /// The member was removed (only under `remove`, never a Game Master).
    pub removed: bool,
}

/// `role_lost`: a member of `guild_id` now holds `roles`. Every world of
/// that server they joined through a role they no longer hold follows its
/// choice.
pub async fn role_lost(
    _state: &AppState,
    _guild_id: &str,
    _member: &str,
    _roles: &[String],
) -> Result<Vec<RoleLossDone>, sqlx::Error> {
    Ok(Vec::new())
}

/// The `role_lost` request (the companion noticed a member's roles change).
pub async fn role_lost_request(
    _state: &AppState,
    _request: &Request,
    _body: &RoleLostBody,
) -> Result<Outcome, Refusal> {
    Err(Refusal::Refused(
        thunderforge_discord_protocol::RefusalReason::NotYetAvailable,
    ))
}

/// The `self_join` request (`/thunderforge join`).
pub async fn self_join_request(
    _conn: &mut PgConnection,
    _request: &Request,
    _body: &SelfJoinBody,
) -> Result<Outcome, Refusal> {
    Err(Refusal::Refused(
        thunderforge_discord_protocol::RefusalReason::NotYetAvailable,
    ))
}

fn _unused(_: DateTime<Utc>, _: &str) -> bool {
    is_discord_id("")
}

// ------------------------------------------------------------ resolvers --

#[derive(Default)]
pub struct DiscordRoleQuery;

#[Object]
impl DiscordRoleQuery {
    /// A world's Discord role limits and its server's roles (Game Master).
    async fn discord_role_limits(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<DiscordRoleLimits> {
        let user = authenticated_user(ctx)?;
        let state = app_state(ctx)?;
        require_enabled(state).await?;
        role_limits(state, user.user_id, user.is_admin, world_id).await
    }
}

#[derive(Default)]
pub struct DiscordRoleMutation;

#[Object]
impl DiscordRoleMutation {
    /// Let holders of a Discord role be invited (Game Master), granting
    /// Player or Trusted Player on joining; `selfJoin` lets them ask for
    /// their own invite in Discord.
    async fn set_discord_role_limit(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        role_id: String,
        grants: Grant,
        self_join: bool,
    ) -> GraphQLResult<DiscordRoleLimits> {
        let user = authenticated_user(ctx)?;
        set_limit(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            role_id.trim(),
            grants.as_stored(),
            self_join,
        )
        .await
    }

    /// Remove a Discord role limit (Game Master).
    async fn clear_discord_role_limit(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        role_id: String,
    ) -> GraphQLResult<DiscordRoleLimits> {
        let user = authenticated_user(ctx)?;
        clear_limit(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            role_id.trim(),
        )
        .await
    }

    /// What happens when someone who joined a world through a Discord role
    /// loses that role (Game Master only): `TELL` the Game Master, who may
    /// remove them (the default); `REMOVE` them, their character staying in
    /// the world unclaimed; or `NOTHING`. A Game Master is never removed.
    #[graphql(directive = mcp::apply("connections:write".to_owned(), None))]
    async fn set_discord_role_loss_choice(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        choice: RoleLoss,
    ) -> GraphQLResult<WorldDiscordConnection> {
        let user = authenticated_user(ctx)?;
        set_role_loss(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            choice.into(),
        )
        .await
    }

    /// Keep a member who lost the Discord role they joined through (Game
    /// Master): the notice goes.
    async fn dismiss_discord_role_loss(
        &self,
        ctx: &Context<'_>,
        invite_id: Uuid,
    ) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        dismiss_role_loss(app_state(ctx)?, user.user_id, user.is_admin, invite_id).await
    }
}

#[allow(dead_code)]
fn _keep(_: &Context<'_>) -> GraphQLResult<()> {
    let _ = refusal("X", "x");
    let _ = world_connection;
    Ok(())
}
