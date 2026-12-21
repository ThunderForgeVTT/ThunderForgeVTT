//! `/roll` and `/check` (spec 123 T042, `contracts/companion.md` section 1):
//! a roll asked from Discord, decided by the server as the person who linked
//! the Discord account, as the character they claimed in the channel's
//! world. The companion only turns the command into a request.

use thunderforge_discord_protocol::{Advantage, CheckBody, RequestBody, RollBody};

use crate::gateway::{CommandSpec, Interaction, OptionKind, OptionSpec, OptionValue};

pub const ROLL: &str = "roll";
pub const CHECK: &str = "check";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: ROLL,
            description: "Roll dice in this channel's ThunderForge world",
            options: vec![
                OptionSpec {
                    name: "expression",
                    description: "What to roll, such as 1d20+5",
                    kind: OptionKind::String,
                    required: true,
                    choices: &[],
                },
                OptionSpec {
                    name: "secret-to-gm",
                    description: "Only the Game Master sees the result",
                    kind: OptionKind::Boolean,
                    required: false,
                    choices: &[],
                },
            ],
        },
        CommandSpec {
            name: CHECK,
            description: "Roll a check, save or attack as your character in this channel's world",
            options: vec![
                OptionSpec {
                    name: "name",
                    description: "The check, save or attack, such as Stealth",
                    kind: OptionKind::String,
                    required: true,
                    choices: &[],
                },
                OptionSpec {
                    name: "advantage",
                    description: "Roll with advantage",
                    kind: OptionKind::Boolean,
                    required: false,
                    choices: &[],
                },
                OptionSpec {
                    name: "disadvantage",
                    description: "Roll with disadvantage",
                    kind: OptionKind::Boolean,
                    required: false,
                    choices: &[],
                },
            ],
        },
    ]
}

fn string(interaction: &Interaction, name: &str) -> Option<String> {
    match interaction.option(name) {
        Some(OptionValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        _ => None,
    }
}

fn flag(interaction: &Interaction, name: &str) -> bool {
    matches!(interaction.option(name), Some(OptionValue::Boolean(true)))
}

/// The request `/roll` asks for; `None` without an expression.
pub fn roll(interaction: &Interaction) -> Option<RequestBody> {
    Some(RequestBody::Roll(RollBody {
        expression: string(interaction, "expression")?,
        secret_to_gm: flag(interaction, "secret-to-gm"),
    }))
}

/// The request `/check` asks for; `None` without a name. Advantage and
/// disadvantage together cancel out, as they do at the table.
pub fn check(interaction: &Interaction) -> Option<RequestBody> {
    let advantage = match (
        flag(interaction, "advantage"),
        flag(interaction, "disadvantage"),
    ) {
        (true, false) => Advantage::Advantage,
        (false, true) => Advantage::Disadvantage,
        _ => Advantage::Normal,
    };
    Some(RequestBody::Check(CheckBody {
        name: string(interaction, "name")?,
        advantage,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::CommandOption;

    fn asked(command: &str, options: Vec<(&str, OptionValue)>) -> Interaction {
        Interaction {
            id: "i".into(),
            token: "t".into(),
            command: command.into(),
            options: options
                .into_iter()
                .map(|(name, value)| CommandOption {
                    name: name.into(),
                    value,
                })
                .collect(),
            guild_id: Some("g".into()),
            channel_id: Some("c".into()),
            user_id: "u".into(),
            manage_server: false,
            member_role_ids: vec![],
        }
    }

    #[test]
    fn roll_becomes_a_roll_request() {
        assert_eq!(
            crate::commands::request_for(&asked(
                ROLL,
                vec![
                    ("expression", OptionValue::String(" 1d20+5 ".into())),
                    ("secret-to-gm", OptionValue::Boolean(true)),
                ]
            )),
            Some(RequestBody::Roll(RollBody {
                expression: "1d20+5".into(),
                secret_to_gm: true
            }))
        );
        assert_eq!(
            roll(&asked(ROLL, vec![])),
            None,
            "no expression, no request"
        );
    }

    #[test]
    fn check_becomes_a_check_request_with_its_advantage() {
        let body = |options| crate::commands::request_for(&asked(CHECK, options));
        assert_eq!(
            body(vec![
                ("name", OptionValue::String("Stealth".into())),
                ("advantage", OptionValue::Boolean(true)),
            ]),
            Some(RequestBody::Check(CheckBody {
                name: "Stealth".into(),
                advantage: Advantage::Advantage
            }))
        );
        assert_eq!(
            body(vec![
                ("name", OptionValue::String("Stealth".into())),
                ("advantage", OptionValue::Boolean(true)),
                ("disadvantage", OptionValue::Boolean(true)),
            ]),
            Some(RequestBody::Check(CheckBody {
                name: "Stealth".into(),
                advantage: Advantage::Normal
            }))
        );
    }

    #[test]
    fn both_commands_are_offered() {
        let names: Vec<_> = crate::commands::all().iter().map(|c| c.name).collect();
        assert!(names.contains(&ROLL) && names.contains(&CHECK), "{names:?}");
    }
}
