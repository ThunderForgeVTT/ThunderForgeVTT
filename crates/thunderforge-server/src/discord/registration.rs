//! Registering a world in a Discord server (spec 123 US2, FR-030 to
//! FR-034).
//!
//! One function per act, shared by every path that asks for it: the world's
//! Connections page and the Game Master's assistant (GraphQL) and Discord
//! (`registration_requests`). Each takes one connection and holds no other
//! (spec 109: a second checkout while holding one deadlocks a busy pool).
//!
//! # Who may register, and where
//!
//! The world's Game Master, with a linked Discord account that is a member of
//! the server (FR-031). Asked in Discord, the interaction itself came from a
//! member of that server ([`Membership::Interaction`]). Asked from the app,
//! the server cannot ask Discord (it holds no bot token), so it goes by what
//! the companion reports: the linked accounts among each server's members
//! ([`Membership::Companion`], research D2). Knowing a server's id is never
//! enough.
//!
//! One world in at most one server; a server may host several worlds, each
//! in a channel no other world uses (FR-030). The server's administrators may
//! close registrations; worlds already registered stay (FR-032).
//!
//! # Unregistering
//!
//! By the world's Game Master or the server's administrators; at once; the
//! channel is told, and the world's post choices, role-loss choice and role
//! limits are kept in `discord_world_memory` for a later registration in the
//! same server, dropped for another (FR-032). Who unregistered it and when is
//! kept there too, for the Connections page (US2 scenario 7).

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Connection as _, PgConnection};
use thunderforge_discord_protocol::state::is_discord_id;
use thunderforge_discord_protocol::{PostChoices, PostKind, PostText, RefusalReason};
use uuid::Uuid;

use super::companion;
use super::posts::{queue_notice_to_channel, queue_post};
use crate::auth::world_membership::is_dm_of_world_on;
use crate::world_events::{EVENT_CODE_DISCORD_REGISTRATION_CHANGED, record_world_event_pg};

/// How membership of the server is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    /// Asked in Discord, in that server: the interaction proves it.
    Interaction,
    /// Asked from the app: the companion's report of the server's linked
    /// members says.
    Companion,
}

/// Why registering or unregistering was refused, in words a person can act
/// on. Each has a fixed code for GraphQL and a fixed reason for Discord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    NotGameMaster,
    NotLinked,
    InvalidId,
    CompanionOffline,
    /// The companion is not in that server: install it there first.
    NotInstalled,
    /// The Game Master's linked Discord account is not a member.
    NotInServer,
    UnknownChannel,
    RegistrationsClosed,
    /// Registered in another server, named.
    WorldElsewhere {
        server: String,
    },
    ChannelTaken,
    ChannelNotBound,
    NotRegistered,
    NotServerAdministrator,
    /// Asked in Discord by name: none of their worlds has it.
    NoSuchWorld,
    /// Asked in Discord by name: more than one of their worlds has it.
    Ambiguous,
}

