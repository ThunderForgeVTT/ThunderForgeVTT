//! The slash commands the companion offers, and the request each becomes
//! (`contracts/companion.md` section 1).
//!
//! A command is only ever turned into a request: what it does is decided by
//! the server. The commands arrive with their user stories (tasks.md T026
//! registration, T036 invite, T039 join, T042 roll and check), each adding
//! its specs to [`all`] and its arm to [`request_for`].

use thunderforge_discord_protocol::RequestBody;

use crate::gateway::{CommandSpec, Interaction};

/// Every command, as registered in each server the companion is in.
pub fn all() -> Vec<CommandSpec> {
    Vec::new()
}

/// The request an interaction asks for; `None` for a command this companion
/// does not offer.
pub fn request_for(interaction: &Interaction) -> Option<RequestBody> {
    #[expect(
        clippy::match_single_binding,
        reason = "one arm per command lands with each user story"
    )]
    match interaction.command.as_str() {
        _ => None,
    }
}
