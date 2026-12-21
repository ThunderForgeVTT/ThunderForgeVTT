//! What the Discord companion and the ThunderForge server say to each other
//! (spec 123, `contracts/companion.md` section 2).
//!
//! They never call each other. The companion writes a row into
//! `discord_requests` (a [`RequestKind`] and its [`RequestBody`]); the server
//! decides it with the linked person's own rights and writes an [`Outcome`]
//! on the same row; the server writes what a channel should hear into
//! `discord_posts` (a [`PostKind`] and its [`PostText`]). This crate is the
//! one definition of those values, so both sides agree on them. It knows
//! nothing of Postgres or Discord: the rows carry these as `text` and `jsonb`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod state;

/// The `NOTIFY` channels. A notification only wakes the side listening; the
/// rows are read by id or cursor, so a lost notification loses nothing.
pub mod channels {
    /// The companion wrote a request (payload: its id). Heard by the server,
    /// on its one listener connection.
    pub const REQUESTS: &str = "discord_requests";
    /// The server decided a request (payload: its id). Heard by the companion.
    pub const OUTCOMES: &str = "discord_outcomes";
    /// The server queued a post (payload: its id). Heard by the companion.
    pub const POSTS: &str = "discord_posts";
}

/// Defines a closed set of names with `as_str`, `parse` and `ALL`, so the
/// text stored in a row and the Rust value cannot drift apart.
macro_rules! named {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];

            /// The name as it is stored and sent.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }

            /// The value a stored name stands for; `None` for a name this
            /// build does not know.
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some($name::$variant),)+
                    _ => None,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

named! {
    /// What a request asks for (`discord_requests.kind`).
    RequestKind {
        Roll => "roll",
        Check => "check",
        Register => "register",
        Unregister => "unregister",
        ListWorlds => "list_worlds",
        CloseRegistrations => "close_registrations",
        OpenRegistrations => "open_registrations",
        Invite => "invite",
        SelfJoin => "self_join",
        RoleLost => "role_lost",
        /// The companion could not deliver a direct message the server
        /// queued (an invite): asked with no interaction (research D13).
        DmUndeliverable => "dm_undeliverable",
    }
}

named! {
    /// Where a request is (`discord_requests.state`). The companion writes
    /// `pending`; only the server moves it on. `deciding` is held while the
    /// server decides, so two servers never decide one request.
    RequestState {
        Pending => "pending",
        Deciding => "deciding",
        Done => "done",
        Refused => "refused",
    }
}

named! {
    /// What a post is about (`discord_posts.kind`).
    PostKind {
        Roll => "roll",
        SessionStarted => "session_started",
        SessionEnded => "session_ended",
        Recap => "recap",
        Joined => "joined",
        /// A Discord invite: a direct message to one member
        /// (`recipient_discord_user_id`), with its link as a button
        /// (research D13). Always sent.
        Invite => "invite",
        /// Something the channel is told about its registration (the
        /// welcome, the world being gone). Always posted.
        Notice => "notice",
    }
}

named! {
    /// What happens when someone who joined through a Discord role loses it
    /// (FR-038). A Game Master is never removed, whatever the choice.
    #[derive(Default)]
    RoleLossChoice {
        /// Tell the Game Master and offer the removal (the default).
        #[default]
        Tell => "tell",
        /// Remove them; their character stays in the world, unclaimed.
        Remove => "remove",
        Nothing => "nothing",
    }
}

/// Advantage on a check asked from Discord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Advantage {
    #[default]
    Normal,
    Advantage,
    Disadvantage,
}

/// `/roll <expression> [secret-to-gm]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollBody {
    pub expression: String,
    /// Seen by the Game Master's eyes only (GmEyes).
    #[serde(default)]
    pub secret_to_gm: bool,
}

/// `/check <name> [advantage]`, as the character the person claimed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckBody {
    pub name: String,
    #[serde(default)]
    pub advantage: Advantage,
}

/// `/thunderforge register <world>`, in the channel to use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterBody {
    /// The world as the Game Master named it.
    pub world: String,
}

