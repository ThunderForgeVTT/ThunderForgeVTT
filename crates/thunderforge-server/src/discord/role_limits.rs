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
use sqlx::PgConnection;
use thunderforge_discord_protocol::state::{CompanionGuild, is_discord_id};
use thunderforge_discord_protocol::{
    Outcome, RefusalReason, RoleLossChoice, RoleLostBody, SelfJoinBody,
};
use uuid::Uuid;

use super::Refusal;
use super::graphql::{WorldDiscordConnection, require_enabled, world_connection};
use super::invites::{self, NewInvite};
use super::registration::{registration_of, world_of_channel};
use super::requests::Request;
use crate::auth::world_membership::is_dm_of_world_on;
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

    /// In words.
    pub fn words(self) -> &'static str {
        match self {
            Grant::Player => "Player",
            Grant::TrustedPlayer => "Trusted Player",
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
/// several roles, the one granting most decides; of equals, the first limit.
pub fn admit(limits: &[RoleLimit], roles: &[String], self_join: bool) -> Admission {
    if limits.is_empty() {
        return if self_join {
            Admission::NotAllowed
        } else {
            Admission::Open
        };
    }
    let mut best: Option<&RoleLimit> = None;
    for limit in limits {
        if !roles.contains(&limit.role_id) || (self_join && !limit.self_join) {
            continue;
        }
        if best.is_none_or(|b| limit.grants > b.grants) {
            best = Some(limit);
        }
    }
    match best {
        Some(l) => Admission::Through {
            role_id: l.role_id.clone(),
            grants: l.grants,
        },
        None => Admission::NotAllowed,
    }
}

/// The limits that let anyone in from the app: a role the companion does not
/// report in the server (deleted, or not yet seen) lets nobody in.
pub fn standing(limits: Vec<RoleLimit>, guild: Option<&CompanionGuild>) -> Vec<RoleLimit> {
    limits
        .into_iter()
        .map(|l| {
            if guild.is_some_and(|g| g.role(&l.role_id).is_some()) {
                l
            } else {
                // Held by nobody: still a limit, so the world stays limited.
                RoleLimit {
                    role_id: String::new(),
                    ..l
                }
            }
        })
        .collect()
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

fn db(e: impl std::fmt::Display) -> Error {
    tracing::warn!(error = %e, "Discord role limits: database");
    Error::new("Failed to reach the database")
}

/// The world's Game Master, of a registered world: its server's id.
pub(super) async fn game_master_of_registered(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<String> {
    if !is_dm_of_world_on(conn, user_id, is_admin, world_id).await {
        return Err(refusal(
            "NOT_GAME_MASTER",
            "Only the world's Game Master can do that.",
        ));
    }
    registration_of(conn, world_id)
        .await
        .map_err(db)?
        .map(|r| r.guild_id)
        .ok_or_else(|| {
            refusal(
                "NOT_REGISTERED",
                "Register this world in a Discord server first.",
            )
        })
}

/// A world's role limits.
pub async fn limits_of(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Vec<RoleLimit>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT role_id, grants, self_join FROM discord_role_limits
         WHERE world_id = $1 ORDER BY created_at, role_id",
        world_id
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            Some(RoleLimit {
                grants: Grant::parse(&r.grants)?,
                role_id: r.role_id,
                self_join: r.self_join,
            })
        })
        .collect())
}

