//! Inviting a member of a world's Discord server (spec 123 US4, FR-040 to
//! FR-043).
//!
//! The Game Master invites from the world's Connections page or with
//! `/thunderforge invite` in the world's channel. The server cannot send a
//! direct message (it holds no bot token): it queues one in `discord_posts`
//! for the member alone (`kind = 'invite'`, `recipient_discord_user_id`),
//! with the link as its button, and the companion sends it (research D13).
//! When Discord will not deliver it, the companion says so with a
//! `dm_undeliverable` request, and the Game Master is told; they were shown
//! the link once when they sent it, to pass on another way.
//!
//! The link is `/join/discord/<token>`, whole when the instance's public
//! address is set. Only the token's hash is kept. A use burns only in the
//! joining transaction (spec 027): looking at it, or being refused, burns
//! nothing. Signing in from it follows the instance's own sign-up policy:
//! it is not a world link (FR-041a, spec 088).

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Duration, Utc};
use sqlx::PgConnection;
use thunderforge_discord_protocol::state::is_discord_id;
use thunderforge_discord_protocol::{
    DmUndeliverableBody, InviteBody, Outcome, PostKind, PostText, RefusalReason, channels,
};
use uuid::Uuid;

use super::Refusal;
use super::graphql::require_enabled;
use super::registration::world_of_channel;
use super::requests::Request;
use super::role_limits::{Admission, Grant, admit, game_master_of_registered, limits_of, standing};
use crate::auth::world_membership::is_dm_of_world_on;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::image_generation::admission::refusal;
use crate::mcp::oauth::tokens::{hash_secret, new_secret};
use crate::state::AppState;

// The holder's side: looking at an invite, and joining with it.
pub use super::invite_join::{join, preview};

/// How long an invite lasts unless the Game Master chooses shorter (US4
/// scenario 5): seven days.
pub const DEFAULT_EXPIRY_HOURS: i64 = 7 * 24;

/// Where an invite's button leads: `/join/discord/<token>`, whole when the
/// instance's public address is known.
pub fn link_for(origin: Option<&str>, token: &str) -> String {
    match origin.map(str::trim).filter(|o| !o.is_empty()) {
        Some(origin) => format!("{}/join/discord/{token}", origin.trim_end_matches('/')),
        None => format!("/join/discord/{token}"),
    }
}

fn public_origin() -> Option<String> {
    crate::settings::registry::read_env("THUNDERFORGE_PUBLIC_URL")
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

/// Why an invite was not sent: told in the app by code, in Discord by
/// reason.
#[derive(Debug)]
enum NotSent {
    NotGameMaster,
    NotRegistered,
    InvalidExpiry,
    InvalidId,
    NotInServer,
    RoleNotAllowed,
    NotOpenCharacter,
    AlreadyMember,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for NotSent {
    fn from(e: sqlx::Error) -> Self {
        NotSent::Database(e)
    }
}

impl NotSent {
    fn code(&self) -> &'static str {
        match self {
            NotSent::NotGameMaster => "NOT_GAME_MASTER",
            NotSent::NotRegistered => "NOT_REGISTERED",
            NotSent::InvalidExpiry => "INVALID_EXPIRY",
            NotSent::InvalidId => "INVALID_DISCORD_ID",
            NotSent::NotInServer => "NOT_IN_SERVER",
            NotSent::RoleNotAllowed => "ROLE_NOT_ALLOWED",
            NotSent::NotOpenCharacter => "NOT_OPEN_CHARACTER",
            NotSent::AlreadyMember => "ALREADY_MEMBER",
            NotSent::Database(_) => "DATABASE",
        }
    }

    fn message(&self) -> &'static str {
        match self {
            NotSent::NotGameMaster => "Only the world's Game Master can do that.",
            NotSent::NotRegistered => {
                "Register this world in a Discord server first, on its Connections page."
            }
            NotSent::InvalidExpiry => "An invite lasts between one hour and seven days.",
            NotSent::InvalidId => "That is not a Discord id.",
            NotSent::NotInServer => "That person is not a member of the world's Discord server.",
            NotSent::RoleNotAllowed => "Their roles in the server do not let them join this world.",
            NotSent::NotOpenCharacter => {
                "Only a player character open for claiming can be offered."
            }
            NotSent::AlreadyMember => "They are already in this world.",
            NotSent::Database(_) => "Failed to reach the database",
        }
    }

    fn graphql(self) -> Error {
        match self {
            NotSent::Database(e) => db(e),
            other => refusal(other.code(), other.message()),
        }
    }

    fn discord(self) -> Refusal {
        let reason = match &self {
            NotSent::NotGameMaster => RefusalReason::NotGameMaster,
            NotSent::NotRegistered => RefusalReason::ChannelNotBound,
            NotSent::NotInServer => RefusalReason::NotMember,
            NotSent::RoleNotAllowed => RefusalReason::RoleNotAllowed,
            NotSent::InvalidExpiry
            | NotSent::InvalidId
            | NotSent::NotOpenCharacter
            | NotSent::AlreadyMember => RefusalReason::Invalid,
            NotSent::Database(_) => RefusalReason::Unavailable,
        };
        match self {
            NotSent::Database(e) => Refusal::Failed(e),
            NotSent::RoleNotAllowed | NotSent::NotGameMaster => Refusal::Refused(reason),
            other => Refusal::Said(reason, other.message().to_owned()),
        }
    }
}

