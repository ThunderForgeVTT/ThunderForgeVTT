//! `/thunderforge invite @member [character] [trusted]` (spec 123 US4,
//! T036). STUB: tests first.

use thunderforge_discord_protocol::RequestBody;

use crate::gateway::{CommandOption, Interaction, OptionSpec};

pub const INVITE: &str = "invite";

pub fn subcommands() -> Vec<OptionSpec> {
    Vec::new()
}

pub fn request_for(
    _interaction: &Interaction,
    _subcommand: &str,
    _options: &[CommandOption],
) -> Option<RequestBody> {
    None
}
