//! The registration commands asked in Discord (spec 123 US2,
//! `contracts/companion.md` section 1): `register`, `unregister`,
//! `list_worlds`, `open_registrations`, `close_registrations`.
//!
//! Each acts for the person who linked the asking Discord account (except the
//! server administrators' own commands, which need Discord's Manage Server
//! permission at the moment of asking and nothing here), through the same
//! functions the app uses ([`super::registration`]), on one connection.

use sqlx::PgConnection;
use thunderforge_discord_protocol::{
    Outcome, RefusalReason, RegisterBody, ServerAdminBody, UnregisterBody,
};
use uuid::Uuid;

use super::Refusal;
use super::identity;
use super::registration::{
    self, Failure, Membership, Refused, Registering, Unregisterer, list_worlds,
    set_registrations_open, world_of_channel,
};
use super::requests::Request;
use crate::auth::world_membership::is_dm_of_world_on;

impl From<Failure> for Refusal {
    fn from(f: Failure) -> Self {
        match f {
            Failure::Database(e) => Refusal::Failed(e),
            Failure::Refused(r) => Refusal::Said(r.reason(), r.message()),
        }
    }
}

fn place(request: &Request) -> Result<(&str, &str), Refusal> {
    match (request.guild_id.as_deref(), request.channel_id.as_deref()) {
        (Some(guild), Some(channel)) => Ok((guild, channel)),
        // A command outside a server (a direct message) has nowhere to act.
        _ => Err(Refusal::Refused(RefusalReason::ChannelNotBound)),
    }
}

async fn is_admin(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", user_id)
            .fetch_optional(conn)
            .await?
            .unwrap_or(false),
    )
}

/// The world named `name` that `user_id` runs (case does not matter).
async fn world_they_run(
    conn: &mut PgConnection,
    user_id: Uuid,
    admin: bool,
    name: &str,
) -> Result<Uuid, Refusal> {
    // Their own worlds by that name; the Game Master check below decides.
    let named = sqlx::query_scalar!(
        "SELECT w.id FROM worlds w
         WHERE lower(w.name) = lower($1)
           AND (w.created_by = $2
                OR EXISTS (SELECT 1 FROM world_members m WHERE m.world_id = w.id AND m.user_id = $2))
         ORDER BY w.id",
        name.trim(),
        user_id
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut theirs = Vec::new();
    for world in named {
        if is_dm_of_world_on(conn, user_id, admin, world).await {
            theirs.push(world);
        }
    }
    match theirs.as_slice() {
        [one] => Ok(*one),
        [] => Err(Failure::from(Refused::NoSuchWorld).into()),
        _ => Err(Failure::from(Refused::Ambiguous).into()),
    }
}

/// `/thunderforge register <world>`, in the channel to use.
pub async fn register(
    conn: &mut PgConnection,
    request: &Request,
    body: &RegisterBody,
) -> Result<Outcome, Refusal> {
    let (guild_id, channel_id) = place(request)?;
    let user_id = identity::resolve(conn, &request.discord_user_id).await?;
    let admin = is_admin(conn, user_id).await?;
    let world_id = world_they_run(conn, user_id, admin, &body.world).await?;
    registration::register(
        conn,
        &Registering {
            user_id,
            is_admin: admin,
            world_id,
            guild_id,
            channel_id,
            membership: Membership::Interaction,
        },
    )
    .await?;
    Ok(Outcome::done(
        format!(
            "{} is registered in this channel. Everyone who can read this channel sees what ThunderForge posts here.",
            body.world.trim()
        ),
        true,
    ))
}

/// `/thunderforge unregister [world]`: the world's Game Master, or a server
/// administrator for any world registered in this server.
pub async fn unregister(
    conn: &mut PgConnection,
    request: &Request,
    body: &UnregisterBody,
) -> Result<Outcome, Refusal> {
    let (guild_id, channel_id) = place(request)?;
    let world_id = match &body.world {
        None => world_of_channel(conn, channel_id)
            .await?
            .ok_or(Refusal::Refused(RefusalReason::ChannelNotBound))?,
        Some(name) => sqlx::query_scalar!(
            "SELECT r.world_id FROM discord_registrations r JOIN worlds w ON w.id = r.world_id
             WHERE r.guild_id = $1 AND lower(w.name) = lower($2)
             ORDER BY r.world_id LIMIT 1",
            guild_id,
            name.trim()
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(Refusal::Refused(RefusalReason::ChannelNotBound))?,
    };
    let linked = identity::linked_user(conn, &request.discord_user_id).await?;
    let as_game_master = match linked {
        Some(user) => {
            let admin = is_admin(conn, user).await?;
            is_dm_of_world_on(conn, user, admin, world_id)
                .await
                .then_some((user, admin))
        }
        None => None,
    };
    let by = match (as_game_master, body.manage_server) {
        (Some((user_id, is_admin)), _) => Unregisterer::GameMaster { user_id, is_admin },
        (None, true) => Unregisterer::ServerAdministrator {
            guild_id: guild_id.to_owned(),
            acting_as: linked,
        },
        (None, false) if linked.is_none() => return Err(RefusalReason::NotLinked.into()),
        (None, false) => return Err(RefusalReason::NotGameMaster.into()),
    };
    let done = registration::unregister(conn, world_id, &by).await?;
    Ok(Outcome::done(
        format!(
            "{} is no longer registered here. Its choices are kept if it is registered in this server again.",
            done.world_name
        ),
        true,
    ))
}

fn require_manage_server(body: &ServerAdminBody) -> Result<(), Refusal> {
    if body.manage_server {
        Ok(())
    } else {
        Err(RefusalReason::NotServerAdministrator.into())
    }
}

/// `/thunderforge worlds`: each registered world's name, channel and Game
/// Master, for the server's administrators.
pub async fn worlds(
    conn: &mut PgConnection,
    request: &Request,
    body: &ServerAdminBody,
) -> Result<Outcome, Refusal> {
    require_manage_server(body)?;
    let (guild_id, _) = place(request)?;
    let listed = list_worlds(conn, guild_id).await?;
    let open = registration::registrations_open(conn, guild_id).await?;
    let mut text = if listed.is_empty() {
        "No ThunderForge world is registered in this server.".to_owned()
    } else {
        let lines: Vec<String> = listed
            .iter()
            .map(|w| {
                let gm = if w.game_master.is_empty() {
                    "no Game Master on record".to_owned()
                } else {
                    format!("Game Master {}", w.game_master)
                };
                format!("• {} in <#{}>, {gm}", w.world_name, w.channel_id)
            })
            .collect();
        format!("Worlds registered here:\n{}", lines.join("\n"))
    };
    text.push_str(if open {
        "\nRegistrations are open."
    } else {
        "\nRegistrations are closed."
    });
    Ok(Outcome::done(text, true))
}

/// `/thunderforge registrations open|close`.
pub async fn set_open(
    conn: &mut PgConnection,
    request: &Request,
    body: &ServerAdminBody,
    open: bool,
) -> Result<Outcome, Refusal> {
    require_manage_server(body)?;
    let (guild_id, _) = place(request)?;
    set_registrations_open(conn, guild_id, open).await?;
    Ok(Outcome::done(
        if open {
            "Registrations are open: members may register their worlds here."
        } else {
            "Registrations are closed: no new world may be registered here. Worlds already registered stay."
        },
        true,
    ))
}
