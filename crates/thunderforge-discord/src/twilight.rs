//! [`DiscordGateway`] against Discord, with twilight (research D10).
//!
//! One shard (one companion serves well under 2,500 servers), intents
//! GUILDS and GUILD_MEMBERS (privileged: the operator switches on Server
//! Members in the Developer Portal). Errors leave here as fixed reasons, never
//! a token or a message.

use std::str::FromStr as _;

use tokio::sync::Mutex;
use twilight_gateway::{
    CloseFrame, Event, EventTypeFlags, Intents, Shard, ShardId, StreamExt as _,
};
use twilight_http::Client;
use twilight_http::error::ErrorType;
use twilight_model::application::command::CommandType;
use twilight_model::application::interaction::application_command::{
    CommandDataOption, CommandOptionValue,
};
use twilight_model::application::interaction::{InteractionData, InteractionType};
use twilight_model::channel::message::component::{ActionRow, Button, ButtonStyle, Component};
use twilight_model::channel::message::{AllowedMentions, MessageFlags};
use twilight_model::gateway::payload::incoming::GuildCreate;
use twilight_model::guild::Permissions;
use twilight_model::http::interaction::{
    InteractionResponse, InteractionResponseData, InteractionResponseType,
};
use twilight_model::id::Id;
use twilight_model::id::marker::ApplicationMarker;
use twilight_util::builder::command::{
    BooleanBuilder, CommandBuilder, RoleBuilder, StringBuilder, SubCommandBuilder, UserBuilder,
};

use crate::gateway::{
    Channel, CommandOption, CommandSpec, DiscordGateway, GatewayError, GatewayEvent, GatewayResult,
    Guild, Interaction, Member, OptionKind, OptionSpec, OptionValue, OutgoingMessage, Reply, Role,
};

/// A channel the companion posts in: a text or announcement channel.
fn text_channel(channel: &twilight_model::channel::Channel) -> Option<Channel> {
    use twilight_model::channel::ChannelType;
    matches!(
        channel.kind,
        ChannelType::GuildText | ChannelType::GuildAnnouncement
    )
    .then(|| Channel {
        id: channel.id.to_string(),
        name: channel.name.clone().unwrap_or_default(),
    })
}

fn member_of(member: &twilight_model::guild::Member) -> Member {
    Member {
        user_id: member.user.id.to_string(),
        display_name: member.nick.clone().unwrap_or(member.user.name.clone()),
        role_ids: member.roles.iter().map(ToString::to_string).collect(),
    }
}

fn role_of(role: &twilight_model::guild::Role) -> Role {
    Role {
        id: role.id.to_string(),
        name: role.name.clone(),
    }
}

pub struct TwilightGateway {
    http: Client,
    application_id: Id<ApplicationMarker>,
    shard: Mutex<Shard>,
}

impl TwilightGateway {
    pub fn new(token: String, application_id: Id<ApplicationMarker>) -> Self {
        let intents = Intents::GUILDS | Intents::GUILD_MEMBERS;
        Self {
            http: Client::new(token.clone()),
            application_id,
            shard: Mutex::new(Shard::new(ShardId::ONE, token, intents)),
        }
    }

    /// Close the connection to Discord cleanly: send the close, then read
    /// until Discord has closed it (at most `within`).
    pub async fn close(&self, within: std::time::Duration) {
        let mut shard = self.shard.lock().await;
        shard.close(CloseFrame::NORMAL);
        let _ = tokio::time::timeout(within, async {
            while let Some(item) = shard.next_event(EventTypeFlags::empty()).await {
                if matches!(item, Ok(Event::GatewayClose(_))) {
                    break;
                }
            }
        })
        .await;
    }

    async fn application_name(&self) -> Option<String> {
        let response = self.http.current_user_application().await.ok()?;
        Some(response.model().await.ok()?.name)
    }
}

/// A fixed reason for an HTTP failure.
fn http_error(e: twilight_http::Error) -> GatewayError {
    let reason = match e.kind() {
        ErrorType::Response { status, .. } => match status.get() {
            401 => "credentials_refused",
            403 => "missing_permissions",
            404 => "not_found",
            429 => "rate_limited",
            _ => "discord_error",
        },
        _ => "discord_unreachable",
    };
    GatewayError::new(reason, e)
}