impl Refused {
    /// The GraphQL error code.
    pub fn code(&self) -> &'static str {
        match self {
            Refused::NotGameMaster => "NOT_GAME_MASTER",
            Refused::NotLinked => "NOT_LINKED",
            Refused::InvalidId => "INVALID_DISCORD_ID",
            Refused::CompanionOffline => "COMPANION_OFFLINE",
            Refused::NotInstalled => "NOT_INSTALLED",
            Refused::NotInServer => "NOT_IN_SERVER",
            Refused::UnknownChannel => "UNKNOWN_CHANNEL",
            Refused::RegistrationsClosed => "REGISTRATIONS_CLOSED",
            Refused::WorldElsewhere { .. } => "WORLD_ELSEWHERE",
            Refused::ChannelTaken => "CHANNEL_TAKEN",
            Refused::ChannelNotBound => "CHANNEL_NOT_BOUND",
            Refused::NotRegistered => "NOT_REGISTERED",
            Refused::NotServerAdministrator => "NOT_SERVER_ADMINISTRATOR",
            Refused::NoSuchWorld => "NO_SUCH_WORLD",
            Refused::Ambiguous => "AMBIGUOUS_WORLD",
        }
    }

    /// The fixed reason a Discord reply carries.
    pub fn reason(&self) -> RefusalReason {
        match self {
            Refused::NotGameMaster | Refused::NoSuchWorld | Refused::Ambiguous => {
                RefusalReason::NotGameMaster
            }
            Refused::NotLinked => RefusalReason::NotLinked,
            Refused::InvalidId | Refused::UnknownChannel => RefusalReason::Invalid,
            Refused::CompanionOffline | Refused::NotInstalled => RefusalReason::Unavailable,
            Refused::NotInServer => RefusalReason::NotMember,
            Refused::RegistrationsClosed => RefusalReason::RegistrationsClosed,
            Refused::WorldElsewhere { .. } => RefusalReason::WorldElsewhere,
            Refused::ChannelTaken => RefusalReason::ChannelTaken,
            Refused::ChannelNotBound | Refused::NotRegistered => RefusalReason::ChannelNotBound,
            Refused::NotServerAdministrator => RefusalReason::NotServerAdministrator,
        }
    }

    /// What the person is told.
    pub fn message(&self) -> String {
        match self {
            Refused::NotGameMaster => "Only the world's Game Master can do that.".to_owned(),
            Refused::NotLinked => {
                "Link your Discord account on your account's Connections page first.".to_owned()
            }
            Refused::InvalidId => "That is not a Discord id.".to_owned(),
            Refused::CompanionOffline => {
                "The Discord companion is offline. Try again once it is back.".to_owned()
            }
            Refused::NotInstalled => {
                "The companion is not in that Discord server yet: invite it there first.".to_owned()
            }
            Refused::NotInServer => {
                "Your linked Discord account is not a member of that server.".to_owned()
            }
            Refused::UnknownChannel => {
                "The companion cannot see that channel in that server.".to_owned()
            }
            Refused::RegistrationsClosed => {
                "That server's administrators have closed registrations.".to_owned()
            }
            Refused::WorldElsewhere { server } => format!(
                "This world is registered in the Discord server {server}. Unregister it there first."
            ),
            Refused::ChannelTaken => "That channel already speaks for another world.".to_owned(),
            Refused::ChannelNotBound => "No ThunderForge world uses this channel.".to_owned(),
            Refused::NotRegistered => "That world is not registered in a Discord server.".to_owned(),
            Refused::NotServerAdministrator => {
                "Only someone who can manage this Discord server can do that.".to_owned()
            }
            Refused::NoSuchWorld => "You run no world by that name.".to_owned(),
            Refused::Ambiguous => {
                "More than one of your worlds has that name: rename one, or register from the world's Connections page.".to_owned()
            }
        }
    }
}

/// Why an act did not happen.
#[derive(Debug)]
pub enum Failure {
    Refused(Refused),
    Database(sqlx::Error),
}

impl From<Refused> for Failure {
    fn from(r: Refused) -> Self {
        Failure::Refused(r)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        Failure::Database(e)
    }
}

/// A world's registration, as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Registration {
    pub world_id: Uuid,
    pub guild_id: String,
    pub channel_id: String,
    pub registered_by: Option<Uuid>,
    pub registered_at: DateTime<Utc>,
    pub state: String,
    pub broken_reason: Option<String>,
    pub post_choices: Value,
    pub role_loss: String,
}

/// What a world's memory says of its last unregistering.
#[derive(Debug, Clone, PartialEq)]
pub struct Unregistration {
    pub guild_id: String,
    pub at: DateTime<Utc>,
    pub by_server_administrator: bool,
}

pub async fn registration_of(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Option<Registration>, sqlx::Error> {
    sqlx::query_as!(
        Registration,
        "SELECT world_id, guild_id, channel_id, registered_by, registered_at, state,
                broken_reason, post_choices, role_loss
         FROM discord_registrations WHERE world_id = $1",
        world_id
    )
    .fetch_optional(conn)
    .await
}

pub async fn last_unregistered(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> Result<Option<Unregistration>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT guild_id, unregistered_at, unregistered_by FROM discord_world_memory
         WHERE world_id = $1",
        world_id
    )
    .fetch_optional(conn)
    .await?;
    Ok(row.and_then(|r| {
        Some(Unregistration {
            guild_id: r.guild_id,
            at: r.unregistered_at?,
            by_server_administrator: r.unregistered_by.as_deref() == Some("server_administrator"),
        })
    }))
}

