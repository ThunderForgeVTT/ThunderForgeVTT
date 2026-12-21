//! Inviting a member of a world's Discord server (spec 123 US4, FR-040 to
//! FR-043).
//!
//! STUB: tests first (i123). The implementation follows.

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use thunderforge_discord_protocol::{DmUndeliverableBody, InviteBody, Outcome};
use uuid::Uuid;

use super::Refusal;
use super::requests::Request;
use super::role_limits::Grant;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::state::AppState;

/// How long an invite lasts unless the Game Master chooses shorter (US4
/// scenario 5): seven days.
pub const DEFAULT_EXPIRY_HOURS: i64 = 7 * 24;

/// Where an invite's button leads: `/join/discord/<token>`, whole when the
/// instance's public address is known.
pub fn link_for(_origin: Option<&str>, _token: &str) -> String {
    String::new()
}

/// An invite sent, as the Connections page lists it.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordInviteSent {
    pub id: Uuid,
    pub discord_user_id: String,
    /// The member's name in the server, as the companion last saw it.
    pub member_name: Option<String>,
    pub offered_actor_id: Option<Uuid>,
    pub offered_actor_name: Option<String>,
    pub role: Grant,
    /// `sent`, `undeliverable`, `used`, `revoked` or `expired`.
    pub state: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    /// Who joined with it.
    pub used_by: Option<String>,
    pub used_by_user_id: Option<Uuid>,
    /// Joined through this Discord role.
    pub via_role_id: Option<String>,
    /// They lost that role, and the Game Master was told (FR-038).
    pub role_lost_at: Option<DateTime<Utc>>,
    /// `told`, `removed` or `dismissed`.
    pub role_loss: Option<String>,
    /// They are still in the world.
    pub still_member: bool,
}

/// What sending an invite gave the Game Master.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordInviteResult {
    pub invite: DiscordInviteSent,
    /// The button's link, to pass on another way if the message does not
    /// arrive (US4 scenario 6). Shown once: only its hash is kept.
    pub link: String,
}

/// A member of the world's server the Game Master may invite.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordGuildMember {
    pub discord_user_id: String,
    pub display_name: String,
    /// Already linked to a ThunderForge account that is in the world.
    pub in_world: bool,
}

/// What the person holding a Discord invite sees before joining.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordInvitePreview {
    pub world_id: Uuid,
    pub world_name: String,
    pub invited_by: Option<String>,
    pub offered_actor_id: Option<Uuid>,
    pub offered_actor_name: Option<String>,
    pub role: Grant,
    /// `usable`, `used`, `revoked` or `expired`.
    pub state: String,
    pub already_member: bool,
}

/// A join through a Discord invite.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordInviteJoined {
    pub world_id: Uuid,
    pub role: Grant,
    /// The offered character, while it is still open (FR-043).
    pub offered_actor_id: Option<Uuid>,
    /// Their account is now linked to the Discord account invited.
    pub discord_linked: bool,
    /// They joined with another account: linking is offered, not forced.
    pub link_offered: bool,
}

/// An invite asked for.
#[derive(Debug, Clone)]
pub struct Sending<'a> {
    pub world_id: Uuid,
    pub by: Uuid,
    pub is_admin: bool,
    pub member: &'a str,
    /// The member's roles as Discord said when asked; `None`: as the
    /// companion last reported (asked from the app).
    pub member_roles: Option<&'a [String]>,
    pub offered_actor: Option<Uuid>,
    pub trusted: bool,
    pub expires_in_hours: Option<i64>,
}

/// `sendDiscordInvite`.
#[allow(clippy::too_many_arguments)]
pub async fn send_invite(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
    _member: &str,
    _offered_actor: Option<Uuid>,
    _trusted: bool,
    _expires_in_hours: Option<i64>,
) -> GraphQLResult<DiscordInviteResult> {
    Err(Error::new("not yet"))
}

/// `revokeDiscordInvite`.
pub async fn revoke_invite(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _invite_id: Uuid,
) -> GraphQLResult<bool> {
    Err(Error::new("not yet"))
}

/// `discordInvites`.
pub async fn invites_sent(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
) -> GraphQLResult<Vec<DiscordInviteSent>> {
    Err(Error::new("not yet"))
}

