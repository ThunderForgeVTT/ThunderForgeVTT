//! Spec 123's GraphQL so far (`contracts/companion.md` section 3): a
//! person's own Discord link (US6), the companion's state for the operator
//! (US1), and a world's Discord registration for its Game Master and their
//! assistant (US2).
//!
//! Every field refuses with `FEATURE_OFF` while `feature.discord_companion`
//! is off, so no Discord option appears anywhere (FR-001). The work is in
//! plain functions taking the state, so tests reach it without a schema;
//! each reads the settings before it takes its one connection (spec 109).

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use thunderforge_discord_protocol::PostChoices;
use thunderforge_discord_protocol::state::{install_url, is_discord_id};
use uuid::Uuid;

use super::companion::{self, CompanionState};
use super::link;
use super::registration::{
    self, Failure, Membership, Refused, Registering, Registration, Unregisterer,
};
use crate::auth::world_membership::is_dm_of_world_on;
use crate::graphql::helpers::{admin_user, app_state, authenticated_user};
use crate::image_generation::admission::refusal;
use crate::mcp::directive::mcp;
use crate::settings::features::DISCORD_COMPANION;
use crate::state::AppState;

fn db(e: impl std::fmt::Display) -> Error {
    tracing::warn!(error = %e, "Discord: database");
    Error::new("Failed to reach the database")
}

fn refused(r: &Refused) -> Error {
    refusal(r.code(), r.message())
}

fn failed(f: Failure) -> Error {
    match f {
        Failure::Refused(r) => refused(&r),
        Failure::Database(e) => db(e),
    }
}

/// Refuse while the feature is off (FR-001).
pub async fn require_enabled(state: &AppState) -> GraphQLResult<()> {
    if crate::settings::flag_on(state, DISCORD_COMPANION)
        .await
        .map_err(Error::new)?
    {
        Ok(())
    } else {
        Err(refusal(
            "FEATURE_OFF",
            "Discord is switched off on this server.",
        ))
    }
}

/// The Discord application's client id, which is also its application id.
async fn application_id(state: &AppState) -> Option<String> {
    crate::settings::resolver::resolve_all(state)
        .await
        .ok()?
        .value("discord.client_id")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

// ---------------------------------------------------------------- types --

/// A person's linked Discord account.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordLink {
    pub discord_user_id: String,
    pub display_name: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordServerSummary {
    pub id: String,
    pub name: String,
}

/// An error the companion reported, by fixed reason, never a credential.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordCompanionError {
    /// `companion`, or the id of the server it happened in.
    pub scope: String,
    pub reason: String,
}

/// The companion, as the operator sees it (US1, FR-004).
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordCompanionStatus {
    /// Seen within the last 45 seconds.
    pub connected: bool,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// Its last heartbeat, when it is not connected.
    pub offline_since: Option<DateTime<Utc>>,
    pub application_name: Option<String>,
    pub server_count: i32,
    pub servers: Vec<DiscordServerSummary>,
    pub errors: Vec<DiscordCompanionError>,
    /// Discord's install screen for the application (any server), once the
    /// client id is set.
    pub install_url: Option<String>,
    /// Whether members can link Discord: the client id and secret are set.
    pub link_configured: bool,
}

/// Which happenings the world's channel hears.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordPostChoices {
    pub rolls: bool,
    pub sessions: bool,
    pub recaps: bool,
    pub joins: bool,
}

impl From<PostChoices> for DiscordPostChoices {
    fn from(c: PostChoices) -> Self {
        Self {
            rolls: c.rolls,
            sessions: c.sessions,
            recaps: c.recaps,
            joins: c.joins,
        }
    }
}

/// A world's registration in a Discord server.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordRegistration {
    pub guild_id: String,
    /// As the companion last saw it.
    pub server_name: Option<String>,
    pub channel_id: String,
    pub channel_name: Option<String>,
    pub registered_at: DateTime<Utc>,
    /// The Game Master who registered it.
    pub registered_by: Option<String>,
    /// Its channel, server or posting permission was lost (FR-034).
    pub broken: bool,
    pub broken_reason: Option<String>,
    pub post_choices: DiscordPostChoices,
    /// `tell`, `remove` or `nothing` (FR-038).
    pub role_loss: String,
}

