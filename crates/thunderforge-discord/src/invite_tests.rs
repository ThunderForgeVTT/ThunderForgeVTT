//! Spec 123 T036 and T039: the companion's side of invites, self-join and
//! role loss, against the fake gateway and the checkout's database.
//!
//! - `/thunderforge invite` and `/thunderforge join` become their requests;
//!   an invite carries the member's roles as the companion sees them.
//! - An invite post is a direct message with a button; one that cannot be
//!   delivered is reported to the server (`dm_undeliverable`).
//! - A member losing a role, in a server where a world is registered, is
//!   reported (`role_lost`); the server decides what follows.
//! - The state row names roles and members only where a world is registered
//!   (research D13).

use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use thunderforge_discord_protocol::{
    InviteBody, PostKind, PostText, RequestBody, RequestKind, SelfJoinBody,
};
use uuid::Uuid;

use crate::commands::{self, THUNDERFORGE, join::roles_lost};
use crate::gateway::{
    Channel, CommandOption, GatewayEvent, Guild, Interaction, Member, OptionValue, Role,
};
use crate::relay::RelayConfig;
use crate::relay_tests::{Running, STATE_ROW, interaction};
use crate::test_db::admin;

fn snowflake() -> String {
    (100_000_000_000_000_000u128 + Uuid::new_v4().as_u128() % 800_000_000_000_000_000).to_string()
}

fn sub(name: &str, options: Vec<CommandOption>) -> Interaction {
    Interaction {
        command: THUNDERFORGE.into(),
        options: vec![CommandOption {
            name: name.into(),
            value: OptionValue::SubCommand(options),
        }],
        ..interaction()
    }
}

fn option(name: &str, value: OptionValue) -> CommandOption {
    CommandOption {
        name: name.into(),
        value,
    }
}

fn member(id: &str, name: &str, roles: &[&str]) -> Member {
    Member {
        user_id: id.to_owned(),
        display_name: name.to_owned(),
        role_ids: roles.iter().map(|r| (*r).to_owned()).collect(),
    }
}

/// A world registered in `guild` on `channel`, as the server would make it.
async fn registered_in(admin: &PgPool, guild: &str, channel: &str) -> Uuid {
    let world = crate::relay_tests::registered_world(admin, channel).await;
    sqlx::query("UPDATE discord_registrations SET guild_id = $2 WHERE world_id = $1")
        .bind(world)
        .bind(guild)
        .execute(admin)
        .await
        .unwrap();
    world
}

/// The requests of `kind` asked about `discord_user_id`, oldest first.
async fn asked(admin: &PgPool, kind: RequestKind, discord_user_id: &str) -> Vec<serde_json::Value> {
    sqlx::query_scalar(
        "SELECT body FROM discord_requests WHERE kind = $1 AND discord_user_id = $2 ORDER BY created_at",
    )
    .bind(kind.as_str())
    .bind(discord_user_id)
    .fetch_all(admin)
    .await
    .unwrap()
}

#[test]
fn invite_and_join_are_offered_and_become_their_requests() {
    let all = commands::all();
    let thunderforge = all.iter().find(|c| c.name == THUNDERFORGE).unwrap();
    let names: Vec<_> = thunderforge.options.iter().map(|o| o.name).collect();
    assert!(
        names.contains(&"invite") && names.contains(&"join"),
        "{names:?}"
    );

    let asked = sub(
        "invite",
        vec![
            option("member", OptionValue::User("42".into())),
            option("character", OptionValue::String(" Hero ".into())),
            option("trusted", OptionValue::Boolean(true)),
        ],
    );
    assert_eq!(
        commands::request_for(&asked),
        Some(RequestBody::Invite(InviteBody {
            member_discord_user_id: "42".into(),
            member_role_ids: vec![],
            character: Some("Hero".into()),
            trusted: true,
        }))
    );
    assert_eq!(
        commands::request_for(&sub("invite", vec![])),
        None,
        "a member is needed"
    );
    let joining = Interaction {
        member_role_ids: vec!["7".into()],
        ..sub("join", vec![])
    };
    assert_eq!(
        commands::request_for(&joining),
        Some(RequestBody::SelfJoin(SelfJoinBody {
            member_role_ids: vec!["7".into()]
        }))
    );
}