/// The Discord account `user_id` linked, if any.
pub async fn linked_account(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT discord_user_id FROM discord_links WHERE user_id = $1",
        user_id
    )
    .fetch_optional(conn)
    .await
}

/// Whether the server takes new registrations (open unless its
/// administrators closed it).
pub async fn registrations_open(
    conn: &mut PgConnection,
    guild_id: &str,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT registrations_open FROM discord_server_settings WHERE guild_id = $1",
        guild_id
    )
    .fetch_optional(conn)
    .await?
    .unwrap_or(true))
}

/// The world that `channel_id` speaks for, if any.
pub async fn world_of_channel(
    conn: &mut PgConnection,
    channel_id: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT world_id FROM discord_registrations WHERE channel_id = $1",
        channel_id
    )
    .fetch_optional(conn)
    .await
}

async fn name_of_world(conn: &mut PgConnection, world_id: Uuid) -> Result<String, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
            .fetch_optional(conn)
            .await?
            .unwrap_or_default(),
    )
}

async fn name_of_user(conn: &mut PgConnection, user_id: Uuid) -> Result<String, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", user_id)
            .fetch_optional(conn)
            .await?
            .unwrap_or_default(),
    )
}

/// A registration asked for.
#[derive(Debug, Clone)]
pub struct Registering<'a> {
    pub user_id: Uuid,
    pub is_admin: bool,
    pub world_id: Uuid,
    pub guild_id: &'a str,
    pub channel_id: &'a str,
    pub membership: Membership,
}

/// Register a world (or move it to another channel of the same server). The
/// registration as it now stands.
pub async fn register(
    conn: &mut PgConnection,
    asked: &Registering<'_>,
) -> Result<Registration, Failure> {
    let companion = companion::read(conn).await?;
    register_seen(conn, asked, &companion, Utc::now()).await
}

/// [`register`], going by `companion` as read at `now`.
pub async fn register_seen(
    conn: &mut PgConnection,
    asked: &Registering<'_>,
    companion: &companion::CompanionState,
    now: DateTime<Utc>,
) -> Result<Registration, Failure> {
    let (guild_id, channel_id, world_id) = (asked.guild_id, asked.channel_id, asked.world_id);
    if !is_discord_id(guild_id) || !is_discord_id(channel_id) {
        return Err(Refused::InvalidId.into());
    }
    if !is_dm_of_world_on(conn, asked.user_id, asked.is_admin, world_id).await {
        return Err(Refused::NotGameMaster.into());
    }
    let linked = linked_account(conn, asked.user_id)
        .await?
        .ok_or(Refused::NotLinked)?;

    if asked.membership == Membership::Companion {
        if !companion.connected_at(now) {
            return Err(Refused::CompanionOffline.into());
        }
        let guild = companion.guild(guild_id).ok_or(Refused::NotInstalled)?;
        if !guild.has_member(&linked) {
            return Err(Refused::NotInServer.into());
        }
        if guild.channel(channel_id).is_none() {
            return Err(Refused::UnknownChannel.into());
        }
    }

    let existing = registration_of(conn, world_id).await?;
    if let Some(existing) = &existing {
        if existing.guild_id != guild_id {
            let server = companion
                .guild(&existing.guild_id)
                .map(|g| g.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| existing.guild_id.clone());
            return Err(Refused::WorldElsewhere { server }.into());
        }
        if existing.channel_id == channel_id {
            return Ok(existing.clone());
        }
    } else if !registrations_open(conn, guild_id).await? {
        return Err(Refused::RegistrationsClosed.into());
    }
    let taken = sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM discord_registrations WHERE channel_id = $1 AND world_id <> $2)",
        channel_id,
        world_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(false);
    if taken {
        return Err(Refused::ChannelTaken.into());
    }

    let world_name = name_of_world(conn, world_id).await?;
    let gm_name = name_of_user(conn, asked.user_id).await?;
    let mut tx = conn.begin().await?;
    let written = if existing.is_some() {
        sqlx::query!(
            "UPDATE discord_registrations SET channel_id = $2 WHERE world_id = $1",
            world_id,
            channel_id
        )
        .execute(&mut *tx)
        .await
    } else {
        insert_restoring_memory(&mut tx, world_id, guild_id, channel_id, asked.user_id).await
    };
    match written {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(Refused::ChannelTaken.into());
        }
        Err(e) => return Err(e.into()),
    }
    let text = PostText::new(format!(
        "This channel now speaks for the ThunderForge world **{world_name}**, run by {gm_name}. \
         Everyone who can read this channel sees what ThunderForge posts here."
    ));
    queue_post(
        &mut tx,
        world_id,
        &format!("registered:{world_id}:{}", Uuid::now_v7()),
        PostKind::Notice,
        &text,
    )
    .await?;
    tx.commit().await?;

    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_DISCORD_REGISTRATION_CHANGED,
        Some(json!({ "state": "registered" })),
        asked.user_id,
    )
    .await;
    super::telemetry::registration("registered");
    Ok(registration_of(conn, world_id)
        .await?
        .ok_or(Refused::NotRegistered)?)
}