/// `/thunderforge unregister [world]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnregisterBody {
    /// Absent: the world this channel speaks for.
    #[serde(default)]
    pub world: Option<String>,
    /// Whether the person held Manage Server when they asked.
    #[serde(default)]
    pub manage_server: bool,
}

/// The server administrators' commands: `worlds`, `registrations open|close`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerAdminBody {
    /// Whether the person held Manage Server when they asked.
    #[serde(default)]
    pub manage_server: bool,
}

/// `/thunderforge invite @member [character] [trusted]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteBody {
    pub member_discord_user_id: String,
    /// The member's roles in the server when the invite was asked.
    #[serde(default)]
    pub member_role_ids: Vec<String>,
    /// An open character to offer, as the Game Master named it.
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub trusted: bool,
}

/// `/thunderforge join`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfJoinBody {
    /// The member's roles in the server when they asked.
    #[serde(default)]
    pub member_role_ids: Vec<String>,
}

/// A member's roles changed and a role they joined through may be gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleLostBody {
    pub member_discord_user_id: String,
    /// The member's roles now.
    #[serde(default)]
    pub member_role_ids: Vec<String>,
}

/// A direct message the server queued (`discord_posts.id`) could not be
/// delivered: the member does not accept direct messages from the server.
/// Asked by the companion itself, with no interaction; the request's
/// `discord_user_id` is the member it was for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmUndeliverableBody {
    pub post_id: i64,
}

/// A request's kind with its arguments: `discord_requests.kind` and `.body`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestBody {
    Roll(RollBody),
    Check(CheckBody),
    Register(RegisterBody),
    Unregister(UnregisterBody),
    ListWorlds(ServerAdminBody),
    CloseRegistrations(ServerAdminBody),
    OpenRegistrations(ServerAdminBody),
    Invite(InviteBody),
    SelfJoin(SelfJoinBody),
    RoleLost(RoleLostBody),
    DmUndeliverable(DmUndeliverableBody),
}

/// Why a stored request could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyError {
    /// A kind this build does not know.
    UnknownKind(String),
    /// The body does not fit its kind.
    Malformed(RequestKind, String),
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BodyError::UnknownKind(kind) => write!(f, "unknown request kind `{kind}`"),
            BodyError::Malformed(kind, why) => {
                write!(f, "a `{kind}` body that does not fit: {why}")
            }
        }
    }
}

impl std::error::Error for BodyError {}

impl RequestBody {
    pub fn kind(&self) -> RequestKind {
        match self {
            RequestBody::Roll(_) => RequestKind::Roll,
            RequestBody::Check(_) => RequestKind::Check,
            RequestBody::Register(_) => RequestKind::Register,
            RequestBody::Unregister(_) => RequestKind::Unregister,
            RequestBody::ListWorlds(_) => RequestKind::ListWorlds,
            RequestBody::CloseRegistrations(_) => RequestKind::CloseRegistrations,
            RequestBody::OpenRegistrations(_) => RequestKind::OpenRegistrations,
            RequestBody::Invite(_) => RequestKind::Invite,
            RequestBody::SelfJoin(_) => RequestKind::SelfJoin,
            RequestBody::RoleLost(_) => RequestKind::RoleLost,
            RequestBody::DmUndeliverable(_) => RequestKind::DmUndeliverable,
        }
    }

    /// The `body` column.
    pub fn to_json(&self) -> Value {
        let value = match self {
            RequestBody::Roll(b) => serde_json::to_value(b),
            RequestBody::Check(b) => serde_json::to_value(b),
            RequestBody::Register(b) => serde_json::to_value(b),
            RequestBody::Unregister(b) => serde_json::to_value(b),
            RequestBody::ListWorlds(b)
            | RequestBody::CloseRegistrations(b)
            | RequestBody::OpenRegistrations(b) => serde_json::to_value(b),
            RequestBody::Invite(b) => serde_json::to_value(b),
            RequestBody::SelfJoin(b) => serde_json::to_value(b),
            RequestBody::RoleLost(b) => serde_json::to_value(b),
            RequestBody::DmUndeliverable(b) => serde_json::to_value(b),
        };
        // Plain structs of strings and booleans always serialize.
        value.unwrap_or(Value::Null)
    }

