//! `/thunderforge invite @member [character] [trusted]` (spec 123 US4,
//! T036): the world's Game Master invites a member of the server, in the
//! world's channel. The server decides; the member's roles, as the
//! companion sees them now, go with the request (FR-037).

use thunderforge_discord_protocol::{InviteBody, RequestBody};

use crate::gateway::{CommandOption, Interaction, OptionKind, OptionSpec, OptionValue};

pub const INVITE: &str = "invite";

pub fn subcommands() -> Vec<OptionSpec> {
    vec![OptionSpec {
        name: INVITE,
        description: "Invite a member of this server to this channel's world",
        kind: OptionKind::SubCommand(vec![
            OptionSpec {
                kind: OptionKind::User,
                ..OptionSpec::string("member", "Who to invite", true)
            },
            OptionSpec::string(
                "character",
                "An open character to offer them, by name",
                false,
            ),
            OptionSpec {
                kind: OptionKind::Boolean,
                ..OptionSpec::string("trusted", "They join as Trusted Player", false)
            },
        ]),
        required: false,
        choices: &[],
    }]
}

/// The request for `/thunderforge invite`; `None` without a member. The
/// member's roles are filled in by the relay, from what it sees.
pub fn request_for(
    _interaction: &Interaction,
    subcommand: &str,
    options: &[CommandOption],
) -> Option<RequestBody> {
    if subcommand != INVITE {
        return None;
    }
    let value = |name: &str| options.iter().find(|o| o.name == name).map(|o| &o.value);
    let Some(OptionValue::User(member)) = value("member") else {
        return None;
    };
    Some(RequestBody::Invite(InviteBody {
        member_discord_user_id: member.clone(),
        member_role_ids: Vec::new(),
        character: match value("character") {
            Some(OptionValue::String(s)) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
            _ => None,
        },
        trusted: matches!(value("trusted"), Some(OptionValue::Boolean(true))),
    }))
}
