//! `/thunderforge register|unregister|worlds|registrations` (spec 123 US2,
//! T026): registering worlds, and the server administrators' control.
//!
//! Each becomes a request; the server decides. Manage Server is read from
//! the interaction at the moment of asking and sent with the request: the
//! companion holds no other record of who administers a server.

use thunderforge_discord_protocol::{RegisterBody, RequestBody, ServerAdminBody, UnregisterBody};

use crate::gateway::{CommandOption, Interaction, OptionKind, OptionSpec, OptionValue};

pub const REGISTER: &str = "register";
pub const UNREGISTER: &str = "unregister";
pub const WORLDS: &str = "worlds";
pub const REGISTRATIONS: &str = "registrations";

/// The subcommands of `/thunderforge` this story adds.
pub fn subcommands() -> Vec<OptionSpec> {
    vec![
        sub(
            REGISTER,
            "Register one of your worlds in this channel",
            vec![OptionSpec::string(
                "world",
                "The world's name, as in ThunderForge",
                true,
            )],
        ),
        sub(
            UNREGISTER,
            "Unregister this channel's world (or one named)",
            vec![OptionSpec::string(
                "world",
                "A world registered in this server, by name",
                false,
            )],
        ),
        sub(
            WORLDS,
            "List the worlds registered in this server (server administrators)",
            Vec::new(),
        ),
        sub(
            REGISTRATIONS,
            "Open or close new registrations in this server (server administrators)",
            vec![OptionSpec {
                choices: &["open", "close"],
                ..OptionSpec::string("action", "Open or close", true)
            }],
        ),
    ]
}

fn sub(name: &'static str, description: &'static str, options: Vec<OptionSpec>) -> OptionSpec {
    OptionSpec {
        name,
        description,
        kind: OptionKind::SubCommand(options),
        required: false,
        choices: &[],
    }
}

fn text(options: &[CommandOption], name: &str) -> Option<String> {
    options
        .iter()
        .find(|o| o.name == name)
        .and_then(|o| match &o.value {
            OptionValue::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
            _ => None,
        })
}

/// The request for a `/thunderforge` subcommand of this story; `None` for
/// another, or one missing what it needs.
pub fn request_for(
    interaction: &Interaction,
    subcommand: &str,
    options: &[CommandOption],
) -> Option<RequestBody> {
    let manage_server = interaction.manage_server;
    Some(match subcommand {
        REGISTER => RequestBody::Register(RegisterBody {
            world: text(options, "world")?,
        }),
        UNREGISTER => RequestBody::Unregister(UnregisterBody {
            world: text(options, "world"),
            manage_server,
        }),
        WORLDS => RequestBody::ListWorlds(ServerAdminBody { manage_server }),
        REGISTRATIONS => match text(options, "action")?.as_str() {
            "open" => RequestBody::OpenRegistrations(ServerAdminBody { manage_server }),
            "close" => RequestBody::CloseRegistrations(ServerAdminBody { manage_server }),
            _ => return None,
        },
        _ => return None,
    })
}