    /// Read a stored `kind` and `body`.
    pub fn from_parts(kind: &str, body: &Value) -> Result<Self, BodyError> {
        let kind =
            RequestKind::parse(kind).ok_or_else(|| BodyError::UnknownKind(kind.to_owned()))?;
        fn read<T: serde::de::DeserializeOwned>(
            kind: RequestKind,
            body: &Value,
        ) -> Result<T, BodyError> {
            T::deserialize(body).map_err(|e| BodyError::Malformed(kind, e.to_string()))
        }
        Ok(match kind {
            RequestKind::Roll => RequestBody::Roll(read(kind, body)?),
            RequestKind::Check => RequestBody::Check(read(kind, body)?),
            RequestKind::Register => RequestBody::Register(read(kind, body)?),
            RequestKind::Unregister => RequestBody::Unregister(read(kind, body)?),
            RequestKind::ListWorlds => RequestBody::ListWorlds(read(kind, body)?),
            RequestKind::CloseRegistrations => RequestBody::CloseRegistrations(read(kind, body)?),
            RequestKind::OpenRegistrations => RequestBody::OpenRegistrations(read(kind, body)?),
            RequestKind::Invite => RequestBody::Invite(read(kind, body)?),
            RequestKind::SelfJoin => RequestBody::SelfJoin(read(kind, body)?),
            RequestKind::RoleLost => RequestBody::RoleLost(read(kind, body)?),
            RequestKind::DmUndeliverable => RequestBody::DmUndeliverable(read(kind, body)?),
        })
    }
}

named! {
    /// Why a request was refused: a fixed reason, never free text from the
    /// server's internals, so telemetry can count it and a reply can never
    /// leak what the person may not see.
    RefusalReason {
        NotLinked => "not_linked",
        NotMember => "not_member",
        NotGameMaster => "not_game_master",
        NotServerAdministrator => "not_server_administrator",
        Paused => "paused",
        RegistrationsClosed => "registrations_closed",
        WorldElsewhere => "world_elsewhere",
        ChannelTaken => "channel_taken",
        ChannelNotBound => "channel_not_bound",
        RoleNotAllowed => "role_not_allowed",
        FeatureOff => "feature_off",
        /// A roll that needs a character, from someone who claimed none in
        /// that world (US7).
        NoCharacter => "no_character",
        /// An attack from a character with no token on the world's active
        /// scene (research D6).
        NotOnScene => "not_on_scene",
        /// A kind this server does not know.
        UnknownKind => "unknown_kind",
        /// A kind this server knows and does not decide yet.
        NotYetAvailable => "not_yet_available",
        /// The body did not fit its kind.
        Invalid => "invalid",
        /// The server stopped while deciding it; it is not decided twice.
        Interrupted => "interrupted",
        /// Something on the server failed.
        Unavailable => "unavailable",
        /// A reason a newer server sent that this companion does not know.
        #[serde(other)]
        Other => "other",
    }
}

