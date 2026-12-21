//! `/thunderforge join` (spec 123 US5, T039). STUB: tests first.

use thunderforge_discord_protocol::RequestBody;

use crate::gateway::{CommandOption, Interaction, OptionSpec};

pub const JOIN: &str = "join";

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

/// The roles in `before` that are not in `after`.
pub fn roles_lost(_before: &[String], _after: &[String]) -> Vec<String> {
    Vec::new()
}