async fn view(
    conn: &mut PgConnection,
    world_id: Uuid,
    guild_id: &str,
) -> Result<DiscordRoleLimits, sqlx::Error> {
    let limits = limits_of(conn, world_id).await?;
    let companion = super::companion::read(conn).await?;
    let guild = companion.guild(guild_id);
    let mut roles: Vec<DiscordRole> = guild
        .map(|g| {
            g.roles
                .iter()
                .map(|r| DiscordRole {
                    id: r.id.clone(),
                    name: r.name.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    roles.sort_by_key(|r| r.name.to_lowercase());
    Ok(DiscordRoleLimits {
        world_id,
        limits: limits
            .into_iter()
            .map(|l| {
                let seen = guild.and_then(|g| g.role(&l.role_id));
                DiscordRoleLimit {
                    role_name: seen.map(|r| r.name.clone()),
                    missing: seen.is_none(),
                    role_id: l.role_id,
                    grants: l.grants,
                    self_join: l.self_join,
                }
            })
            .collect(),
        roles,
    })
}

/// `discordRoleLimits`.
pub async fn role_limits(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<DiscordRoleLimits> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let guild_id = game_master_of_registered(&mut conn, user_id, is_admin, world_id).await?;
    view(&mut conn, world_id, &guild_id).await.map_err(db)
}

/// `setDiscordRoleLimit`: add or change one. `grants` as stored.
pub async fn set_limit(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    role_id: &str,
    grants: &str,
    self_join: bool,
) -> GraphQLResult<DiscordRoleLimits> {
    require_enabled(state).await?;
    let Some(grant) = Grant::parse(grants) else {
        return Err(refusal(
            "INVALID_GRANT",
            "A Discord role grants Player or Trusted Player, never Game Master.",
        ));
    };
    if !is_discord_id(role_id) {
        return Err(refusal("INVALID_DISCORD_ID", "That is not a Discord id."));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let guild_id = game_master_of_registered(&mut conn, user_id, is_admin, world_id).await?;
    sqlx::query!(
        "INSERT INTO discord_role_limits (world_id, role_id, grants, self_join)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (world_id, role_id) DO UPDATE
         SET grants = EXCLUDED.grants, self_join = EXCLUDED.self_join",
        world_id,
        role_id,
        grant.as_stored(),
        self_join
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    view(&mut conn, world_id, &guild_id).await.map_err(db)
}

/// `clearDiscordRoleLimit`.
pub async fn clear_limit(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    role_id: &str,
) -> GraphQLResult<DiscordRoleLimits> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let guild_id = game_master_of_registered(&mut conn, user_id, is_admin, world_id).await?;
    sqlx::query!(
        "DELETE FROM discord_role_limits WHERE world_id = $1 AND role_id = $2",
        world_id,
        role_id
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    view(&mut conn, world_id, &guild_id).await.map_err(db)
}

/// `setDiscordRoleLossChoice` (a tool, GM only).
pub async fn set_role_loss(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    choice: RoleLossChoice,
) -> GraphQLResult<WorldDiscordConnection> {
    require_enabled(state).await?;
    {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        game_master_of_registered(&mut conn, user_id, is_admin, world_id).await?;
        sqlx::query!(
            "UPDATE discord_registrations SET role_loss = $2 WHERE world_id = $1",
            world_id,
            choice.as_str()
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    }
    // The connection went back first: the view takes its own.
    world_connection(state, user_id, is_admin, world_id, None).await
}

/// `dismissDiscordRoleLoss`: the Game Master keeps a member who lost their
/// role. Whether there was a notice to dismiss.
pub async fn dismiss_role_loss(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    invite_id: Uuid,
) -> GraphQLResult<bool> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM discord_invites WHERE id = $1",
        invite_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .ok_or_else(|| refusal("INVITE_UNKNOWN", "There is no such invite."))?;
    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(refusal(
            "NOT_GAME_MASTER",
            "Only the world's Game Master can do that.",
        ));
    }
    let done = sqlx::query!(
        "UPDATE discord_invites SET role_loss = 'dismissed'
         WHERE id = $1 AND role_loss = 'told'",
        invite_id
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    Ok(done == 1)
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
/// choice, once. Someone who is now a Game Master (or owns the world) is
/// left alone, whatever the choice.
pub async fn role_lost(
    state: &AppState,
    guild_id: &str,
    member: &str,
    roles: &[String],
) -> Result<Vec<RoleLossDone>, sqlx::Error> {
    // Read on one connection, given back before anything is removed: a
    // removal is the app's own, and takes its own (spec 109).
    let candidates = {
        let mut conn = crate::db::acquire(&state.pg).await?;
        sqlx::query!(
            r#"SELECT i.id, i.world_id, i.used_by AS "used_by!", i.via_role_id AS "via_role_id!",
                      r.role_loss, w.created_by AS "owner?", m.role AS "member_role?"
               FROM discord_invites i
               JOIN discord_registrations r ON r.world_id = i.world_id AND r.guild_id = $1
               JOIN worlds w ON w.id = i.world_id
               LEFT JOIN world_members m ON m.world_id = i.world_id AND m.user_id = i.used_by
               WHERE i.discord_user_id = $2 AND i.state = 'used'
                 AND i.used_by IS NOT NULL AND i.via_role_id IS NOT NULL
                 AND i.role_lost_at IS NULL
               ORDER BY i.used_at"#,
            guild_id,
            member
        )
        .fetch_all(&mut *conn)
        .await?
    };
    let mut done = Vec::new();
    for c in candidates {
        if roles.contains(&c.via_role_id) {
            continue;
        }
        // Gone from the world already, or now running it: nothing to do.
        let Some(member_role) = c.member_role else {
            continue;
        };
        if Grant::parse(&member_role).is_none() || c.owner == Some(c.used_by) {
            continue;
        }
        let choice = RoleLossChoice::parse(&c.role_loss).unwrap_or_default();
        let removed = match (choice, c.owner) {
            (RoleLossChoice::Remove, Some(owner)) => {
                crate::graphql::mutations_invites::remove_member_impl(
                    state, owner, c.world_id, c.used_by,
                )
                .await
                .map_err(|e| {
                    tracing::warn!(error = ?e.message, "a Discord role loss could not remove a member; the Game Master is told instead");
                })
                .is_ok()
            }
            _ => false,
        };
        // Under `remove`, a removal that failed tells the Game Master.
        let mark = match choice {
            RoleLossChoice::Nothing => None,
            RoleLossChoice::Remove if removed => Some("removed"),
            _ => Some("told"),
        };
        let mut conn = crate::db::acquire(&state.pg).await?;
        let marked = sqlx::query!(
            "UPDATE discord_invites SET role_lost_at = now(), role_loss = $2
             WHERE id = $1 AND role_lost_at IS NULL",
            c.id,
            mark
        )
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if marked == 1 {
            done.push(RoleLossDone {
                world_id: c.world_id,
                user_id: c.used_by,
                choice,
                removed,
            });
        }
    }
    Ok(done)
}

/// The `role_lost` request (the companion noticed a member's roles change).
/// Asked by the companion for the member themselves.
pub async fn role_lost_request(
    state: &AppState,
    request: &Request,
    body: &RoleLostBody,
) -> Result<Outcome, Refusal> {
    let Some(guild_id) = request.guild_id.as_deref() else {
        return Err(Refusal::Refused(RefusalReason::Invalid));
    };
    if body.member_discord_user_id != request.discord_user_id {
        return Err(Refusal::Refused(RefusalReason::Invalid));
    }
    let done = role_lost(
        state,
        guild_id,
        &body.member_discord_user_id,
        &body.member_role_ids,
    )
    .await?;
    Ok(Outcome::done(
        format!("{} world(s) followed their role-loss choice.", done.len()),
        true,
    ))
}

/// The `self_join` request (`/thunderforge join`): a holder of a self-join
/// role gets their own single-use invite, privately.
pub async fn self_join_request(
    conn: &mut PgConnection,
    request: &Request,
    body: &SelfJoinBody,
) -> Result<Outcome, Refusal> {
    let Some(channel_id) = request.channel_id.as_deref() else {
        return Err(Refusal::Refused(RefusalReason::ChannelNotBound));
    };
    let world_id = world_of_channel(conn, channel_id)
        .await?
        .ok_or(Refusal::Refused(RefusalReason::ChannelNotBound))?;
    let limits = limits_of(conn, world_id).await?;
    let Admission::Through { role_id, grants } = admit(&limits, &body.member_role_ids, true) else {
        return Err(Refusal::Refused(RefusalReason::RoleNotAllowed));
    };
    if let Some(user_id) = super::identity::linked_user(conn, &request.discord_user_id).await?
        && crate::graphql::mutations_invites::is_member_or_owner(conn, user_id, world_id)
            .await
            .unwrap_or(false)
    {
        return Ok(Outcome::done("You are already in this world.", true));
    }
    let created = invites::create(
        conn,
        &NewInvite {
            world_id,
            member: &request.discord_user_id,
            offered_actor: None,
            role: grants,
            via_role_id: Some(&role_id),
            by: None,
            hours: invites::DEFAULT_EXPIRY_HOURS,
        },
    )
    .await?;
    let world: String = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Outcome::done(
        format!(
            "Your own invite to {world}, as {}: <{}>\nIt works once, for seven days. Keep it to yourself.",
            grants.words(),
            created.link
        ),
        true,
    ))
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
        role_limits(app_state(ctx)?, user.user_id, user.is_admin, world_id).await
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