/// The world's last unregistering, until it is registered again.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordUnregistration {
    pub guild_id: String,
    pub at: DateTime<Utc>,
    /// By the server's administrators, not the world's Game Master.
    pub by_server_administrator: bool,
}

#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordChannel {
    pub id: String,
    pub name: String,
    /// Another world already speaks in it.
    pub taken: bool,
}

/// One Discord server, as far as registering this world in it goes.
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct DiscordServer {
    pub guild_id: String,
    /// The companion is in it.
    pub installed: bool,
    pub name: Option<String>,
    /// The text channels the companion can see there.
    pub channels: Vec<DiscordChannel>,
    /// The Game Master's linked Discord account is a member.
    pub you_are_member: bool,
    /// Its administrators have not closed registrations.
    pub registrations_open: bool,
    /// Discord's install screen for this server, once the client id is set.
    pub install_url: Option<String>,
}

/// A world's Discord connection, for its Game Master (US3).
#[derive(SimpleObject, Clone, Debug, PartialEq)]
pub struct WorldDiscordConnection {
    pub world_id: Uuid,
    pub companion_connected: bool,
    pub companion_offline_since: Option<DateTime<Utc>>,
    /// The Game Master has linked a Discord account.
    pub linked: bool,
    pub registration: Option<DiscordRegistration>,
    pub last_unregistered: Option<DiscordUnregistration>,
    /// The server asked about, or the one the world is registered in.
    pub server: Option<DiscordServer>,
}

// ------------------------------------------------------------- the work --

/// `myDiscordLink`.
pub async fn my_link(state: &AppState, user_id: Uuid) -> GraphQLResult<Option<DiscordLink>> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    sqlx::query_as!(
        DiscordLink,
        "SELECT discord_user_id, display_name, linked_at FROM discord_links WHERE user_id = $1",
        user_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)
}

/// `unlinkDiscord`: whether there was a link.
pub async fn unlink(state: &AppState, user_id: Uuid) -> GraphQLResult<bool> {
    require_enabled(state).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    link::unlink(&mut conn, user_id).await.map_err(db)
}

/// What the state row says, at `now`, for the admin card.
pub fn status_of(
    companion: &CompanionState,
    now: DateTime<Utc>,
    application_id: Option<&str>,
    link_configured: bool,
) -> DiscordCompanionStatus {
    DiscordCompanionStatus {
        connected: companion.connected_at(now),
        last_seen_at: companion.last_seen_at,
        offline_since: companion.offline_since(now),
        application_name: companion.application_name.clone(),
        server_count: i32::try_from(companion.guilds.len()).unwrap_or(i32::MAX),
        servers: companion
            .guilds
            .iter()
            .map(|g| DiscordServerSummary {
                id: g.id.clone(),
                name: g.name.clone(),
            })
            .collect(),
        errors: companion
            .errors
            .iter()
            .map(|(scope, reason)| DiscordCompanionError {
                scope: scope.clone(),
                reason: reason.clone(),
            })
            .collect(),
        install_url: application_id.map(|id| install_url(id, None)),
        link_configured,
    }
}

/// `discordCompanion` (the caller is an administrator).
pub async fn companion_status(state: &AppState) -> GraphQLResult<DiscordCompanionStatus> {
    require_enabled(state).await?;
    let application_id = application_id(state).await;
    let link_configured = link::DiscordClient::from_settings(state).await.is_some();
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let companion = companion::read(&mut conn).await.map_err(db)?;
    Ok(status_of(
        &companion,
        Utc::now(),
        application_id.as_deref(),
        link_configured,
    ))
}