/// `discordGuildMembers`.
pub async fn guild_members(
    _state: &AppState,
    _user_id: Uuid,
    _is_admin: bool,
    _world_id: Uuid,
    _search: Option<&str>,
) -> GraphQLResult<Vec<DiscordGuildMember>> {
    Err(Error::new("not yet"))
}

/// `discordInvite(token)`.
pub async fn preview(
    _state: &AppState,
    _user_id: Uuid,
    _token: &str,
) -> GraphQLResult<DiscordInvitePreview> {
    Err(Error::new("not yet"))
}

/// `joinWithDiscordInvite(token)`.
pub async fn join(
    _state: &AppState,
    _user_id: Uuid,
    _token: &str,
) -> GraphQLResult<DiscordInviteJoined> {
    Err(Error::new("not yet"))
}

/// The `invite` request (`/thunderforge invite`).
pub async fn invite_request(
    _conn: &mut PgConnection,
    _request: &Request,
    _body: &InviteBody,
) -> Result<Outcome, Refusal> {
    Err(Refusal::Refused(
        thunderforge_discord_protocol::RefusalReason::NotYetAvailable,
    ))
}

/// The `dm_undeliverable` request.
pub async fn undeliverable_request(
    _conn: &mut PgConnection,
    _request: &Request,
    _body: &DmUndeliverableBody,
) -> Result<Outcome, Refusal> {
    Err(Refusal::Refused(
        thunderforge_discord_protocol::RefusalReason::NotYetAvailable,
    ))
}

// ------------------------------------------------------------ resolvers --

#[derive(Default)]
pub struct DiscordInviteQuery;

#[Object]
impl DiscordInviteQuery {
    /// The invites a world sent through Discord (Game Master).
    async fn discord_invites(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<DiscordInviteSent>> {
        let user = authenticated_user(ctx)?;
        invites_sent(app_state(ctx)?, user.user_id, user.is_admin, world_id).await
    }

    /// Members of the world's Discord server the Game Master may invite,
    /// by name; only holders of a limited role when the world has role
    /// limits.
    async fn discord_guild_members(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        search: Option<String>,
    ) -> GraphQLResult<Vec<DiscordGuildMember>> {
        let user = authenticated_user(ctx)?;
        guild_members(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            search.as_deref(),
        )
        .await
    }

    /// A Discord invite, as its holder sees it before joining.
    async fn discord_invite(
        &self,
        ctx: &Context<'_>,
        token: String,
    ) -> GraphQLResult<DiscordInvitePreview> {
        let user = authenticated_user(ctx)?;
        preview(app_state(ctx)?, user.user_id, token.trim()).await
    }
}

#[derive(Default)]
pub struct DiscordInviteMutation;

#[Object]
impl DiscordInviteMutation {
    /// Invite a member of the world's Discord server (Game Master): they
    /// get a direct message with a button that is theirs alone, optionally
    /// offering an open character. `trusted`: they join as Trusted Player.
    /// `expiresInHours`: at most 168 (seven days, the default).
    async fn send_discord_invite(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        discord_user_id: String,
        offered_actor_id: Option<Uuid>,
        #[graphql(default)] trusted: bool,
        expires_in_hours: Option<i64>,
    ) -> GraphQLResult<DiscordInviteResult> {
        let user = authenticated_user(ctx)?;
        send_invite(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            discord_user_id.trim(),
            offered_actor_id,
            trusted,
            expires_in_hours,
        )
        .await
    }

    /// Withdraw a Discord invite not yet used (Game Master).
    async fn revoke_discord_invite(
        &self,
        ctx: &Context<'_>,
        invite_id: Uuid,
    ) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        revoke_invite(app_state(ctx)?, user.user_id, user.is_admin, invite_id).await
    }

    /// Join the world a Discord invite is for, with the invite's role. The
    /// invite is used up only by this join.
    async fn join_with_discord_invite(
        &self,
        ctx: &Context<'_>,
        token: String,
    ) -> GraphQLResult<DiscordInviteJoined> {
        let user = authenticated_user(ctx)?;
        join(app_state(ctx)?, user.user_id, token.trim()).await
    }
}
