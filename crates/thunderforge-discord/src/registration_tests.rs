//! Spec 123 T022 and T027: the companion's side of the operator's card and
//! of registration, against the fake gateway.
//!
//! - `/thunderforge register|unregister|worlds|registrations` become
//!   requests carrying Manage Server as Discord said it.
//! - The state row reports each server's channels and the linked accounts
//!   among its members, and nobody else (research D2).
//! - A farewell post goes to the channel it names, the world no longer
//!   registered.

use std::time::Duration;

use serde_json::json;
use thunderforge_discord_protocol::{
    Outcome, PostKind, PostText, RegisterBody, RequestBody, ServerAdminBody, UnregisterBody,
};
use uuid::Uuid;

use crate::commands::{self, THUNDERFORGE};
use crate::gateway::{
    Channel, CommandOption, GatewayEvent, Guild, Interaction, Member, OptionKind, OptionValue,
};
use crate::relay::{RelayConfig, Relayed};
use crate::relay_tests::{Running, STATE_ROW, decide, interaction};
use crate::test_db::admin;

fn thunderforge(sub: &str, options: Vec<(&str, &str)>, manage_server: bool) -> Interaction {
    Interaction {
        command: THUNDERFORGE.into(),
        options: vec![CommandOption {
            name: sub.into(),
            value: OptionValue::SubCommand(
                options
                    .into_iter()
                    .map(|(name, value)| CommandOption {
                        name: name.into(),
                        value: OptionValue::String(value.into()),
                    })
                    .collect(),
            ),
        }],
        manage_server,
        ..interaction()
    }
}

#[test]
fn the_registration_commands_are_offered_under_thunderforge() {
    let all = commands::all();
    let command = all
        .iter()
        .find(|c| c.name == THUNDERFORGE)
        .expect("offered");
    let subs: Vec<_> = command.options.iter().map(|o| o.name).collect();
    assert_eq!(
        subs,
        [
            "register",
            "unregister",
            "worlds",
            "registrations",
            "invite",
            "join"
        ]
    );
    let registrations = &command.options[3];
    let OptionKind::SubCommand(options) = &registrations.kind else {
        panic!("a subcommand");
    };
    assert_eq!(options[0].choices, ["open", "close"]);
}

#[test]
fn each_subcommand_becomes_its_request_with_manage_server_as_discord_said() {
    let request = |i: &Interaction| commands::request_for(i);
    assert_eq!(
        request(&thunderforge("register", vec![("world", " Crypt ")], false)),
        Some(RequestBody::Register(RegisterBody {
            world: "Crypt".into()
        }))
    );
    assert_eq!(
        request(&thunderforge("register", vec![], false)),
        None,
        "a world is needed"
    );
    assert_eq!(
        request(&thunderforge("unregister", vec![], true)),
        Some(RequestBody::Unregister(UnregisterBody {
            world: None,
            manage_server: true
        }))
    );
    assert_eq!(
        request(&thunderforge("worlds", vec![], false)),
        Some(RequestBody::ListWorlds(ServerAdminBody {
            manage_server: false
        }))
    );
    assert_eq!(
        request(&thunderforge(
            "registrations",
            vec![("action", "close")],
            true
        )),
        Some(RequestBody::CloseRegistrations(ServerAdminBody {
            manage_server: true
        }))
    );
    assert_eq!(
        request(&thunderforge(
            "registrations",
            vec![("action", "open")],
            true
        )),
        Some(RequestBody::OpenRegistrations(ServerAdminBody {
            manage_server: true
        }))
    );
    assert_eq!(
        request(&thunderforge(
            "registrations",
            vec![("action", "toggle")],
            true
        )),
        None
    );
}

/// US2 scenario 4, the companion's half: the request is written, and the
/// server's answer is the reply.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_register_command_is_asked_and_answered() {
    let admin = admin().await;
    let running = Running::start(RelayConfig::default()).await;
    let asked = thunderforge("register", vec![("world", "Crypt")], false);
    let relay = running.relay.clone();
    let handled = tokio::spawn({
        let asked = asked.clone();
        async move { relay.handle_interaction(asked).await }
    });
    let outcome = Outcome::done("Crypt is registered in this channel.", true);
    let id = decide(&admin, &asked.id, &outcome).await;
    assert_eq!(handled.await.unwrap(), Relayed::Answered(outcome.clone()));
    let (kind, body): (String, serde_json::Value) =
        sqlx::query_as("SELECT kind, body FROM discord_requests WHERE id = $1")
            .bind(id)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(kind, "register");
    assert_eq!(body, json!({"world": "Crypt"}));
    assert_eq!(
        running.relay.gateway().replies_to(&asked.id)[0].text,
        outcome.text
    );
    running.stop().await;
}