/// `worldDiscordConnection`: the Game Master's view (US3). `guild_id`: a
/// server to check before registering.
pub async fn world_connection(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    guild_id: Option<&str>,
) -> GraphQLResult<WorldDiscordConnection> {
    require_enabled(state).await?;
    if guild_id.is_some_and(|g| !is_discord_id(g)) {
        return Err(refused(&Refused::InvalidId));
    }
    let application_id = application_id(state).await;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(refused(&Refused::NotGameMaster));
    }
    connection_on(
        &mut conn,
        user_id,
        world_id,
        guild_id,
        application_id.as_deref(),
    )
    .await
    .map_err(db)
}

async fn connection_on(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    world_id: Uuid,
    guild_id: Option<&str>,
    application_id: Option<&str>,
) -> Result<WorldDiscordConnection, sqlx::Error> {
    let now = Utc::now();
    let companion = companion::read(conn).await?;
    let linked = registration::linked_account(conn, user_id).await?;
    let current = registration::registration_of(conn, world_id).await?;
    let last_unregistered = match current {
        Some(_) => None,
        None => registration::last_unregistered(conn, world_id)
            .await?
            .map(|u| DiscordUnregistration {
                guild_id: u.guild_id,
                at: u.at,
                by_server_administrator: u.by_server_administrator,
            }),
    };
    let asked = guild_id
        .map(str::to_owned)
        .or_else(|| current.as_ref().map(|r| r.guild_id.clone()));
    let server = match asked {
        Some(guild_id) => {
            let taken: Vec<String> = sqlx::query_scalar!(
                "SELECT channel_id FROM discord_registrations WHERE guild_id = $1 AND world_id <> $2",
                guild_id,
                world_id
            )
            .fetch_all(&mut *conn)
            .await?;
            let open = registration::registrations_open(conn, &guild_id).await?;
            let seen = companion.guild(&guild_id);
            Some(DiscordServer {
                installed: seen.is_some(),
                name: seen.map(|g| g.name.clone()).filter(|n| !n.is_empty()),
                channels: seen
                    .map(|g| {
                        g.channels
                            .iter()
                            .map(|c| DiscordChannel {
                                id: c.id.clone(),
                                name: c.name.clone(),
                                taken: taken.contains(&c.id),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                you_are_member: match (seen, &linked) {
                    (Some(g), Some(account)) => g.has_member(account),
                    _ => false,
                },
                registrations_open: open,
                install_url: application_id.map(|id| install_url(id, Some(&guild_id))),
                guild_id,
            })
        }
        None => None,
    };
    Ok(WorldDiscordConnection {
        world_id,
        companion_connected: companion.connected_at(now),
        companion_offline_since: companion.offline_since(now),
        linked: linked.is_some(),
        registration: current.map(|r| view_of(r, &companion)),
        last_unregistered,
        server,
    })
}

fn view_of(r: Registration, companion: &CompanionState) -> DiscordRegistration {
    let seen = companion.guild(&r.guild_id);
    DiscordRegistration {
        server_name: seen.map(|g| g.name.clone()).filter(|n| !n.is_empty()),
        channel_name: seen
            .and_then(|g| g.channel(&r.channel_id))
            .map(|c| c.name.clone()),
        registered_by: None,
        broken: r.state == "broken",
        broken_reason: r.broken_reason,
        post_choices: PostChoices::from_json(&r.post_choices).into(),
        role_loss: r.role_loss,
        registered_at: r.registered_at,
        channel_id: r.channel_id,
        guild_id: r.guild_id,
    }
}

async fn with_registered_by(
    conn: &mut sqlx::PgConnection,
    mut view: WorldDiscordConnection,
) -> Result<WorldDiscordConnection, sqlx::Error> {
    if let Some(registration) = &mut view.registration {
        registration.registered_by = sqlx::query_scalar!(
            "SELECT u.username FROM discord_registrations r JOIN users u ON u.id = r.registered_by
             WHERE r.world_id = $1",
            view.world_id
        )
        .fetch_optional(&mut *conn)
        .await?;
    }
    Ok(view)
}

/// `registerDiscordServer` (US2, from the app or an assistant).
pub async fn register(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    guild_id: &str,
    channel_id: &str,
) -> GraphQLResult<WorldDiscordConnection> {
    require_enabled(state).await?;
    let application_id = application_id(state).await;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    registration::register(
        &mut conn,
        &Registering {
            user_id,
            is_admin,
            world_id,
            guild_id,
            channel_id,
            membership: Membership::Companion,
        },
    )
    .await
    .map_err(failed)?;
    let view = connection_on(
        &mut conn,
        user_id,
        world_id,
        None,
        application_id.as_deref(),
    )
    .await
    .map_err(db)?;
    with_registered_by(&mut conn, view).await.map_err(db)
}

/// `unregisterDiscordServer` (US2 scenario 9).
pub async fn unregister(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<WorldDiscordConnection> {
    require_enabled(state).await?;
    let application_id = application_id(state).await;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    registration::unregister(
        &mut conn,
        world_id,
        &Unregisterer::GameMaster { user_id, is_admin },
    )
    .await
    .map_err(failed)?;
    connection_on(
        &mut conn,
        user_id,
        world_id,
        None,
        application_id.as_deref(),
    )
    .await
    .map_err(db)
}

// ------------------------------------------------------------ resolvers --

#[derive(Default)]
pub struct DiscordQuery;

#[Object]
impl DiscordQuery {
    /// The signed-in person's linked Discord account, if any.
    async fn my_discord_link(&self, ctx: &Context<'_>) -> GraphQLResult<Option<DiscordLink>> {
        let user = authenticated_user(ctx)?;
        my_link(app_state(ctx)?, user.user_id).await
    }

    /// The Discord companion's state: administrators only.
    async fn discord_companion(&self, ctx: &Context<'_>) -> GraphQLResult<DiscordCompanionStatus> {
        admin_user(ctx)?;
        companion_status(app_state(ctx)?).await
    }

    /// A world's Discord connection, for its Game Master: whether the
    /// companion is online, the world's registration (server, channel, state,
    /// post choices), when it was last unregistered, and, for `guildId` (a
    /// Discord server id) or the registered server, whether the companion is
    /// in it, its channels and whether the Game Master's linked Discord
    /// account is a member.
    #[graphql(directive = mcp::apply("connections:read".to_owned(), None))]
    async fn world_discord_connection(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        guild_id: Option<String>,
    ) -> GraphQLResult<WorldDiscordConnection> {
        let user = authenticated_user(ctx)?;
        world_connection(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            guild_id.as_deref(),
        )
        .await
    }
}

#[derive(Default)]
pub struct DiscordMutation;

#[Object]
impl DiscordMutation {
    /// Remove the signed-in person's Discord link. Whether there was one.
    async fn unlink_discord(&self, ctx: &Context<'_>) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        unlink(app_state(ctx)?, user.user_id).await
    }

    /// Register a world in a Discord server, in one of its channels (Game
    /// Master only). The companion must be in the server and the Game
    /// Master's linked Discord account a member of it. Everyone who can read
    /// the channel sees what is posted there. A world already registered in
    /// this server moves to the channel; in another server, it is refused.
    #[graphql(directive = mcp::apply("connections:write".to_owned(), None))]
    async fn register_discord_server(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        guild_id: String,
        channel_id: String,
    ) -> GraphQLResult<WorldDiscordConnection> {
        let user = authenticated_user(ctx)?;
        register(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            world_id,
            guild_id.trim(),
            channel_id.trim(),
        )
        .await
    }

    /// Unregister a world from its Discord server (Game Master only). The
    /// channel is told; the world's post choices and role limits are kept
    /// for a later registration in the same server.
    #[graphql(directive = mcp::apply("connections:write".to_owned(), None))]
    async fn unregister_discord_server(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldDiscordConnection> {
        let user = authenticated_user(ctx)?;
        unregister(app_state(ctx)?, user.user_id, user.is_admin, world_id).await
    }
}