pub(super) fn db(e: impl std::fmt::Display) -> Error {
    tracing::warn!(error = %e, "Discord invites: database");
    Error::new("Failed to reach the database")
}

/// An invite to store.
pub(super) struct NewInvite<'a> {
    pub world_id: Uuid,
    pub member: &'a str,
    pub offered_actor: Option<Uuid>,
    pub role: Grant,
    pub via_role_id: Option<&'a str>,
    pub by: Option<Uuid>,
    pub hours: i64,
}

/// An invite stored: its id and its link, the only time the token is known.
pub(super) struct Created {
    pub id: Uuid,
    pub link: String,
}

/// Store an invite, keeping only its token's hash.
pub(super) async fn create(
    conn: &mut PgConnection,
    invite: &NewInvite<'_>,
) -> Result<Created, sqlx::Error> {
    let token = new_secret();
    let id = Uuid::now_v7();
    let expires_at = Utc::now() + Duration::hours(invite.hours);
    sqlx::query!(
        "INSERT INTO discord_invites (id, world_id, discord_user_id, token_hash, offered_actor_id,
             role, expires_at, via_role_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        id,
        invite.world_id,
        invite.member,
        hash_secret(&token),
        invite.offered_actor,
        invite.role.as_stored(),
        expires_at,
        invite.via_role_id,
        invite.by,
    )
    .execute(&mut *conn)
    .await?;
    Ok(Created {
        id,
        link: link_for(public_origin().as_deref(), &token),
    })
}

/// The open character `actor` of `world_id`, by name: a player character
/// marked available and claimed by nobody.
pub(super) async fn open_character(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT a.label FROM world_actors a
         WHERE a.id = $1 AND a.world_id = $2 AND a.is_npc = false
           AND a.available_for_claim = true
           AND NOT EXISTS (SELECT 1 FROM world_actor_claims c WHERE c.actor_id = a.id)",
        actor,
        world_id
    )
    .fetch_optional(conn)
    .await
}

/// Whether the Discord account `member` is linked to someone in the world.
async fn linked_member_in_world(
    conn: &mut PgConnection,
    world_id: Uuid,
    member: &str,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT EXISTS (
             SELECT 1 FROM discord_links l
             WHERE l.discord_user_id = $2
               AND (EXISTS (SELECT 1 FROM world_members m
                            WHERE m.world_id = $1 AND m.user_id = l.user_id)
                    OR EXISTS (SELECT 1 FROM worlds w
                               WHERE w.id = $1 AND w.created_by = l.user_id)))",
        world_id,
        member
    )
    .fetch_one(conn)
    .await?
    .unwrap_or(false))
}