fn id<T>(text: &str) -> GatewayResult<Id<T>> {
    Id::from_str(text).map_err(|e| GatewayError::new("invalid_id", e))
}

fn option_value(value: &CommandOptionValue) -> Option<OptionValue> {
    Some(match value {
        CommandOptionValue::String(s) => OptionValue::String(s.clone()),
        CommandOptionValue::Boolean(b) => OptionValue::Boolean(*b),
        CommandOptionValue::Integer(i) => OptionValue::Integer(*i),
        CommandOptionValue::User(u) => OptionValue::User(u.to_string()),
        CommandOptionValue::Role(r) => OptionValue::Role(r.to_string()),
        CommandOptionValue::SubCommand(options) | CommandOptionValue::SubCommandGroup(options) => {
            OptionValue::SubCommand(options_of(options))
        }
        _ => return None,
    })
}

fn options_of(options: &[CommandDataOption]) -> Vec<CommandOption> {
    options
        .iter()
        .filter_map(|o| {
            Some(CommandOption {
                name: o.name.clone(),
                value: option_value(&o.value)?,
            })
        })
        .collect()
}

/// Our view of an interaction; `None` for anything but a slash command.
fn interaction(i: twilight_model::application::interaction::Interaction) -> Option<Interaction> {
    if i.kind != InteractionType::ApplicationCommand {
        return None;
    }
    let Some(InteractionData::ApplicationCommand(data)) = &i.data else {
        return None;
    };
    let user_id = i
        .member
        .as_ref()
        .and_then(|m| m.user.as_ref())
        .or(i.user.as_ref())?
        .id
        .to_string();
    let manage_server = i
        .member
        .as_ref()
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.contains(Permissions::MANAGE_GUILD));
    Some(Interaction {
        id: i.id.to_string(),
        token: i.token.clone(),
        command: data.name.clone(),
        options: options_of(&data.options),
        guild_id: i.guild_id.map(|g| g.to_string()),
        channel_id: i.channel.as_ref().map(|c| c.id.to_string()),
        user_id,
        manage_server,
        member_role_ids: i
            .member
            .as_ref()
            .map(|m| m.roles.iter().map(ToString::to_string).collect())
            .unwrap_or_default(),
    })
}

fn option(spec: &OptionSpec) -> twilight_model::application::command::CommandOption {
    match &spec.kind {
        OptionKind::String => StringBuilder::new(spec.name, spec.description)
            .required(spec.required)
            .choices(spec.choices.iter().map(|c| (*c, *c)))
            .build(),
        OptionKind::Boolean => BooleanBuilder::new(spec.name, spec.description)
            .required(spec.required)
            .build(),
        OptionKind::User => UserBuilder::new(spec.name, spec.description)
            .required(spec.required)
            .build(),
        OptionKind::Role => RoleBuilder::new(spec.name, spec.description)
            .required(spec.required)
            .build(),
        OptionKind::SubCommand(options) => options
            .iter()
            .fold(
                SubCommandBuilder::new(spec.name, spec.description),
                |b, o| b.option(option(o)),
            )
            .build(),
    }
}

/// A channel made or changed: updated when it is a text channel, removed
/// when it no longer is.
fn channel_event(channel: &twilight_model::channel::Channel) -> Option<GatewayEvent> {
    let guild_id = channel.guild_id?.to_string();
    Some(match text_channel(channel) {
        Some(channel) => GatewayEvent::ChannelUpdated { guild_id, channel },
        None => GatewayEvent::ChannelRemoved {
            guild_id,
            channel_id: channel.id.to_string(),
        },
    })
}

fn message_components(message: &OutgoingMessage) -> Vec<Component> {
    message
        .button
        .iter()
        .map(|b| {
            Component::ActionRow(ActionRow {
                id: None,
                components: vec![Component::Button(Button {
                    custom_id: None,
                    disabled: false,
                    emoji: None,
                    id: None,
                    label: Some(b.label.clone()),
                    sku_id: None,
                    style: ButtonStyle::Link,
                    url: Some(b.url.clone()),
                })],
            })
        })
        .collect()
}

