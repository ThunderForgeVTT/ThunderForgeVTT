//! The companion's Discord side, as a trait (spec 123 T012).
//!
//! Everything the companion does in Discord goes through [`DiscordGateway`]:
//! [`crate::twilight`] does it against Discord, [`crate::fake`] records it for
//! tests, so no test needs Discord or a network. The types here are the
//! companion's own, not twilight's: Discord ids are strings, as they are in
//! the database.

use std::future::Future;

/// A slash command someone used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interaction {
    /// Discord's interaction id: a retry carries the same one (FR-012).
    pub id: String,
    /// What a reply is made with. Valid for 15 minutes; never stored.
    pub token: String,
    /// The command's name (`thunderforge`, `roll`, `check`).
    pub command: String,
    pub options: Vec<CommandOption>,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub user_id: String,
    /// Whether they hold Manage Server in this server at this moment.
    pub manage_server: bool,
    /// Their roles in this server at this moment.
    pub member_role_ids: Vec<String>,
}

impl Interaction {
    /// The option named `name`, if given.
    pub fn option(&self, name: &str) -> Option<&OptionValue> {
        self.options
            .iter()
            .find(|o| o.name == name)
            .map(|o| &o.value)
    }
}

/// One argument of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOption {
    pub name: String,
    pub value: OptionValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionValue {
    String(String),
    Boolean(bool),
    Integer(i64),
    /// A member, by id.
    User(String),
    /// A role, by id.
    Role(String),
    /// A subcommand and its own options (`/thunderforge register …`).
    SubCommand(Vec<CommandOption>),
}

/// What to answer an interaction with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    /// Seen only by the person who asked.
    pub ephemeral: bool,
}

/// A button that opens a link (the invite's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkButton {
    pub label: String,
    pub url: String,
}

/// A message the companion sends: to a channel, or privately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    pub text: String,
    pub button: Option<LinkButton>,
}

impl OutgoingMessage {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            button: None,
        }
    }
}

/// A Discord server the companion is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    pub id: String,
    pub name: String,
    /// Its text channels the companion can see.
    pub channels: Vec<Channel>,
    /// Its roles (US5: role limits name them).
    pub roles: Vec<Role>,
}

/// A role in a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    pub id: String,
    pub name: String,
}

/// A text channel in a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub name: String,
}

/// A member of a Discord server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub user_id: String,
    pub display_name: String,
    pub role_ids: Vec<String>,
}

/// What Discord tells the companion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayEvent {
    /// Connected: the application's name and the servers it is in.
    Ready {
        application_name: Option<String>,
        guild_ids: Vec<String>,
    },
    /// A server became available, or the companion was added to one.
    GuildAvailable(Guild),
    /// The companion was removed from a server.
    GuildRemoved {
        guild_id: String,
    },
    Interaction(Interaction),
    /// A text channel was made or renamed.
    ChannelUpdated {
        guild_id: String,
        channel: Channel,
    },
    /// A channel was deleted (or is no longer a text channel).
    ChannelRemoved {
        guild_id: String,
        channel_id: String,
    },
    /// A member joined, or their roles or name changed.
    MemberUpdated {
        guild_id: String,
        member: Member,
    },
    MemberRemoved {
        guild_id: String,
        user_id: String,
    },
    /// A role was made or renamed.
    RoleUpdated {
        guild_id: String,
        role: Role,
    },
    /// A role was deleted (US5 scenario 6: a limit naming it goes missing).
    RoleRemoved {
        guild_id: String,
        role_id: String,
    },
    /// Discord refused the companion: a fixed reason (`credentials_refused`,
    /// `intents_refused`). It will not connect until that is fixed.
    Refused {
        reason: &'static str,
    },
}

/// A slash command the companion offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub options: Vec<OptionSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: OptionKind,
    pub required: bool,
    /// For a string: the only values offered (`open`, `close`).
    pub choices: &'static [&'static str],
}

impl OptionSpec {
    pub const fn string(name: &'static str, description: &'static str, required: bool) -> Self {
        Self {
            name,
            description,
            kind: OptionKind::String,
            required,
            choices: &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionKind {
    String,
    Boolean,
    User,
    Role,
    SubCommand(Vec<OptionSpec>),
}

/// Why Discord did not do something. The reason is fixed text, safe for the
/// admin card and telemetry; never a credential or a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayError {
    pub reason: &'static str,
    /// For the log only.
    pub detail: String,
}

impl GatewayError {
    pub fn new(reason: &'static str, detail: impl std::fmt::Display) -> Self {
        Self {
            reason,
            detail: detail.to_string(),
        }
    }
}

impl std::fmt::Display for GatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.reason, self.detail)
    }
}

impl std::error::Error for GatewayError {}

pub type GatewayResult<T> = Result<T, GatewayError>;

/// Everything the companion does in Discord.
pub trait DiscordGateway: Send + Sync + 'static {
    /// The next thing Discord says; `None` once the connection is closed for
    /// good.
    fn next_event(&self) -> impl Future<Output = Option<GatewayEvent>> + Send;

    /// Offer `commands` in one server (replacing what it offered there).
    fn register_commands(
        &self,
        guild_id: &str,
        commands: &[CommandSpec],
    ) -> impl Future<Output = GatewayResult<()>> + Send;

    /// Tell Discord the answer is coming (within its 3 seconds).
    fn acknowledge(
        &self,
        interaction: &Interaction,
        ephemeral: bool,
    ) -> impl Future<Output = GatewayResult<()>> + Send;

    /// Answer an acknowledged interaction.
    fn reply(
        &self,
        interaction: &Interaction,
        reply: &Reply,
    ) -> impl Future<Output = GatewayResult<()>> + Send;

    /// A direct message to one member. The message's id.
    fn send_dm(
        &self,
        user_id: &str,
        message: &OutgoingMessage,
    ) -> impl Future<Output = GatewayResult<String>> + Send;

    /// A message in a channel. The message's id.
    fn post(
        &self,
        channel_id: &str,
        message: &OutgoingMessage,
    ) -> impl Future<Output = GatewayResult<String>> + Send;

    /// A server's members (needs the Server Members intent).
    fn guild_members(
        &self,
        guild_id: &str,
    ) -> impl Future<Output = GatewayResult<Vec<Member>>> + Send;
}