/// Decide an invite and, when it may go, store it and queue its direct
/// message. On the caller's one connection.
async fn send_on(conn: &mut PgConnection, s: &Sending<'_>) -> Result<(Uuid, String), NotSent> {
    if !is_dm_of_world_on(conn, s.by, s.is_admin, s.world_id).await {
        return Err(NotSent::NotGameMaster);
    }
    let Some(registration) = super::registration::registration_of(conn, s.world_id).await? else {
        return Err(NotSent::NotRegistered);
    };
    let hours = s.expires_in_hours.unwrap_or(DEFAULT_EXPIRY_HOURS);
    if !(1..=DEFAULT_EXPIRY_HOURS).contains(&hours) {
        return Err(NotSent::InvalidExpiry);
    }
    if !is_discord_id(s.member) {
        return Err(NotSent::InvalidId);
    }
    let companion = super::companion::read(conn).await?;
    let guild = companion.guild(&registration.guild_id);
    let limits = limits_of(conn, s.world_id).await?;
    let admission = match s.member_roles {
        // From Discord: the interaction named them, so they are in the
        // server, holding these roles.
        Some(roles) => admit(&limits, roles, false),
        // From the app: as the companion last reported the server.
        None => {
            let Some(member) = guild.and_then(|g| g.member(s.member)) else {
                return Err(NotSent::NotInServer);
            };
            admit(&standing(limits, guild), &member.role_ids, false)
        }
    };
    let (grants, via_role_id) = match admission {
        Admission::NotAllowed => return Err(NotSent::RoleNotAllowed),
        Admission::Open => (Grant::Player, None),
        Admission::Through { role_id, grants } => (grants, Some(role_id)),
    };
    let role = if s.trusted {
        Grant::TrustedPlayer
    } else {
        grants
    };
    let offered_name = match s.offered_actor {
        Some(actor) => Some(
            open_character(conn, s.world_id, actor)
                .await?
                .ok_or(NotSent::NotOpenCharacter)?,
        ),
        None => None,
    };
    if linked_member_in_world(conn, s.world_id, s.member).await? {
        return Err(NotSent::AlreadyMember);
    }

    let created = create(
        conn,
        &NewInvite {
            world_id: s.world_id,
            member: s.member,
            offered_actor: s.offered_actor,
            role,
            via_role_id: via_role_id.as_deref(),
            by: Some(s.by),
            hours,
        },
    )
    .await?;

    let names = sqlx::query!(
        "SELECT w.name AS world, u.username AS game_master
         FROM worlds w, users u WHERE w.id = $1 AND u.id = $2",
        s.world_id,
        s.by
    )
    .fetch_one(&mut *conn)
    .await?;
    let offering = offered_name
        .map(|n| format!(", offering you the character {n}"))
        .unwrap_or_default();
    let content = format!(
        "{} invites you to the world {} on ThunderForge, as {}{offering}. The button is yours alone: it works once, for {}.",
        names.game_master,
        names.world,
        role.words(),
        if hours == DEFAULT_EXPIRY_HOURS {
            "seven days".to_owned()
        } else if hours == 1 {
            "one hour".to_owned()
        } else {
            format!("{hours} hours")
        }
    );
    queue_direct_message(
        conn,
        s.world_id,
        created.id,
        s.member,
        &PostText::new(content).with_link(created.link.clone()),
    )
    .await?;
    Ok((created.id, created.link))
}

/// Queue a direct message to `recipient` (research D13); wakes the
/// companion.
async fn queue_direct_message(
    conn: &mut PgConnection,
    world_id: Uuid,
    invite_id: Uuid,
    recipient: &str,
    text: &PostText,
) -> Result<i64, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text, recipient_discord_user_id)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id",
        world_id,
        format!("invite:{invite_id}"),
        PostKind::Invite.as_str(),
        text.to_json(),
        recipient,
    )
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query!("SELECT pg_notify($1, $2)", channels::POSTS, id.to_string())
        .execute(&mut *conn)
        .await?;
    Ok(id)
}

