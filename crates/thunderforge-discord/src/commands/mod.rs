//! The slash commands the companion offers, and the request each becomes
//! (`contracts/companion.md` section 1).
//!
//! A command is only ever turned into a request: what it does is decided by
//! the server. The commands arrive with their user stories (tasks.md T026
//! registration, T036 invite, T039 join, T042 roll and check), each adding
//! its specs to [`all`] and its arm to [`request_for`].

use thunderforge_discord_protocol::RequestBody;

use crate::gateway::{CommandSpec, Interaction, OptionValue};

pub mod invite;
pub mod join;
pub mod registration;
pub mod roll;

/// The one command with subcommands.
pub const THUNDERFORGE: &str = "thunderforge";

/// Every command, as registered in each server the companion is in.
pub fn all() -> Vec<CommandSpec> {
    let mut all = vec![CommandSpec {
        name: THUNDERFORGE,
        description: "ThunderForge worlds in this server",
        options: [
            registration::subcommands(),
            invite::subcommands(),
            join::subcommands(),
        ]
        .concat(),
    }];
    all.extend(roll::specs());
    all
}

/// The request an interaction asks for; `None` for a command this companion
/// does not offer.
pub fn request_for(interaction: &Interaction) -> Option<RequestBody> {
    match interaction.command.as_str() {
        THUNDERFORGE => {
            let (name, options) = interaction.options.iter().find_map(|o| match &o.value {
                OptionValue::SubCommand(options) => Some((o.name.as_str(), options.as_slice())),
                _ => None,
            })?;
            registration::request_for(interaction, name, options)
                .or_else(|| invite::request_for(interaction, name, options))
                .or_else(|| join::request_for(interaction, name, options))
        }
        roll::ROLL => roll::roll(interaction),
        roll::CHECK => roll::check(interaction),
        _ => None,
    }
}