#[test]
fn the_roles_lost_are_those_no_longer_held() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    assert_eq!(roles_lost(&s(&["1", "2"]), &s(&["2", "3"])), s(&["1"]));
    assert!(roles_lost(&s(&["1"]), &s(&["1", "2"])).is_empty());
}

/// FR-037: the invited member's roles, as the companion sees them now, go
/// with the request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invite_carries_the_members_roles_as_the_companion_sees_them() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let running = Running::start(RelayConfig {
        outcome_timeout: Duration::from_millis(300),
        ..RelayConfig::default()
    })
    .await;
    let (guild, kalas) = (snowflake(), snowflake());
    running
        .relay
        .gateway()
        .set_members(&guild, vec![member(&kalas, "Kalas", &["9"])]);
    running
        .relay
        .on_event(GatewayEvent::GuildAvailable(Guild {
            id: guild.clone(),
            name: "Tavern".into(),
            channels: vec![],
            roles: vec![],
        }))
        .await;
    let asker = snowflake();
    let asked_now = Interaction {
        guild_id: Some(guild.clone()),
        user_id: asker.clone(),
        ..sub(
            "invite",
            vec![option("member", OptionValue::User(kalas.clone()))],
        )
    };
    running.relay.handle_interaction(asked_now).await;
    let bodies = asked(&admin, RequestKind::Invite, &asker).await;
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["member_discord_user_id"], json!(kalas));
    assert_eq!(bodies[0]["member_role_ids"], json!(["9"]));
    running.stop().await;
}

/// US4 scenario 1: an invite post is a direct message with a button; US4
/// scenario 6: one that cannot be delivered is reported.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invite_is_sent_privately_and_an_undeliverable_one_is_reported() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let channel = format!("c{}", Uuid::new_v4().simple());
    let world = registered_in(&admin, &snowflake(), &channel).await;
    let running = Running::start(RelayConfig {
        post_attempts: 1,
        ..RelayConfig::default()
    })
    .await;
    running.relay.post_pending().await.unwrap();

    let (kalas, mira) = (snowflake(), snowflake());
    running.relay.gateway().fail_dms_to(&mira, "dm_refused");
    let invite = |recipient: String| {
        let admin = admin.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO discord_posts (world_id, happening_key, kind, text, recipient_discord_user_id)
                 VALUES ($1, $2, $3, $4, $5) RETURNING id",
            )
            .bind(world)
            .bind(format!("invite:{}", Uuid::new_v4().simple()))
            .bind(PostKind::Invite.as_str())
            .bind(
                PostText::new("You are invited to Crypt.")
                    .with_link("https://tf.example/join/discord/abc")
                    .to_json(),
            )
            .bind(recipient)
            .fetch_one(&admin)
            .await
            .unwrap()
        }
    };
    invite(kalas.clone()).await;
    let undelivered = invite(mira.clone()).await;
    tokio::time::timeout(Duration::from_secs(5), running.relay.post_pending())
        .await
        .unwrap()
        .unwrap();

    let dms = running.relay.gateway().dms_to(&kalas);
    assert_eq!(dms.len(), 1);
    assert_eq!(dms[0].text, "You are invited to Crypt.");
    let button = dms[0].button.as_ref().expect("a button");
    assert_eq!(button.url, "https://tf.example/join/discord/abc");
    assert!(
        running.relay.gateway().posts_to(&channel).is_empty(),
        "never in the channel"
    );

    let reported = asked(&admin, RequestKind::DmUndeliverable, &mira).await;
    assert_eq!(reported, [json!({"post_id": undelivered})]);
    assert!(
        asked(&admin, RequestKind::DmUndeliverable, &kalas)
            .await
            .is_empty()
    );
    running.stop().await;
}