/// The invites of `world_id` (`only`: that one).
async fn listed(
    conn: &mut PgConnection,
    world_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<DiscordInviteSent>, sqlx::Error> {
    let registration = super::registration::registration_of(conn, world_id).await?;
    let companion = super::companion::read(conn).await?;
    let guild = registration
        .as_ref()
        .and_then(|r| companion.guild(&r.guild_id));
    let rows = sqlx::query!(
        r#"SELECT i.id, i.discord_user_id, i.offered_actor_id, a.label AS "offered_actor_name?",
                  i.role, i.state, i.expires_at, i.created_at, u.username AS "used_by?",
                  i.used_by AS used_by_user_id, i.via_role_id, i.role_lost_at, i.role_loss,
                  EXISTS (SELECT 1 FROM world_members m
                          WHERE m.world_id = i.world_id AND m.user_id = i.used_by)
                      AS "still_member!"
           FROM discord_invites i
           LEFT JOIN world_actors a ON a.id = i.offered_actor_id
           LEFT JOIN users u ON u.id = i.used_by
           WHERE i.world_id = $1 AND ($2::uuid IS NULL OR i.id = $2)
           ORDER BY i.created_at DESC, i.id DESC"#,
        world_id,
        only
    )
    .fetch_all(&mut *conn)
    .await?;
    let now = Utc::now();
    Ok(rows
        .into_iter()
        .map(|r| DiscordInviteSent {
            member_name: guild
                .and_then(|g| g.member(&r.discord_user_id))
                .map(|m| m.name.clone())
                .filter(|n| !n.is_empty()),
            state: if matches!(r.state.as_str(), "sent" | "undeliverable") && r.expires_at <= now {
                "expired".to_owned()
            } else {
                r.state
            },
            id: r.id,
            discord_user_id: r.discord_user_id,
            offered_actor_id: r.offered_actor_id,
            offered_actor_name: r.offered_actor_name,
            role: Grant::parse(&r.role).unwrap_or(Grant::Player),
            expires_at: r.expires_at,
            created_at: r.created_at,
            used_by: r.used_by,
            used_by_user_id: r.used_by_user_id,
            via_role_id: r.via_role_id,
            role_lost_at: r.role_lost_at,
            role_loss: r.role_loss,
            still_member: r.still_member,
        })
        .collect())
}

/// `sendDiscordInvite`.
#[allow(clippy::too_many_arguments)]
pub async fn send_invite(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    member: &str,
    offered_actor: Option<Uuid>,
    trusted: bool,
    expires_in_hours: Option<i64>,
) -> GraphQLResult<DiscordInviteResult> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let (id, link) = send_on(
        &mut conn,
        &Sending {
            world_id,
            by: user_id,
            is_admin,
            member,
            member_roles: None,
            offered_actor,
            trusted,
            expires_in_hours,
        },
    )
    .await
    .map_err(NotSent::graphql)?;
    let invite = listed(&mut conn, world_id, Some(id))
        .await
        .map_err(db)?
        .pop()
        .ok_or_else(|| Error::new("The invite was not stored"))?;
    Ok(DiscordInviteResult { invite, link })
}

/// The world of an invite, for its Game Master.
async fn world_of_invite_for_gm(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    invite_id: Uuid,
) -> GraphQLResult<Uuid> {
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM discord_invites WHERE id = $1",
        invite_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .ok_or_else(|| refusal("INVITE_UNKNOWN", "There is no such invite."))?;
    if !is_dm_of_world_on(conn, user_id, is_admin, world_id).await {
        return Err(refusal(
            "NOT_GAME_MASTER",
            "Only the world's Game Master can do that.",
        ));
    }
    Ok(world_id)
}

/// `revokeDiscordInvite`: whether there was an unused invite to withdraw.
pub async fn revoke_invite(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    invite_id: Uuid,
) -> GraphQLResult<bool> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    world_of_invite_for_gm(&mut conn, user_id, is_admin, invite_id).await?;
    let done = sqlx::query!(
        "UPDATE discord_invites SET state = 'revoked'
         WHERE id = $1 AND state IN ('sent', 'undeliverable')",
        invite_id
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    Ok(done == 1)
}

/// `discordInvites`.
pub async fn invites_sent(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Vec<DiscordInviteSent>> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(refusal(
            "NOT_GAME_MASTER",
            "Only the world's Game Master can do that.",
        ));
    }
    listed(&mut conn, world_id, None).await.map_err(db)
}

