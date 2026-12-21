//! Spec 123 US2 (T023): registering a world in a Discord server from the
//! app (the Connections page and the Game Master's assistant share these
//! functions). Discord's side is in `registration_discord_tests`.

use serde_json::json;
use uuid::Uuid;

use super::fixtures::{
    gm_world, guild, link, queued, registration_events, report, snowflake, with_feature,
};
use super::graphql::{register, unregister, world_connection};
use super::link_tests::code;
use super::registration::{Unregisterer, set_registrations_open};
use crate::test_support::{own_connection, test_app_state};

/// A Game Master with a linked account, their world, and a server the
/// companion reports them in, with two channels.
async fn ready() -> (
    Uuid,
    Uuid,
    thunderforge_discord_protocol::state::CompanionGuild,
) {
    let (gm, world) = gm_world();
    let discord = link(gm).await;
    let server = guild(&["table", "lobby"], &[&discord]);
    report(&server).await;
    (gm, world, server)
}

/// US2 scenario 1: a server the companion is not in offers the install
/// screen for that server, and refuses registering.
#[test]
fn a_server_without_the_companion_offers_to_invite_it() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world) = gm_world();
        link(gm).await;
        let elsewhere = snowflake();
        let view = world_connection(&state, gm, false, world, Some(&elsewhere))
            .await
            .unwrap();
        let server = view.server.expect("the server asked about");
        assert!(!server.installed);
        let install = server.install_url.expect("a client id is set");
        assert!(
            install.contains(&format!("guild_id={elsewhere}")),
            "{install}"
        );
        let refused = register(&state, gm, false, world, &elsewhere, &snowflake())
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_INSTALLED"));
        let refused = world_connection(&state, gm, false, world, Some("not-an-id"))
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVALID_DISCORD_ID"));
    });
}

/// US2 scenario 2: registered at once; the channel is told the world and
/// its Game Master; the page shows the server, channel and when.
#[test]
fn a_member_registers_at_once_and_the_channel_is_told() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, server) = ready().await;
        let channel = &server.channels[0];
        let view = register(&state, gm, false, world, &server.id, &channel.id)
            .await
            .unwrap();
        let registration = view.registration.expect("registered");
        assert_eq!(registration.guild_id, server.id);
        assert_eq!(registration.channel_id, channel.id);
        assert_eq!(registration.channel_name.as_deref(), Some("table"));
        assert_eq!(
            registration.server_name.as_deref(),
            Some(server.name.as_str())
        );
        assert!(registration.registered_by.is_some());
        assert!(!registration.broken);
        assert!(
            registration.post_choices.rolls && !registration.post_choices.sessions,
            "rolls only by default (owner, 2026-12-21)"
        );

        let told = queued(world).await;
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0].0.contains("speaks for the ThunderForge world"),
            "{told:?}"
        );
        assert!(
            told[0].0.contains("Everyone who can read this channel"),
            "{told:?}"
        );
        assert_eq!(
            registration_events(world).await,
            vec![json!({"state": "registered"})]
        );

        let mut conn = own_connection().await.unwrap();
        let name = sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", gm)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        assert!(told[0].0.contains(&name), "names the Game Master: {told:?}");
    });
}

/// US2 scenario 3: not a member, or not linked, is refused, and knowing
/// the server's id is not enough.
#[test]
fn a_game_master_who_is_not_a_member_or_not_linked_is_refused() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world) = gm_world();
        let server = guild(&["table"], &[]);
        report(&server).await;
        let channel = &server.channels[0].id;

        let refused = register(&state, gm, false, world, &server.id, channel)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_LINKED"));

        link(gm).await;
        let refused = register(&state, gm, false, world, &server.id, channel)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_IN_SERVER"));

        // A player of the world, linked and a member, may not either.
        let player = super::fixtures::user();
        crate::test_support::pg::insert_test_world_member(
            &mut crate::test_support::pg::test_db(),
            world,
            player,
            "Player",
        );
        let discord = link(player).await;
        let theirs = guild(&["table"], &[&discord]);
        report(&theirs).await;
        let refused = register(
            &state,
            player,
            false,
            world,
            &theirs.id,
            &theirs.channels[0].id,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
    });
}

/// US2 scenario 5: a world in one server is refused in another, told
/// which; in its own server it moves to the new channel.
#[test]
fn a_world_registered_elsewhere_is_refused_naming_the_server() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, first) = ready().await;
        register(&state, gm, false, world, &first.id, &first.channels[0].id)
            .await
            .unwrap();
        let discord = link_of(gm).await;
        let second = guild(&["table"], &[&discord]);
        report(&second).await;
        let refused = register(&state, gm, false, world, &second.id, &second.channels[0].id)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("WORLD_ELSEWHERE"));
        assert!(refused.message.contains(&first.name), "{}", refused.message);

        let moved = register(&state, gm, false, world, &first.id, &first.channels[1].id)
            .await
            .unwrap();
        assert_eq!(moved.registration.unwrap().channel_id, first.channels[1].id);
    });
}