/// US5 scenario 5: a member losing a role, in a server where a world is
/// registered, is reported with the roles they now hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn losing_a_role_is_reported_where_a_world_is_registered() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let (guild, quiet) = (snowflake(), snowflake());
    registered_in(&admin, &guild, &format!("c{}", Uuid::new_v4().simple())).await;
    let running = Running::start(RelayConfig::default()).await;
    let kalas = snowflake();
    for g in [&guild, &quiet] {
        running
            .relay
            .gateway()
            .set_members(g, vec![member(&kalas, "Kalas", &["9", "8"])]);
        running
            .relay
            .on_event(GatewayEvent::GuildAvailable(Guild {
                id: g.to_string(),
                name: "Tavern".into(),
                channels: vec![],
                roles: vec![],
            }))
            .await;
    }
    // Gaining a role is not a loss.
    running
        .relay
        .on_event(GatewayEvent::MemberUpdated {
            guild_id: guild.clone(),
            member: member(&kalas, "Kalas", &["9", "8", "7"]),
        })
        .await;
    assert!(
        asked(&admin, RequestKind::RoleLost, &kalas)
            .await
            .is_empty()
    );
    running
        .relay
        .on_event(GatewayEvent::MemberUpdated {
            guild_id: guild.clone(),
            member: member(&kalas, "Kalas", &["8"]),
        })
        .await;
    // A server no world uses is not asked about.
    running
        .relay
        .on_event(GatewayEvent::MemberUpdated {
            guild_id: quiet.clone(),
            member: member(&kalas, "Kalas", &[]),
        })
        .await;
    let reported = asked(&admin, RequestKind::RoleLost, &kalas).await;
    assert_eq!(
        reported,
        [json!({"member_discord_user_id": kalas, "member_role_ids": ["8"]})]
    );
    running.stop().await;
}

/// Research D13: roles and members reach the state row only for a server
/// where a world is registered; roles follow Discord's role events.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn roles_and_members_are_reported_only_where_a_world_is_registered() {
    let _turn = STATE_ROW.lock().await;
    let admin = admin().await;
    let (guild, quiet) = (snowflake(), snowflake());
    registered_in(&admin, &guild, &format!("c{}", Uuid::new_v4().simple())).await;
    let running = Running::start(RelayConfig::default()).await;
    for g in [&guild, &quiet] {
        running
            .relay
            .gateway()
            .set_members(g, vec![member("5", "Kalas", &["9"])]);
        running
            .relay
            .on_event(GatewayEvent::GuildAvailable(Guild {
                id: g.to_string(),
                name: "Tavern".into(),
                channels: vec![Channel {
                    id: "c1".into(),
                    name: "table".into(),
                }],
                roles: vec![Role {
                    id: "9".into(),
                    name: "Party".into(),
                }],
            }))
            .await;
    }
    running
        .relay
        .on_event(GatewayEvent::RoleUpdated {
            guild_id: guild.clone(),
            role: Role {
                id: "10".into(),
                name: "Players".into(),
            },
        })
        .await;
    running
        .relay
        .on_event(GatewayEvent::RoleRemoved {
            guild_id: guild.clone(),
            role_id: "9".into(),
        })
        .await;
    running.relay.heartbeat().await.unwrap();
    let guilds: serde_json::Value =
        sqlx::query_scalar("SELECT guilds FROM discord_companion_state WHERE id = 1")
            .fetch_one(&admin)
            .await
            .unwrap();
    let entry = |id: &str| {
        guilds
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == json!(id))
            .cloned()
            .unwrap()
    };
    let registered = entry(&guild);
    assert_eq!(
        registered["roles"],
        json!([{"id": "10", "name": "Players"}])
    );
    assert_eq!(
        registered["members"],
        json!([{"id": "5", "name": "Kalas", "role_ids": ["9"]}])
    );
    let other = entry(&quiet);
    assert_eq!(other.get("members"), None, "{other}");
    assert_eq!(other.get("roles"), None, "{other}");
    running.stop().await;
}
