//! Spec 123 US2 (T023), asked in Discord: the requests the companion
//! writes for `/thunderforge register|unregister|worlds|registrations`,
//! decided by the server.

use serde_json::json;
use thunderforge_discord_protocol::{OutcomeResult, RefusalReason};
use uuid::Uuid;

use super::fixtures::{ask_in_discord, gm_world, link, queued, snowflake};
use super::registration::{registration_of, registrations_open};
use crate::test_support::own_connection;

async fn name_of(world: Uuid) -> String {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

/// A linked Game Master registers their world, by name, in a channel.
async fn registered_from_discord() -> (Uuid, String, String, String, String) {
    let (gm, world) = gm_world();
    let discord = link(gm).await;
    let (guild, channel) = (snowflake(), snowflake());
    let name = name_of(world).await;
    let outcome = ask_in_discord(
        "register",
        &discord,
        &guild,
        &channel,
        json!({"world": name.to_uppercase()}),
    )
    .await;
    assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
    (world, discord, guild, channel, name)
}

/// US2 scenario 4: registering in Discord is the same as on the page.
#[tokio::test]
async fn a_linked_game_master_registers_from_discord() {
    let (world, _, guild, channel, _) = registered_from_discord().await;
    let mut conn = own_connection().await.unwrap();
    let registration = registration_of(&mut conn, world).await.unwrap().unwrap();
    assert_eq!(
        (registration.guild_id, registration.channel_id),
        (guild, channel)
    );
    drop(conn);
    let told = queued(world).await;
    assert!(
        told[0].0.contains("speaks for the ThunderForge world"),
        "{told:?}"
    );
}

/// A world they do not run, by name, is refused as theirs to register.
#[tokio::test]
async fn a_world_they_do_not_run_is_refused() {
    let (_, world) = gm_world();
    let stranger = super::fixtures::user();
    let discord = link(stranger).await;
    let outcome = ask_in_discord(
        "register",
        &discord,
        &snowflake(),
        &snowflake(),
        json!({"world": name_of(world).await}),
    )
    .await;
    assert_eq!(outcome.reason, Some(RefusalReason::NotGameMaster));
}

/// US2 scenario 7: a server administrator lists the worlds (name, channel,
/// Game Master) and unregisters one at once; someone without Manage Server
/// may do neither.
#[tokio::test]
async fn a_server_administrator_lists_and_unregisters_worlds() {
    let (world, _, guild, channel, name) = registered_from_discord().await;
    let admin = snowflake();

    let refused = ask_in_discord("list_worlds", &admin, &guild, &snowflake(), json!({})).await;
    assert_eq!(refused.reason, Some(RefusalReason::NotServerAdministrator));

    let listed = ask_in_discord(
        "list_worlds",
        &admin,
        &guild,
        &snowflake(),
        json!({"manage_server": true}),
    )
    .await;
    assert!(listed.text.contains(&name), "{}", listed.text);
    assert!(
        listed.text.contains(&format!("<#{channel}>")),
        "{}",
        listed.text
    );
    assert!(listed.text.contains("Game Master"), "{}", listed.text);

    let refused = ask_in_discord(
        "unregister",
        &admin,
        &guild,
        &channel,
        json!({"manage_server": false}),
    )
    .await;
    assert_eq!(refused.result, OutcomeResult::Refused);
    let done = ask_in_discord(
        "unregister",
        &admin,
        &guild,
        &snowflake(),
        json!({"world": name, "manage_server": true}),
    )
    .await;
    assert_eq!(done.result, OutcomeResult::Done, "{done:?}");
    let mut conn = own_connection().await.unwrap();
    assert_eq!(registration_of(&mut conn, world).await.unwrap(), None);
    let by = sqlx::query_scalar!(
        "SELECT unregistered_by FROM discord_world_memory WHERE world_id = $1",
        world
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(by.as_deref(), Some("server_administrator"));
}

/// US2 scenario 8: closed in Discord, a new registration is refused; the
/// registered world stays; opened again, it is allowed.
#[tokio::test]
async fn a_server_administrator_closes_and_opens_registrations() {
    let (world, _, guild, _, _) = registered_from_discord().await;
    let admin = snowflake();
    let closed = ask_in_discord(
        "close_registrations",
        &admin,
        &guild,
        &snowflake(),
        json!({"manage_server": true}),
    )
    .await;
    assert_eq!(closed.result, OutcomeResult::Done);
    let mut conn = own_connection().await.unwrap();
    assert!(!registrations_open(&mut conn, &guild).await.unwrap());
    drop(conn);

    let (gm, other) = gm_world();
    let discord = link(gm).await;
    let refused = ask_in_discord(
        "register",
        &discord,
        &guild,
        &snowflake(),
        json!({"world": name_of(other).await}),
    )
    .await;
    assert_eq!(refused.reason, Some(RefusalReason::RegistrationsClosed));
    let mut conn = own_connection().await.unwrap();
    assert!(registration_of(&mut conn, world).await.unwrap().is_some());
    drop(conn);

    ask_in_discord(
        "open_registrations",
        &admin,
        &guild,
        &snowflake(),
        json!({"manage_server": true}),
    )
    .await;
    let allowed = ask_in_discord(
        "register",
        &discord,
        &guild,
        &snowflake(),
        json!({"world": name_of(other).await}),
    )
    .await;
    assert_eq!(allowed.result, OutcomeResult::Done, "{allowed:?}");
}

/// US2 scenario 9, in Discord: the Game Master unregisters the channel's
/// world; the channel is told.
#[tokio::test]
async fn the_game_master_unregisters_in_discord() {
    let (world, discord, guild, channel, _) = registered_from_discord().await;
    let done = ask_in_discord("unregister", &discord, &guild, &channel, json!({})).await;
    assert_eq!(done.result, OutcomeResult::Done, "{done:?}");
    let mut conn = own_connection().await.unwrap();
    assert_eq!(registration_of(&mut conn, world).await.unwrap(), None);
    drop(conn);
    let told = queued(world).await;
    assert_eq!(told.last().unwrap().1.as_deref(), Some(channel.as_str()));

    let again = ask_in_discord("unregister", &discord, &guild, &channel, json!({})).await;
    assert_eq!(again.reason, Some(RefusalReason::ChannelNotBound));
}

/// US2 scenario 5, in Discord: registered in one server, refused in
/// another.
#[tokio::test]
async fn a_world_registered_elsewhere_is_refused_in_discord() {
    let (_, discord, _, _, name) = registered_from_discord().await;
    let outcome = ask_in_discord(
        "register",
        &discord,
        &snowflake(),
        &snowflake(),
        json!({"world": name}),
    )
    .await;
    assert_eq!(outcome.reason, Some(RefusalReason::WorldElsewhere));
}