impl DiscordGateway for TwilightGateway {
    async fn next_event(&self) -> Option<GatewayEvent> {
        let wanted = EventTypeFlags::READY
            | EventTypeFlags::GUILD_CREATE
            | EventTypeFlags::GUILD_DELETE
            | EventTypeFlags::INTERACTION_CREATE
            | EventTypeFlags::MEMBER_ADD
            | EventTypeFlags::MEMBER_UPDATE
            | EventTypeFlags::MEMBER_REMOVE
            | EventTypeFlags::CHANNEL_CREATE
            | EventTypeFlags::CHANNEL_UPDATE
            | EventTypeFlags::CHANNEL_DELETE
            | EventTypeFlags::ROLE_CREATE
            | EventTypeFlags::ROLE_UPDATE
            | EventTypeFlags::ROLE_DELETE;
        loop {
            let item = self.shard.lock().await.next_event(wanted).await?;
            let event = match item {
                Ok(event) => event,
                Err(e) => {
                    tracing::warn!(error = %e, "a message from Discord could not be read");
                    continue;
                }
            };
            let mapped = match event {
                Event::Ready(ready) => Some(GatewayEvent::Ready {
                    application_name: self.application_name().await,
                    guild_ids: ready.guilds.iter().map(|g| g.id.to_string()).collect(),
                }),
                Event::GuildCreate(created) => match *created {
                    GuildCreate::Available(guild) => Some(GatewayEvent::GuildAvailable(Guild {
                        id: guild.id.to_string(),
                        channels: guild.channels.iter().filter_map(text_channel).collect(),
                        roles: guild.roles.iter().map(role_of).collect(),
                        name: guild.name,
                    })),
                    GuildCreate::Unavailable(_) => None,
                },
                // `unavailable` set: an outage, not a removal.
                Event::GuildDelete(deleted) if deleted.unavailable != Some(true) => {
                    Some(GatewayEvent::GuildRemoved {
                        guild_id: deleted.id.to_string(),
                    })
                }
                Event::InteractionCreate(created) => {
                    interaction(created.0).map(GatewayEvent::Interaction)
                }
                Event::MemberUpdate(update) => Some(GatewayEvent::MemberUpdated {
                    guild_id: update.guild_id.to_string(),
                    member: Member {
                        user_id: update.user.id.to_string(),
                        display_name: update.nick.clone().unwrap_or(update.user.name.clone()),
                        role_ids: update.roles.iter().map(ToString::to_string).collect(),
                    },
                }),
                Event::MemberAdd(added) => Some(GatewayEvent::MemberUpdated {
                    guild_id: added.guild_id.to_string(),
                    member: member_of(&added.member),
                }),
                Event::ChannelCreate(created) => channel_event(&created.0),
                Event::ChannelUpdate(updated) => channel_event(&updated.0),
                Event::ChannelDelete(deleted) => {
                    deleted
                        .0
                        .guild_id
                        .map(|guild| GatewayEvent::ChannelRemoved {
                            guild_id: guild.to_string(),
                            channel_id: deleted.0.id.to_string(),
                        })
                }
                Event::MemberRemove(removed) => Some(GatewayEvent::MemberRemoved {
                    guild_id: removed.guild_id.to_string(),
                    user_id: removed.user.id.to_string(),
                }),
                Event::RoleCreate(created) => Some(GatewayEvent::RoleUpdated {
                    guild_id: created.guild_id.to_string(),
                    role: role_of(&created.role),
                }),
                Event::RoleUpdate(updated) => Some(GatewayEvent::RoleUpdated {
                    guild_id: updated.guild_id.to_string(),
                    role: role_of(&updated.role),
                }),
                Event::RoleDelete(deleted) => Some(GatewayEvent::RoleRemoved {
                    guild_id: deleted.guild_id.to_string(),
                    role_id: deleted.role_id.to_string(),
                }),
                // 4004: the token was refused; 4013/4014: the intents were.
                Event::GatewayClose(Some(frame)) => match frame.code {
                    4004 => Some(GatewayEvent::Refused {
                        reason: "credentials_refused",
                    }),
                    4013 | 4014 => Some(GatewayEvent::Refused {
                        reason: "intents_refused",
                    }),
                    _ => None,
                },
                _ => None,
            };
            if let Some(event) = mapped {
                return Some(event);
            }
        }
    }