/// A new registration, taking back what the world chose in this server
/// before (FR-032); what it chose in another server is dropped.
async fn insert_restoring_memory(
    conn: &mut PgConnection,
    world_id: Uuid,
    guild_id: &str,
    channel_id: &str,
    user_id: Uuid,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let memory = sqlx::query!(
        "DELETE FROM discord_world_memory WHERE world_id = $1
         RETURNING guild_id, post_choices, role_limits, role_loss",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .filter(|m| m.guild_id == guild_id);
    let (choices, role_loss) = match &memory {
        Some(m) => (
            PostChoices::from_json(&m.post_choices).to_json(),
            m.role_loss.clone(),
        ),
        None => (PostChoices::default().to_json(), "tell".to_owned()),
    };
    let inserted = sqlx::query!(
        "INSERT INTO discord_registrations
             (world_id, guild_id, channel_id, registered_by, registered_at, post_choices, role_loss)
         VALUES ($1, $2, $3, $4, now(), $5, $6)",
        world_id,
        guild_id,
        channel_id,
        user_id,
        choices,
        role_loss,
    )
    .execute(&mut *conn)
    .await?;
    if let Some(memory) = memory {
        sqlx::query!(
            "INSERT INTO discord_role_limits (world_id, role_id, grants, self_join)
             SELECT $1, l.role_id, l.grants, coalesce(l.self_join, false)
             FROM jsonb_to_recordset($2) AS l(role_id text, grants text, self_join boolean)
             WHERE l.grants IN ('Player', 'TrustedPlayer')
             ON CONFLICT DO NOTHING",
            world_id,
            memory.role_limits,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(inserted)
}

/// Who is unregistering a world.
#[derive(Debug, Clone)]
pub enum Unregisterer {
    /// The world's Game Master (on the Connections page, through their
    /// assistant, or in Discord).
    GameMaster { user_id: Uuid, is_admin: bool },
    /// An administrator of the server the world is registered in, in
    /// Discord. `acting_as` is their linked account, if they have one.
    ServerAdministrator {
        guild_id: String,
        acting_as: Option<Uuid>,
    },
}

/// What was unregistered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unregistered {
    pub world_name: String,
    pub channel_id: String,
}

/// Unregister a world, at once (FR-032).
pub async fn unregister(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: &Unregisterer,
) -> Result<Unregistered, Failure> {
    let registration = registration_of(conn, world_id)
        .await?
        .ok_or(Refused::NotRegistered)?;
    let actor = match by {
        Unregisterer::GameMaster { user_id, is_admin } => {
            if !is_dm_of_world_on(conn, *user_id, *is_admin, world_id).await {
                return Err(Refused::NotGameMaster.into());
            }
            *user_id
        }
        Unregisterer::ServerAdministrator {
            guild_id,
            acting_as,
        } => {
            if *guild_id != registration.guild_id {
                return Err(Refused::NotRegistered.into());
            }
            // The event names who asked when they are linked; otherwise the
            // Game Master who registered it (the record needs a person).
            match acting_as.or(registration.registered_by) {
                Some(user) => user,
                None => {
                    sqlx::query_scalar!("SELECT created_by FROM worlds WHERE id = $1", world_id)
                        .fetch_one(&mut *conn)
                        .await?
                }
            }
        }
    };
    let by_admin = matches!(by, Unregisterer::ServerAdministrator { .. });
    let world_name = name_of_world(conn, world_id).await?;

    let mut tx = conn.begin().await?;
    sqlx::query!(
        "INSERT INTO discord_world_memory
             (world_id, guild_id, post_choices, role_limits, role_loss, unregistered_at, unregistered_by)
         SELECT r.world_id, r.guild_id, r.post_choices,
                coalesce((SELECT jsonb_agg(jsonb_build_object(
                              'role_id', l.role_id, 'grants', l.grants, 'self_join', l.self_join))
                          FROM discord_role_limits l WHERE l.world_id = r.world_id), '[]'::jsonb),
                r.role_loss, now(), $2
         FROM discord_registrations r WHERE r.world_id = $1
         ON CONFLICT (world_id) DO UPDATE
         SET guild_id = EXCLUDED.guild_id, post_choices = EXCLUDED.post_choices,
             role_limits = EXCLUDED.role_limits, role_loss = EXCLUDED.role_loss,
             unregistered_at = EXCLUDED.unregistered_at,
             unregistered_by = EXCLUDED.unregistered_by",
        world_id,
        if by_admin { "server_administrator" } else { "game_master" },
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM discord_role_limits WHERE world_id = $1",
        world_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM discord_registrations WHERE world_id = $1",
        world_id
    )
    .execute(&mut *tx)
    .await?;
    let said = if by_admin {
        format!(
            "This channel no longer speaks for the ThunderForge world **{world_name}**: this server's administrators unregistered it."
        )
    } else {
        format!(
            "This channel no longer speaks for the ThunderForge world **{world_name}**: its Game Master unregistered it."
        )
    };
    queue_notice_to_channel(
        &mut tx,
        world_id,
        &format!("unregistered:{world_id}:{}", Uuid::now_v7()),
        &registration.channel_id,
        &PostText::new(said),
    )
    .await?;
    tx.commit().await?;

    let _ = record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_DISCORD_REGISTRATION_CHANGED,
        Some(json!({ "state": "unregistered" })),
        actor,
    )
    .await;
    super::telemetry::registration("unregistered");
    Ok(Unregistered {
        world_name,
        channel_id: registration.channel_id,
    })
}

/// A world registered in a server, as its administrators see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub world_id: Uuid,
    pub world_name: String,
    pub channel_id: String,
    pub game_master: String,
}

/// The worlds registered in `guild_id`, by name.
pub async fn list_worlds(
    conn: &mut PgConnection,
    guild_id: &str,
) -> Result<Vec<Listed>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT r.world_id, w.name, r.channel_id, coalesce(u.username, '') AS \"game_master!\"
         FROM discord_registrations r
         JOIN worlds w ON w.id = r.world_id
         LEFT JOIN users u ON u.id = r.registered_by
         WHERE r.guild_id = $1
         ORDER BY lower(w.name), r.world_id",
        guild_id
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Listed {
            world_id: r.world_id,
            world_name: r.name,
            channel_id: r.channel_id,
            game_master: r.game_master,
        })
        .collect())
}

/// Open or close a server's registrations (its administrators, FR-032).
/// Worlds already registered stay either way.
pub async fn set_registrations_open(
    conn: &mut PgConnection,
    guild_id: &str,
    open: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO discord_server_settings (guild_id, registrations_open, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (guild_id) DO UPDATE SET registrations_open = $2, updated_at = now()",
        guild_id,
        open
    )
    .execute(conn)
    .await?;
    Ok(())
}