impl RefusalReason {
    /// What the person who asked is told, privately.
    pub fn text(self) -> &'static str {
        match self {
            RefusalReason::NotLinked => {
                "Link your Discord account on your ThunderForge account's Connections page first."
            }
            RefusalReason::NotMember => "You are not a member of that world.",
            RefusalReason::NotGameMaster => "Only the world's Game Master can do that.",
            RefusalReason::NotServerAdministrator => {
                "Only someone who can manage this Discord server can do that."
            }
            RefusalReason::Paused => "That world is paused.",
            RefusalReason::RegistrationsClosed => {
                "This Discord server is not taking new worlds right now."
            }
            RefusalReason::WorldElsewhere => "That world is registered in another Discord server.",
            RefusalReason::ChannelTaken => "This channel already speaks for another world.",
            RefusalReason::ChannelNotBound => "No ThunderForge world uses this channel.",
            RefusalReason::RoleNotAllowed => {
                "Your roles in this server do not let you join that world."
            }
            RefusalReason::FeatureOff => "Discord is not switched on here.",
            RefusalReason::NoCharacter => {
                "You have not claimed a character in that world to roll as."
            }
            RefusalReason::NotOnScene => {
                "Your character needs a token on the active scene to attack."
            }
            RefusalReason::UnknownKind | RefusalReason::NotYetAvailable => {
                "ThunderForge cannot do that from Discord yet."
            }
            RefusalReason::Invalid => "That command was not understood.",
            RefusalReason::Interrupted => "ThunderForge was interrupted. Please ask again.",
            RefusalReason::Unavailable | RefusalReason::Other => {
                "That could not be done right now. Please try again later."
            }
        }
    }
}

/// Whether a request was done or refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeResult {
    Done,
    Refused,
}

/// What to answer in Discord (`discord_requests.outcome`): player-safe text,
/// already shaped as the person may see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub result: OutcomeResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RefusalReason>,
    pub text: String,
    /// Seen only by the person who asked. Refusals always are.
    #[serde(default = "seen_only_by_the_asker")]
    pub ephemeral: bool,
}

fn seen_only_by_the_asker() -> bool {
    true
}

impl Outcome {
    pub fn done(text: impl Into<String>, ephemeral: bool) -> Self {
        Self {
            result: OutcomeResult::Done,
            reason: None,
            text: text.into(),
            ephemeral,
        }
    }

    /// A refusal, told in the reason's own words.
    pub fn refused(reason: RefusalReason) -> Self {
        Self::refused_saying(reason, reason.text())
    }

    /// A refusal whose words the deciding code chose (player-safe).
    pub fn refused_saying(reason: RefusalReason, text: impl Into<String>) -> Self {
        Self {
            result: OutcomeResult::Refused,
            reason: Some(reason),
            text: text.into(),
            ephemeral: true,
        }
    }

    pub fn state(&self) -> RequestState {
        match self.result {
            OutcomeResult::Done => RequestState::Done,
            OutcomeResult::Refused => RequestState::Refused,
        }
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// The most Discord accepts in one message.
pub const DISCORD_MESSAGE_LIMIT: usize = 2000;

/// What a channel is told about a happening (`discord_posts.text`), rendered
/// by the server as a player of the world sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostText {
    pub content: String,
    /// Where to read the whole of it in ThunderForge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl PostText {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            link: None,
        }
    }

    pub fn with_link(mut self, link: impl Into<String>) -> Self {
        self.link = Some(link.into());
        self
    }

    /// The message to send: the content, then the link, shortened to what
    /// Discord accepts. Shortening cuts the content, never the link.
    pub fn for_discord(&self) -> String {
        let tail = self
            .link
            .as_deref()
            .map(|l| format!("\n{l}"))
            .unwrap_or_default();
        let room = DISCORD_MESSAGE_LIMIT.saturating_sub(tail.chars().count());
        let content: String = if self.content.chars().count() <= room {
            self.content.clone()
        } else {
            let mut cut: String = self.content.chars().take(room.saturating_sub(1)).collect();
            cut.push('…');
            cut
        };
        format!("{content}{tail}")
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Which happenings a world's channel hears (FR-060). Notices always post.
/// Only rolls post until the Game Master switches the rest on (owner,
/// 2026-12-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostChoices {
    #[serde(default = "on")]
    pub rolls: bool,
    #[serde(default)]
    pub sessions: bool,
    #[serde(default)]
    pub recaps: bool,
    #[serde(default)]
    pub joins: bool,
}

fn on() -> bool {
    true
}

impl Default for PostChoices {
    fn default() -> Self {
        Self {
            rolls: true,
            sessions: false,
            recaps: false,
            joins: false,
        }
    }
}