    async fn register_commands(
        &self,
        guild_id: &str,
        commands: &[CommandSpec],
    ) -> GatewayResult<()> {
        let built: Vec<_> = commands
            .iter()
            .map(|c| {
                c.options
                    .iter()
                    .fold(
                        CommandBuilder::new(c.name, c.description, CommandType::ChatInput),
                        |b, o| b.option(option(o)),
                    )
                    .build()
            })
            .collect();
        self.http
            .interaction(self.application_id)
            .set_guild_commands(id(guild_id)?, &built)
            .await
            .map_err(http_error)?;
        Ok(())
    }

    async fn acknowledge(&self, interaction: &Interaction, ephemeral: bool) -> GatewayResult<()> {
        let response = InteractionResponse {
            kind: InteractionResponseType::DeferredChannelMessageWithSource,
            data: Some(InteractionResponseData {
                flags: ephemeral.then_some(MessageFlags::EPHEMERAL),
                ..InteractionResponseData::default()
            }),
        };
        self.http
            .interaction(self.application_id)
            .create_response(id(&interaction.id)?, &interaction.token, &response)
            .await
            .map_err(http_error)?;
        Ok(())
    }

    /// Acknowledged privately: a private reply fills that in; a public one
    /// replaces it with a message everyone sees.
    async fn reply(&self, interaction: &Interaction, reply: &Reply) -> GatewayResult<()> {
        let client = self.http.interaction(self.application_id);
        if reply.ephemeral {
            client
                .update_response(&interaction.token)
                .content(Some(&reply.text))
                .await
                .map_err(http_error)?;
        } else {
            client
                .delete_response(&interaction.token)
                .await
                .map_err(http_error)?;
            client
                .create_followup(&interaction.token)
                .content(&reply.text)
                // Spec 123: text the app relays (names, roll labels, recaps)
                // never pings anyone, `@everyone` included.
                .allowed_mentions(Some(&AllowedMentions::default()))
                .await
                .map_err(http_error)?;
        }
        Ok(())
    }

    async fn send_dm(&self, user_id: &str, message: &OutgoingMessage) -> GatewayResult<String> {
        let channel = self
            .http
            .create_private_channel(id(user_id)?)
            .await
            .map_err(http_error)?
            .model()
            .await
            .map_err(|e| GatewayError::new("discord_error", e))?;
        self.post(&channel.id.to_string(), message).await
    }

    async fn post(&self, channel_id: &str, message: &OutgoingMessage) -> GatewayResult<String> {
        let components = message_components(message);
        let sent = self
            .http
            .create_message(id(channel_id)?)
            .content(&message.text)
            .components(&components)
            // Spec 123: what the app posts never pings anyone.
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await
            .map_err(http_error)?
            .model()
            .await
            .map_err(|e| GatewayError::new("discord_error", e))?;
        Ok(sent.id.to_string())
    }

    async fn guild_members(&self, guild_id: &str) -> GatewayResult<Vec<Member>> {
        const PAGE: u16 = 1000;
        let guild = id(guild_id)?;
        let mut members = Vec::new();
        let mut after = None;
        loop {
            let mut request = self.http.guild_members(guild).limit(PAGE);
            if let Some(after) = after {
                request = request.after(after);
            }
            let page = request
                .await
                .map_err(http_error)?
                .models()
                .await
                .map_err(|e| GatewayError::new("discord_error", e))?;
            let full = page.len() == usize::from(PAGE);
            after = page.last().map(|m| m.user.id);
            members.extend(page.iter().map(member_of));
            if !full {
                return Ok(members);
            }
        }
    }
}