async fn link_of(user_id: Uuid) -> String {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!(
        "SELECT discord_user_id FROM discord_links WHERE user_id = $1",
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

/// US2 scenario 6: a server hosts several worlds, one channel each.
#[test]
fn a_server_hosts_several_worlds_one_per_channel() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, first_world) = gm_world();
        let discord = link(gm).await;
        let second_world =
            crate::test_support::pg::insert_test_world(&mut crate::test_support::pg::test_db(), gm);
        let server = guild(&["one", "two"], &[&discord]);
        report(&server).await;
        register(
            &state,
            gm,
            false,
            first_world,
            &server.id,
            &server.channels[0].id,
        )
        .await
        .unwrap();
        let refused = register(
            &state,
            gm,
            false,
            second_world,
            &server.id,
            &server.channels[0].id,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("CHANNEL_TAKEN"));
        let view = world_connection(&state, gm, false, second_world, Some(&server.id))
            .await
            .unwrap();
        let channels = view.server.unwrap().channels;
        assert!(
            channels
                .iter()
                .any(|c| c.id == server.channels[0].id && c.taken)
        );
        register(
            &state,
            gm,
            false,
            second_world,
            &server.id,
            &server.channels[1].id,
        )
        .await
        .unwrap();
    });
}

/// US2 scenario 7, on the page: unregistered by the server's
/// administrators, the Game Master sees who and when.
#[test]
fn the_game_master_sees_that_the_server_administrators_unregistered_it() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, server) = ready().await;
        register(&state, gm, false, world, &server.id, &server.channels[0].id)
            .await
            .unwrap();
        let mut conn = own_connection().await.unwrap();
        super::registration::unregister(
            &mut conn,
            world,
            &Unregisterer::ServerAdministrator {
                guild_id: server.id.clone(),
                acting_as: None,
            },
        )
        .await
        .unwrap();
        drop(conn);
        let view = world_connection(&state, gm, false, world, None)
            .await
            .unwrap();
        assert_eq!(view.registration, None);
        let last = view.last_unregistered.expect("told");
        assert!(last.by_server_administrator);
        assert_eq!(last.guild_id, server.id);
    });
}

/// US2 scenario 8: closed registrations refuse new worlds; registered
/// worlds stay.
#[test]
fn closed_registrations_refuse_new_worlds_and_keep_the_rest() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, server) = ready().await;
        register(&state, gm, false, world, &server.id, &server.channels[0].id)
            .await
            .unwrap();
        let mut conn = own_connection().await.unwrap();
        set_registrations_open(&mut conn, &server.id, false)
            .await
            .unwrap();
        drop(conn);

        let other =
            crate::test_support::pg::insert_test_world(&mut crate::test_support::pg::test_db(), gm);
        let refused = register(&state, gm, false, other, &server.id, &server.channels[1].id)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("REGISTRATIONS_CLOSED"));
        let view = world_connection(&state, gm, false, world, None)
            .await
            .unwrap();
        assert!(view.registration.is_some(), "registered worlds stay");
        assert!(!view.server.unwrap().registrations_open);
    });
}

/// US2 scenario 9: unregistered at once, the channel told; the world's
/// choices come back in the same server, not in another.
#[test]
fn unregistering_tells_the_channel_and_keeps_choices_for_the_same_server() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, server) = ready().await;
        let channel = server.channels[0].id.clone();
        register(&state, gm, false, world, &server.id, &channel)
            .await
            .unwrap();
        let mut conn = own_connection().await.unwrap();
        sqlx::query!(
            "UPDATE discord_registrations SET post_choices = $2, role_loss = 'remove' WHERE world_id = $1",
            world,
            json!({"rolls": false, "sessions": true, "recaps": true, "joins": true}),
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO discord_role_limits (world_id, role_id, grants, self_join) VALUES ($1, $2, 'Player', true)",
            world,
            snowflake(),
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);

        let view = unregister(&state, gm, false, world).await.unwrap();
        assert_eq!(view.registration, None);
        assert!(!view.last_unregistered.unwrap().by_server_administrator);
        let told = queued(world).await;
        let farewell = told.last().unwrap();
        assert!(farewell.0.contains("no longer speaks"), "{told:?}");
        assert_eq!(
            farewell.1.as_deref(),
            Some(channel.as_str()),
            "to the channel itself"
        );
        assert_eq!(
            registration_events(world).await.last(),
            Some(&json!({"state": "unregistered"}))
        );

        let back = register(&state, gm, false, world, &server.id, &channel)
            .await
            .unwrap()
            .registration
            .unwrap();
        assert!(
            !back.post_choices.rolls && back.post_choices.joins,
            "choices kept"
        );
        assert_eq!(back.role_loss, "remove");
        let mut conn = own_connection().await.unwrap();
        let limits = sqlx::query_scalar!(
            "SELECT count(*) FROM discord_role_limits WHERE world_id = $1",
            world
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(limits, Some(1), "role limits kept");
        drop(conn);

        // In another server, they are dropped.
        unregister(&state, gm, false, world).await.unwrap();
        let discord = link_of(gm).await;
        let other = guild(&["table"], &[&discord]);
        report(&other).await;
        let fresh = register(&state, gm, false, world, &other.id, &other.channels[0].id)
            .await
            .unwrap()
            .registration
            .unwrap();
        assert!(fresh.post_choices.rolls && !fresh.post_choices.joins);
        assert_eq!(fresh.role_loss, "tell");
    });
}

/// Only the Game Master reads or unregisters the world's connection.
#[test]
fn a_player_reads_nothing_of_the_worlds_discord_connection() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, server) = ready().await;
        register(&state, gm, false, world, &server.id, &server.channels[0].id)
            .await
            .unwrap();
        let player = super::fixtures::user();
        crate::test_support::pg::insert_test_world_member(
            &mut crate::test_support::pg::test_db(),
            world,
            player,
            "Player",
        );
        let refused = world_connection(&state, player, false, world, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
        let refused = unregister(&state, player, false, world).await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
    });
}