/// Research D2: a server's channels, and the linked accounts among its
/// members (never anyone unlinked), reach the state row.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_state_row_reports_channels_and_linked_members_only() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let running = Running::start(RelayConfig::default()).await;
    let guild_id = format!(
        "{}",
        100_000_000_000_000_000u128 + Uuid::new_v4().as_u128() % 1_000_000_000
    );
    let (linked, unlinked) = (
        format!("l{}", Uuid::new_v4().simple()),
        format!("u{}", Uuid::new_v4().simple()),
    );
    let user = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, username, password_hash, email) VALUES ($1, $2, 'x', $3)")
        .bind(user)
        .bind(format!("discord_test_{}", user.simple()))
        .bind(format!("discord_test_{}@example.invalid", user.simple()))
        .execute(&admin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO discord_links (user_id, discord_user_id, display_name) VALUES ($1, $2, 'Mira')")
        .bind(user)
        .bind(&linked)
        .execute(&admin)
        .await
        .unwrap();
    let member = |id: &str| Member {
        user_id: id.to_owned(),
        display_name: "someone".into(),
        role_ids: vec![],
    };
    running
        .relay
        .gateway()
        .set_members(&guild_id, vec![member(&linked), member(&unlinked)]);
    running
        .relay
        .on_event(GatewayEvent::GuildAvailable(Guild {
            id: guild_id.clone(),
            name: "Crypt Crawlers".into(),
            channels: vec![Channel {
                id: "c1".into(),
                name: "table".into(),
            }],
            roles: vec![],
        }))
        .await;
    let reported = |admin| async move {
        let guilds: serde_json::Value =
            sqlx::query_scalar("SELECT guilds FROM discord_companion_state WHERE id = 1")
                .fetch_one(admin)
                .await
                .unwrap();
        guilds
    };
    let guilds = reported(&admin).await;
    let entry = guilds
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == json!(guild_id))
        .expect("reported at once")
        .clone();
    assert_eq!(entry["name"], json!("Crypt Crawlers"));
    assert_eq!(entry["channels"], json!([{"id": "c1", "name": "table"}]));
    assert_eq!(entry["linked_members"], json!([linked]));

    // Leaving the server, and a channel going, are reported at the next beat.
    running
        .relay
        .on_event(GatewayEvent::MemberRemoved {
            guild_id: guild_id.clone(),
            user_id: linked.clone(),
        })
        .await;
    running
        .relay
        .on_event(GatewayEvent::ChannelRemoved {
            guild_id: guild_id.clone(),
            channel_id: "c1".into(),
        })
        .await;
    running.relay.heartbeat().await.unwrap();
    let guilds = reported(&admin).await;
    let entry = guilds
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == json!(guild_id))
        .unwrap()
        .clone();
    assert_eq!(entry["linked_members"], json!([]));
    assert_eq!(entry["channels"], json!([]));
    running.stop().await;
}

/// FR-032: the farewell reaches the channel the world left.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_farewell_goes_to_the_channel_it_names() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let channel = format!("c{}", Uuid::new_v4().simple());
    let world = crate::relay_tests::registered_world(&admin, &channel).await;
    let running = Running::start(RelayConfig::default()).await;
    running.relay.post_pending().await.unwrap();
    sqlx::query("DELETE FROM discord_registrations WHERE world_id = $1")
        .bind(world)
        .execute(&admin)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO discord_posts (world_id, happening_key, kind, text, channel_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(world)
    .bind(format!("test:{}", Uuid::new_v4().simple()))
    .bind(PostKind::Notice.as_str())
    .bind(PostText::new("goodbye").to_json())
    .bind(&channel)
    .execute(&admin)
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), running.relay.post_pending())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(running.relay.gateway().posts_to(&channel), ["goodbye"]);
    running.stop().await;
}
