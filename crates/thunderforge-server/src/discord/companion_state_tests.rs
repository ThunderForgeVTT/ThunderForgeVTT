//! Spec 123 US1 (T020): the operator's view of the companion, from its
//! state row.

use chrono::{Duration, Utc};
use serde_json::json;
use thunderforge_discord_protocol::RefusalReason;

use super::companion::{CompanionState, read};
use super::fixtures::{ask_in_discord, gm_world, guild, link, report, snowflake, with_feature};
use super::graphql::{companion_status, status_of, world_connection};
use super::link_tests::code;
use crate::test_support::{own_connection, test_app_state};

fn seen(ago_seconds: i64) -> CompanionState {
    CompanionState::from_parts(
        Some(Utc::now() - Duration::seconds(ago_seconds)),
        Some("ThunderForge Companion".to_owned()),
        &json!([
            {"id": "111111111111111111", "name": "Crypt Crawlers"},
            {"id": "222222222222222222", "name": "Table Two"}
        ]),
        &json!({"companion": "missing_permissions"}),
    )
}

/// US1 scenario 1: with the feature off, no Discord option answers, in the
/// app or in Discord.
#[test]
fn with_the_feature_off_nothing_discord_answers() {
    with_feature(false, || async {
        let state = test_app_state();
        let (gm, world) = gm_world();
        let refused = companion_status(&state).await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("FEATURE_OFF"));
        let refused = world_connection(&state, gm, false, world, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("FEATURE_OFF"));
        let refused =
            super::graphql::register(&state, gm, false, world, &snowflake(), &snowflake())
                .await
                .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("FEATURE_OFF"));
    });
}

/// US1 scenario 1, in Discord: every command is refused `feature_off`.
#[tokio::test]
async fn with_the_feature_off_every_command_is_refused() {
    let (gm, _) = gm_world();
    let discord = link(gm).await;
    let id = uuid::Uuid::now_v7();
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
         VALUES ($1, $2, 'list_worlds', $3, $4, $5, '{\"manage_server\": true}')",
        id,
        format!("test-{}", id.simple()),
        discord,
        snowflake(),
        snowflake(),
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    super::requests::decide_one(&test_app_state(), Some(false), Some(id))
        .await
        .unwrap();
    let mut conn = own_connection().await.unwrap();
    let outcome: thunderforge_discord_protocol::Outcome = serde_json::from_value(
        sqlx::query_scalar!("SELECT outcome FROM discord_requests WHERE id = $1", id)
            .fetch_one(&mut *conn)
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(outcome.reason, Some(RefusalReason::FeatureOff));
    // The feature on, the same command is decided.
    let on = ask_in_discord(
        "list_worlds",
        &discord,
        &snowflake(),
        &snowflake(),
        json!({"manage_server": true}),
    )
    .await;
    assert_eq!(on.reason, None, "{on:?}");
}

/// US1 scenario 2: running, the card shows connected, the application's
/// name and how many servers installed it.
#[test]
fn a_running_companion_shows_connected_with_its_name_and_servers() {
    let status = status_of(&seen(5), Utc::now(), Some("123456789012345678"), true);
    assert!(status.connected);
    assert_eq!(status.offline_since, None);
    assert_eq!(
        status.application_name.as_deref(),
        Some("ThunderForge Companion")
    );
    assert_eq!(status.server_count, 2);
    assert_eq!(status.servers[0].name, "Crypt Crawlers");
    let install = status.install_url.unwrap();
    assert!(
        install.contains("client_id=123456789012345678"),
        "{install}"
    );
    assert!(install.contains("permissions=3072"), "{install}");
}

/// US1 scenario 3: stopped, the card shows offline and since when; a
/// world's Discord options say so instead of failing on use.
#[tokio::test]
async fn a_stopped_companion_shows_offline_since_its_last_heartbeat() {
    let companion = seen(120);
    let status = status_of(&companion, Utc::now(), None, false);
    assert!(!status.connected);
    assert_eq!(status.offline_since, companion.last_seen_at);
    assert_eq!(status.install_url, None, "no client id, no install link");
    assert!(!status.link_configured);

    let (gm, world) = gm_world();
    let discord = link(gm).await;
    let server = guild(&["table"], &[&discord]);
    let mut conn = own_connection().await.unwrap();
    let refused = super::registration::register_seen(
        &mut conn,
        &super::registration::Registering {
            user_id: gm,
            is_admin: false,
            world_id: world,
            guild_id: &server.id,
            channel_id: &server.channels[0].id,
            membership: super::registration::Membership::Companion,
        },
        &companion,
        Utc::now(),
    )
    .await;
    assert!(
        matches!(
            refused,
            Err(super::registration::Failure::Refused(
                super::registration::Refused::CompanionOffline
            ))
        ),
        "{refused:?}"
    );
}

/// US1 scenario 4: an error is reported by a fixed reason, never a
/// credential.
#[test]
fn an_error_is_reported_by_its_fixed_reason() {
    let status = status_of(&seen(5), Utc::now(), None, true);
    assert_eq!(status.errors.len(), 1);
    assert_eq!(status.errors[0].scope, "companion");
    assert_eq!(status.errors[0].reason, "missing_permissions");
}

/// The card reads what the companion wrote.
#[tokio::test]
async fn the_state_row_is_read_as_the_companion_wrote_it() {
    let server = guild(&["table", "lobby"], &[]);
    report(&server).await;
    let mut conn = own_connection().await.unwrap();
    let companion = read(&mut conn).await.unwrap();
    assert!(companion.connected_at(Utc::now()));
    let seen = companion.guild(&server.id).expect("reported");
    assert_eq!(seen.name, server.name);
    assert_eq!(seen.channels.len(), 2);
}