/// `discordGuildMembers`: by name; with role limits, only those a limit
/// lets in.
pub async fn guild_members(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    search: Option<&str>,
) -> GraphQLResult<Vec<DiscordGuildMember>> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let guild_id = game_master_of_registered(&mut conn, user_id, is_admin, world_id).await?;
    let companion = super::companion::read(&mut conn).await.map_err(db)?;
    let Some(guild) = companion.guild(&guild_id) else {
        return Ok(Vec::new());
    };
    let limits = standing(
        limits_of(&mut conn, world_id).await.map_err(db)?,
        Some(guild),
    );
    let in_world: Vec<String> = sqlx::query_scalar!(
        "SELECT l.discord_user_id FROM discord_links l
         WHERE EXISTS (SELECT 1 FROM world_members m WHERE m.world_id = $1 AND m.user_id = l.user_id)
            OR EXISTS (SELECT 1 FROM worlds w WHERE w.id = $1 AND w.created_by = l.user_id)",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db)?;
    let search = search
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let mut members: Vec<DiscordGuildMember> = guild
        .members
        .iter()
        .filter(|m| admit(&limits, &m.role_ids, false) != Admission::NotAllowed)
        .filter(|m| {
            search
                .as_deref()
                .is_none_or(|s| m.name.to_lowercase().contains(s))
        })
        .map(|m| DiscordGuildMember {
            discord_user_id: m.id.clone(),
            display_name: if m.name.is_empty() {
                m.id.clone()
            } else {
                m.name.clone()
            },
            in_world: in_world.contains(&m.id),
        })
        .collect();
    members.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.discord_user_id.cmp(&b.discord_user_id))
    });
    Ok(members)
}

async fn is_admin(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", user_id)
            .fetch_optional(conn)
            .await?
            .unwrap_or(false),
    )
}

/// The `invite` request (`/thunderforge invite @member [character]
/// [trusted]`), in the world's channel, by its Game Master.
pub async fn invite_request(
    conn: &mut PgConnection,
    request: &Request,
    body: &InviteBody,
) -> Result<Outcome, Refusal> {
    let Some(channel_id) = request.channel_id.as_deref() else {
        return Err(Refusal::Refused(RefusalReason::ChannelNotBound));
    };
    let world_id = world_of_channel(conn, channel_id)
        .await?
        .ok_or(Refusal::Refused(RefusalReason::ChannelNotBound))?;
    let user_id = super::identity::resolve(conn, &request.discord_user_id).await?;
    let admin = is_admin(conn, user_id).await?;
    if !is_dm_of_world_on(conn, user_id, admin, world_id).await {
        return Err(Refusal::Refused(RefusalReason::NotGameMaster));
    }
    let offered_actor = match body
        .character
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        Some(name) => Some(
            sqlx::query_scalar!(
                "SELECT a.id FROM world_actors a
                 WHERE a.world_id = $1 AND lower(a.label) = lower($2) AND a.is_npc = false
                   AND a.available_for_claim = true
                   AND NOT EXISTS (SELECT 1 FROM world_actor_claims c WHERE c.actor_id = a.id)
                 ORDER BY a.id LIMIT 1",
                world_id,
                name
            )
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| {
                Refusal::Said(
                    RefusalReason::Invalid,
                    format!("No character named {name} is open for claiming in this world."),
                )
            })?,
        ),
        None => None,
    };
    let (_, link) = send_on(
        conn,
        &Sending {
            world_id,
            by: user_id,
            is_admin: admin,
            member: &body.member_discord_user_id,
            member_roles: Some(&body.member_role_ids),
            offered_actor,
            trusted: body.trusted,
            expires_in_hours: None,
        },
    )
    .await
    .map_err(NotSent::discord)?;
    Ok(Outcome::done(
        format!(
            "Invite sent to <@{}> by direct message. If it does not arrive, pass on this link, which works once: <{link}>",
            body.member_discord_user_id
        ),
        true,
    ))
}

/// The `dm_undeliverable` request: the companion could not deliver an
/// invite's direct message. Only for the member it was for; the invite stays
/// usable, and the Game Master sees it was not delivered.
pub async fn undeliverable_request(
    conn: &mut PgConnection,
    request: &Request,
    body: &DmUndeliverableBody,
) -> Result<Outcome, Refusal> {
    let post = sqlx::query!(
        "SELECT happening_key, recipient_discord_user_id FROM discord_posts
         WHERE id = $1 AND kind = 'invite'",
        body.post_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(Refusal::Refused(RefusalReason::Invalid))?;
    if post.recipient_discord_user_id.as_deref() != Some(request.discord_user_id.as_str()) {
        return Err(Refusal::Refused(RefusalReason::Invalid));
    }
    let invite_id = post
        .happening_key
        .strip_prefix("invite:")
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or(Refusal::Refused(RefusalReason::Invalid))?;
    sqlx::query!(
        "UPDATE discord_invites SET state = 'undeliverable' WHERE id = $1 AND state = 'sent'",
        invite_id
    )
    .execute(&mut *conn)
    .await?;
    Ok(Outcome::done(
        "The Game Master is told the invite did not arrive.",
        true,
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
