//! `/thunderforge join` (spec 123 US5, T039): a holder of a role the world
//! lets join by themselves asks for their own invite, in the world's
//! channel. Their roles come from the interaction, as Discord says them.
//!
//! Also what a role change means: the roles a member no longer holds, which
//! the relay reports (`role_lost`) where a world is registered.

use thunderforge_discord_protocol::{RequestBody, SelfJoinBody};

use crate::gateway::{CommandOption, Interaction, OptionKind, OptionSpec};

pub const JOIN: &str = "join";

pub fn subcommands() -> Vec<OptionSpec> {
    vec![OptionSpec {
        name: JOIN,
        description: "Ask for your own invite to this channel's world",
        kind: OptionKind::SubCommand(Vec::new()),
        required: false,
        choices: &[],
    }]
}

pub fn request_for(
    interaction: &Interaction,
    subcommand: &str,
    _options: &[CommandOption],
) -> Option<RequestBody> {
    (subcommand == JOIN).then(|| {
        RequestBody::SelfJoin(SelfJoinBody {
            member_role_ids: interaction.member_role_ids.clone(),
        })
    })
}

/// The roles in `before` that are not in `after`.
pub fn roles_lost(before: &[String], after: &[String]) -> Vec<String> {
    before
        .iter()
        .filter(|r| !after.contains(r))
        .cloned()
        .collect()
}