impl PostChoices {
    pub fn allows(&self, kind: PostKind) -> bool {
        match kind {
            PostKind::Roll => self.rolls,
            PostKind::SessionStarted | PostKind::SessionEnded => self.sessions,
            PostKind::Recap => self.recaps,
            PostKind::Joined => self.joins,
            PostKind::Notice | PostKind::Invite => true,
        }
    }

    /// Read a stored value; anything unreadable reads as the defaults.
    pub fn from_json(value: &Value) -> Self {
        Self::deserialize(value).unwrap_or_default()
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_name_reads_back_as_itself() {
        for kind in RequestKind::ALL {
            assert_eq!(RequestKind::parse(kind.as_str()), Some(*kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.as_str()));
        }
        for state in RequestState::ALL {
            assert_eq!(RequestState::parse(state.as_str()), Some(*state));
        }
        for kind in PostKind::ALL {
            assert_eq!(PostKind::parse(kind.as_str()), Some(*kind));
        }
        for choice in RoleLossChoice::ALL {
            assert_eq!(RoleLossChoice::parse(choice.as_str()), Some(*choice));
        }
        for reason in RefusalReason::ALL {
            assert_eq!(RefusalReason::parse(reason.as_str()), Some(*reason));
            assert_eq!(
                serde_json::to_value(reason).unwrap(),
                json!(reason.as_str())
            );
        }
        assert_eq!(RequestKind::parse("rollz"), None);
    }

    /// The data model's kinds, exactly (data-model.md, discord_requests).
    #[test]
    fn the_request_kinds_are_the_data_models() {
        let names: Vec<_> = RequestKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "roll",
                "check",
                "register",
                "unregister",
                "list_worlds",
                "close_registrations",
                "open_registrations",
                "invite",
                "self_join",
                "role_lost",
                "dm_undeliverable"
            ]
        );
    }

    /// contracts/companion.md section 2 names these reasons.
    #[test]
    fn the_contracts_refusal_reasons_exist() {
        for name in [
            "not_linked",
            "not_member",
            "not_game_master",
            "paused",
            "registrations_closed",
            "world_elsewhere",
            "channel_taken",
            "role_not_allowed",
            "feature_off",
        ] {
            assert!(RefusalReason::parse(name).is_some(), "`{name}`");
        }
    }

    #[test]
    fn every_refusal_says_something_without_internals() {
        for reason in RefusalReason::ALL {
            let text = reason.text();
            assert!(!text.is_empty(), "{reason}");
            assert!(
                !text.contains('_') && !text.contains('{'),
                "{reason}: {text}"
            );
        }
    }

    #[test]
    fn a_body_reads_back_from_its_parts() {
        let bodies = [
            RequestBody::Roll(RollBody {
                expression: "1d20+5".into(),
                secret_to_gm: true,
            }),
            RequestBody::Check(CheckBody {
                name: "Perception".into(),
                advantage: Advantage::Advantage,
            }),
            RequestBody::Register(RegisterBody {
                world: "The Crypt".into(),
            }),
            RequestBody::Unregister(UnregisterBody {
                world: None,
                manage_server: true,
            }),
            RequestBody::ListWorlds(ServerAdminBody {
                manage_server: true,
            }),
            RequestBody::CloseRegistrations(ServerAdminBody {
                manage_server: false,
            }),
            RequestBody::OpenRegistrations(ServerAdminBody {
                manage_server: true,
            }),
            RequestBody::Invite(InviteBody {
                member_discord_user_id: "42".into(),
                member_role_ids: vec!["7".into()],
                character: Some("Mira".into()),
                trusted: false,
            }),
            RequestBody::SelfJoin(SelfJoinBody {
                member_role_ids: vec!["7".into()],
            }),
            RequestBody::RoleLost(RoleLostBody {
                member_discord_user_id: "42".into(),
                member_role_ids: vec![],
            }),
            RequestBody::DmUndeliverable(DmUndeliverableBody { post_id: 7 }),
        ];
        assert_eq!(bodies.len(), RequestKind::ALL.len(), "one body per kind");
        for body in bodies {
            let back = RequestBody::from_parts(body.kind().as_str(), &body.to_json()).unwrap();
            assert_eq!(back, body);
        }
    }

    #[test]
    fn a_body_that_does_not_fit_or_an_unknown_kind_is_an_error() {
        assert_eq!(
            RequestBody::from_parts("summon", &json!({})),
            Err(BodyError::UnknownKind("summon".into()))
        );
        assert!(matches!(
            RequestBody::from_parts("roll", &json!({"secret_to_gm": true})),
            Err(BodyError::Malformed(RequestKind::Roll, _))
        ));
        // Optional arguments may be left out.
        assert_eq!(
            RequestBody::from_parts("roll", &json!({"expression": "d6"})).unwrap(),
            RequestBody::Roll(RollBody {
                expression: "d6".into(),
                secret_to_gm: false
            })
        );
    }

    #[test]
    fn a_refusal_is_private_and_in_its_reasons_words() {
        let outcome = Outcome::refused(RefusalReason::NotLinked);
        assert_eq!(outcome.state(), RequestState::Refused);
        assert!(outcome.ephemeral);
        assert_eq!(
            outcome.to_json(),
            json!({
                "result": "refused",
                "reason": "not_linked",
                "text": RefusalReason::NotLinked.text(),
                "ephemeral": true,
            })
        );
        let done = Outcome::done("Rolled 17", false);
        assert_eq!(done.state(), RequestState::Done);
        assert_eq!(
            done.to_json(),
            json!({"result": "done", "text": "Rolled 17", "ephemeral": false})
        );
    }

    #[test]
    fn a_reason_from_a_newer_server_reads_as_other() {
        let outcome: Outcome = serde_json::from_value(json!({
            "result": "refused",
            "reason": "moon_in_wrong_phase",
            "text": "No.",
        }))
        .unwrap();
        assert_eq!(outcome.reason, Some(RefusalReason::Other));
        assert!(outcome.ephemeral, "private unless said otherwise");
    }

    #[test]
    fn post_choices_default_to_rolls_alone() {
        let choices = PostChoices::default();
        assert!(choices.allows(PostKind::Roll));
        assert!(!choices.allows(PostKind::SessionStarted));
        assert!(!choices.allows(PostKind::SessionEnded));
        assert!(!choices.allows(PostKind::Recap));
        assert!(!choices.allows(PostKind::Joined));
        assert!(choices.allows(PostKind::Notice));
        // A stored object missing a field takes that field's default.
        assert_eq!(
            PostChoices::from_json(&json!({"rolls": false})),
            PostChoices {
                rolls: false,
                ..PostChoices::default()
            }
        );
        assert_eq!(
            PostChoices::from_json(&json!("nonsense")),
            PostChoices::default()
        );
        let none = PostChoices {
            rolls: false,
            sessions: false,
            recaps: false,
            joins: false,
        };
        assert!(none.allows(PostKind::Notice), "notices always post");
        assert!(none.allows(PostKind::Invite), "invites are always sent");
        assert!(!none.allows(PostKind::SessionEnded));
    }

    #[test]
    fn the_role_loss_choice_defaults_to_telling_the_game_master() {
        assert_eq!(RoleLossChoice::default(), RoleLossChoice::Tell);
    }

    #[test]
    fn a_long_post_is_shortened_and_keeps_its_link() {
        let short = PostText::new("Mira rolled 17").with_link("https://tf.example/w/1");
        assert_eq!(
            short.for_discord(),
            "Mira rolled 17\nhttps://tf.example/w/1"
        );

        let long = PostText::new("é".repeat(3000)).with_link("https://tf.example/r/9");
        let message = long.for_discord();
        assert_eq!(message.chars().count(), DISCORD_MESSAGE_LIMIT);
        assert!(message.ends_with("…\nhttps://tf.example/r/9"));

        let bare = PostText::new("x".repeat(2500)).for_discord();
        assert_eq!(bare.chars().count(), DISCORD_MESSAGE_LIMIT);
    }
}
