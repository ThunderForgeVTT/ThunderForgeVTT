//! Spec 123 US4 (T033): a Game Master invites a member of the world's
//! Discord server, from the app (the Connections page) and from Discord
//! (`/thunderforge invite`); the member joins through the button.
//!
//! The companion is not running: its report of the server is written as it
//! writes it (`fixtures::report`), and its requests are asked and decided as
//! it asks them (`fixtures::ask_in_discord`).

use serde_json::{Value, json};
use thunderforge_discord_protocol::OutcomeResult;
use thunderforge_discord_protocol::state::{CompanionGuild, CompanionMember, CompanionRole};
use uuid::Uuid;

use super::fixtures::{
    ask_in_discord, gm_world, guild, link, report, snowflake, user, with_feature,
};
use super::graphql::register;
use super::invites::{
    DEFAULT_EXPIRY_HOURS, guild_members, invites_sent, join, link_for, preview, revoke_invite,
    send_invite,
};
use super::link_tests::code;
use super::role_limits::Grant;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_world_member, test_db,
};
use crate::test_support::{own_connection, test_app_state};

/// A member of a server, as the companion reports it.
pub(super) fn member(name: &str, roles: &[&str]) -> CompanionMember {
    CompanionMember {
        id: snowflake(),
        name: name.to_owned(),
        role_ids: roles.iter().map(|r| (*r).to_owned()).collect(),
    }
}

/// A Game Master with a linked account and their world, registered in a
/// server the companion reports with `members` and `roles`. The server.
pub(super) async fn registered_with(
    members: Vec<CompanionMember>,
    roles: Vec<CompanionRole>,
) -> (Uuid, Uuid, CompanionGuild) {
    let (gm, world) = gm_world();
    let discord = link(gm).await;
    let mut server = guild(&["table"], &[&discord]);
    server.members = members;
    server.roles = roles;
    report(&server).await;
    register(
        &test_app_state(),
        gm,
        false,
        world,
        &server.id,
        &server.channels[0].id,
    )
    .await
    .expect("registered");
    (gm, world, server)
}

/// The companion now also reports `member` in `world`'s server.
pub(super) async fn add_member(world: Uuid, member: CompanionMember) {
    let mut conn = own_connection().await.unwrap();
    let guild_id = sqlx::query_scalar!(
        "SELECT guild_id FROM discord_registrations WHERE world_id = $1",
        world
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let mut reported = super::companion::read(&mut conn)
        .await
        .unwrap()
        .guild(&guild_id)
        .cloned()
        .expect("reported");
    drop(conn);
    reported.members.retain(|m| m.id != member.id);
    reported.members.push(member);
    report(&reported).await;
}

/// An open player character in `world`, named `label`.
pub(super) fn open_character(world: Uuid, gm: Uuid, label: &str) -> Uuid {
    let mut db = test_db();
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = insert_test_actor(&mut db, world, scene, gm);
    let label = label.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actors SET is_npc = false, available_for_claim = true, label = $2
                 WHERE id = $1",
                actor,
                label
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
    actor
}

/// The token at the end of an invite's link.
pub(super) fn token_of(link: &str) -> String {
    link.rsplit('/').next().unwrap().to_owned()
}

/// The direct messages queued for `recipient`: (text, link).
async fn direct_messages(recipient: &str) -> Vec<(String, Option<String>)> {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "SELECT text FROM discord_posts WHERE recipient_discord_user_id = $1 AND kind = 'invite'
         ORDER BY id",
        recipient
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| {
        (
            r.text["content"].as_str().unwrap_or_default().to_owned(),
            r.text
                .get("link")
                .and_then(Value::as_str)
                .map(str::to_owned),
        )
    })
    .collect()
}

async fn role_in(world: Uuid, user_id: Uuid) -> Option<String> {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!(
        "SELECT role FROM world_members WHERE world_id = $1 AND user_id = $2",
        world,
        user_id
    )
    .fetch_optional(&mut *conn)
    .await
    .unwrap()
}

async fn invite_state(id: Uuid) -> String {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!("SELECT state FROM discord_invites WHERE id = $1", id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn name_of(user_id: Uuid) -> String {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", user_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

#[test]
fn the_link_is_whole_when_the_public_address_is_known() {
    assert_eq!(
        link_for(Some("https://play.example.org/"), "abc"),
        "https://play.example.org/join/discord/abc"
    );
    assert_eq!(link_for(None, "abc"), "/join/discord/abc");
    assert_eq!(link_for(Some("  "), "abc"), "/join/discord/abc");
}

/// FR-041a: a Discord invite is not a world link (spec 088): sign-in from it
/// follows the instance's own sign-up policy, so on an open instance a new
/// person may make an account, and on an invite-only one they may not.
#[test]
fn a_discord_invite_follows_the_instances_sign_up_policy() {
    use crate::auth::world_link_sign_in::is_world_link_return;
    assert!(is_world_link_return(Some("/join/ABC123")), "a world link");
    assert!(!is_world_link_return(Some("/join/discord/abc")));
    assert!(!is_world_link_return(Some(
        "https://vtt.example.org/join/discord/abc"
    )));
}

/// US4 scenario 1: the member gets a direct message naming the world and
/// the inviting Game Master, with a button that is theirs alone.
#[test]
fn an_invite_is_a_direct_message_with_a_button_for_that_member_alone() {
    with_feature(true, || async {
        let state = test_app_state();
        let kalas = member("Kalas", &[]);
        let (gm, world, _) = registered_with(vec![kalas.clone()], vec![]).await;
        let sent = send_invite(&state, gm, false, world, &kalas.id, None, false, None)
            .await
            .expect("sent");
        assert!(sent.link.starts_with("/join/discord/"), "{}", sent.link);
        let token = token_of(&sent.link);
        assert!(token.len() >= 32, "a long random secret: {token}");
        assert_eq!(sent.invite.discord_user_id, kalas.id);
        assert_eq!(sent.invite.state, "sent");
        assert_eq!(sent.invite.role, Grant::Player);
        assert_eq!(sent.invite.member_name.as_deref(), Some("Kalas"));
        let hours = (sent.invite.expires_at - chrono::Utc::now()).num_hours();
        assert!(
            (DEFAULT_EXPIRY_HOURS - 1..=DEFAULT_EXPIRY_HOURS).contains(&hours),
            "seven days: {hours}"
        );

        let dms = direct_messages(&kalas.id).await;
        assert_eq!(dms.len(), 1, "{dms:?}");
        let (text, button) = &dms[0];
        let world_name = {
            let mut conn = own_connection().await.unwrap();
            sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world)
                .fetch_one(&mut *conn)
                .await
                .unwrap()
        };
        assert!(text.contains(&world_name), "names the world: {text}");
        assert!(text.contains(&name_of(gm).await), "names the GM: {text}");
        assert_eq!(button.as_deref(), Some(sent.link.as_str()));

        // Only its hash is kept.
        let mut conn = own_connection().await.unwrap();
        let stored: Vec<u8> = sqlx::query_scalar!(
            "SELECT token_hash FROM discord_invites WHERE id = $1",
            sent.invite.id
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_ne!(stored, token.as_bytes());

        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, sent.invite.id);
    });
}

/// US4 scenario 7: a world not registered in Discord is told to connect it
/// first; and only the Game Master invites.
#[test]
fn an_unregistered_world_is_told_to_connect_first_and_only_the_gm_invites() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world) = gm_world();
        let refused = send_invite(&state, gm, false, world, &snowflake(), None, false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_REGISTERED"));

        let kalas = member("Kalas", &[]);
        let (_, world, _) = registered_with(vec![kalas.clone()], vec![]).await;
        let player = user();
        insert_test_world_member(&mut test_db(), world, player, "TrustedPlayer");
        let refused = send_invite(&state, player, false, world, &kalas.id, None, false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
        let refused = guild_members(&state, player, false, world, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
    });
}

/// The companion shares only the world's server with the member (spec
/// Assumptions): someone the companion does not report there is refused.
#[test]
fn only_a_member_of_the_worlds_server_is_invited() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, _) = registered_with(vec![member("Kalas", &[])], vec![]).await;
        let refused = send_invite(&state, gm, false, world, &snowflake(), None, false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_IN_SERVER"));
    });
}

/// US4 scenario 6: undeliverable: the Game Master is told, and has the link
/// to pass on.
#[test]
fn an_undeliverable_message_tells_the_gm_who_keeps_the_link() {
    with_feature(true, || async {
        let state = test_app_state();
        let kalas = member("Kalas", &[]);
        let (gm, world, server) = registered_with(vec![kalas.clone()], vec![]).await;
        let sent = send_invite(&state, gm, false, world, &kalas.id, None, false, None)
            .await
            .unwrap();
        let post_id = {
            let mut conn = own_connection().await.unwrap();
            sqlx::query_scalar!(
                "SELECT id FROM discord_posts WHERE recipient_discord_user_id = $1",
                kalas.id
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap()
        };
        // Someone else's undeliverable report changes nothing.
        let other = ask_in_discord(
            "dm_undeliverable",
            &snowflake(),
            &server.id,
            &server.channels[0].id,
            json!({"post_id": post_id}),
        )
        .await;
        assert_eq!(other.result, OutcomeResult::Refused);
        assert_eq!(invite_state(sent.invite.id).await, "sent");

        let told = ask_in_discord(
            "dm_undeliverable",
            &kalas.id,
            &server.id,
            &server.channels[0].id,
            json!({"post_id": post_id}),
        )
        .await;
        assert_eq!(told.result, OutcomeResult::Done, "{told:?}");
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(listed[0].state, "undeliverable");
        // The link still works: undeliverable is not unusable.
        let joiner = user();
        join(&state, joiner, &token_of(&sent.link))
            .await
            .expect("the link passed on another way");
    });
}

/// US4 scenario 5 and spec 027: joining burns the invite in the joining
/// transaction; a refused join burns nothing; a used, withdrawn or expired
/// invite says why.
#[test]
fn joining_burns_the_invite_and_nothing_else_does() {
    with_feature(true, || async {
        let state = test_app_state();
        let kalas = member("Kalas", &[]);
        let (gm, world, _) = registered_with(vec![kalas.clone()], vec![]).await;
        let sent = send_invite(&state, gm, false, world, &kalas.id, None, false, None)
            .await
            .unwrap();
        let token = token_of(&sent.link);

        // Looking at it, or being refused, uses nothing.
        let joiner = user();
        let seen = preview(&state, joiner, &token).await.unwrap();
        assert_eq!(seen.world_id, world);
        assert_eq!(seen.state, "usable");
        assert!(!seen.already_member);
        assert_eq!(seen.invited_by.as_deref(), Some(name_of(gm).await.as_str()));
        let refused = join(&state, gm, &token).await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("ALREADY_MEMBER"));
        {
            let mut conn = own_connection().await.unwrap();
            sqlx::query!(
                "INSERT INTO world_play_pauses (id, world_id, world_name, paused_by, paused_by_name,
                     grounds, created_by, updated_by)
                 VALUES ($1, $2, 'w', $3, 'gm', 'test', $3, $3)",
                Uuid::now_v7(),
                world,
                gm
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        assert!(join(&state, joiner, &token).await.is_err(), "paused");
        assert_eq!(invite_state(sent.invite.id).await, "sent");
        assert_eq!(role_in(world, joiner).await, None);
        {
            let mut conn = own_connection().await.unwrap();
            sqlx::query!(
                "UPDATE world_play_pauses SET lifted_at = now(), lifted_by = $2,
                     lifted_by_name = 'gm', lift_grounds = 'test'
                 WHERE world_id = $1",
                world,
                gm
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }

        let joined = join(&state, joiner, &token).await.expect("joined");
        assert_eq!(joined.world_id, world);
        assert_eq!(joined.role, Grant::Player);
        assert_eq!(role_in(world, joiner).await.as_deref(), Some("Player"));
        assert_eq!(invite_state(sent.invite.id).await, "used");
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(listed[0].used_by_user_id, Some(joiner));
        assert!(listed[0].still_member);

        // Used: a second person is refused, and told why.
        let second = user();
        let refused = join(&state, second, &token).await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVITE_USED"));
        assert_eq!(preview(&state, second, &token).await.unwrap().state, "used");

        // Withdrawn, and expired.
        let other = member("Mira", &[]);
        add_member(world, other.clone()).await;
        let withdrawn = send_invite(&state, gm, false, world, &other.id, None, false, None)
            .await
            .unwrap();
        assert!(
            revoke_invite(&state, gm, false, withdrawn.invite.id)
                .await
                .unwrap()
        );
        let refused = join(&state, user(), &token_of(&withdrawn.link))
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVITE_REVOKED"));

        let short = send_invite(&state, gm, false, world, &other.id, None, false, Some(1))
            .await
            .unwrap();
        {
            let mut conn = own_connection().await.unwrap();
            sqlx::query!(
                "UPDATE discord_invites SET expires_at = now() - interval '1 minute' WHERE id = $1",
                short.invite.id
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        let refused = join(&state, user(), &token_of(&short.link))
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVITE_EXPIRED"));
        let refused = send_invite(&state, gm, false, world, &other.id, None, false, Some(169))
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVALID_EXPIRY"));

        let refused = join(&state, user(), "not-a-token").await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVITE_UNKNOWN"));
    });
}

/// US4: the role granted is Player, or Trusted Player when the Game Master
/// says so.
#[test]
fn the_role_granted_is_player_or_trusted_player() {
    with_feature(true, || async {
        let state = test_app_state();
        let kalas = member("Kalas", &[]);
        let (gm, world, _) = registered_with(vec![kalas.clone()], vec![]).await;
        let sent = send_invite(&state, gm, false, world, &kalas.id, None, true, None)
            .await
            .unwrap();
        assert_eq!(sent.invite.role, Grant::TrustedPlayer);
        let joiner = user();
        let joined = join(&state, joiner, &token_of(&sent.link)).await.unwrap();
        assert_eq!(joined.role, Grant::TrustedPlayer);
        assert_eq!(
            role_in(world, joiner).await.as_deref(),
            Some("TrustedPlayer")
        );
    });
}

/// US4 scenario 2 (FR-043): the offered character comes back with the join
/// while it is still open; claimed meanwhile, it does not. Only an open
/// character can be offered.
#[test]
fn the_offered_character_is_preselected_while_open() {
    with_feature(true, || async {
        let state = test_app_state();
        let (kalas, mira) = (member("Kalas", &[]), member("Mira", &[]));
        let (gm, world, _) = registered_with(vec![kalas.clone(), mira.clone()], vec![]).await;
        let hero = open_character(world, gm, "Hero");
        let sent = send_invite(&state, gm, false, world, &kalas.id, Some(hero), false, None)
            .await
            .unwrap();
        assert_eq!(sent.invite.offered_actor_name.as_deref(), Some("Hero"));
        let dms = direct_messages(&kalas.id).await;
        assert!(dms[0].0.contains("Hero"), "the message names it: {dms:?}");
        let joiner = user();
        let seen = preview(&state, joiner, &token_of(&sent.link))
            .await
            .unwrap();
        assert_eq!(seen.offered_actor_id, Some(hero));
        let joined = join(&state, joiner, &token_of(&sent.link)).await.unwrap();
        assert_eq!(joined.offered_actor_id, Some(hero));

        // Offered again to someone else, then claimed by the first: not
        // reserved (FR-043), so the second sees the others.
        let again = send_invite(&state, gm, false, world, &mira.id, Some(hero), false, None)
            .await
            .unwrap();
        crate::graphql::mutations_actor_claims::claim_actor_impl(&state, joiner, world, hero)
            .await
            .expect("claimed");
        let second = user();
        let joined = join(&state, second, &token_of(&again.link)).await.unwrap();
        assert_eq!(joined.offered_actor_id, None);

        // A character not open to claim cannot be offered.
        let refused = send_invite(&state, gm, false, world, &mira.id, Some(hero), false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_OPEN_CHARACTER"));
    });
}

/// US4 scenarios 3 and 4 (FR-042): joining with the Discord account the
/// invite was sent to links it; with another account, linking is offered.
#[test]
fn joining_with_the_invited_discord_account_links_it() {
    with_feature(true, || async {
        let state = test_app_state();
        let (kalas, mira) = (member("Kalas", &[]), member("Mira", &[]));
        let (gm, world, _) = registered_with(vec![kalas.clone(), mira.clone()], vec![]).await;

        // Kalas signed in with Discord (a sign-in identity), not yet linked.
        let joiner = user();
        {
            let mut conn = own_connection().await.unwrap();
            let provider = sqlx::query_scalar!(
                "INSERT INTO oauth_providers (id, provider_key, display_name, authorization_url,
                     token_url, scopes)
                 VALUES ($1, 'discord', 'Discord', 'https://discord.com/oauth2/authorize',
                     'https://discord.com/api/oauth2/token', ARRAY['identify'])
                 ON CONFLICT (provider_key) DO UPDATE SET provider_key = EXCLUDED.provider_key
                 RETURNING id",
                Uuid::now_v7()
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            sqlx::query!(
                "INSERT INTO user_oauth_accounts (id, user_id, provider_id, provider_user_id)
                 VALUES ($1, $2, $3, $4)",
                Uuid::now_v7(),
                joiner,
                provider,
                kalas.id
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        let sent = send_invite(&state, gm, false, world, &kalas.id, None, false, None)
            .await
            .unwrap();
        let joined = join(&state, joiner, &token_of(&sent.link)).await.unwrap();
        assert!(joined.discord_linked);
        assert!(!joined.link_offered);
        let mut conn = own_connection().await.unwrap();
        let linked = sqlx::query_scalar!(
            "SELECT discord_user_id FROM discord_links WHERE user_id = $1",
            joiner
        )
        .fetch_optional(&mut *conn)
        .await
        .unwrap();
        assert_eq!(linked.as_deref(), Some(kalas.id.as_str()));
        drop(conn);

        // Someone else follows Mira's button: they join, linking offered.
        let sent = send_invite(&state, gm, false, world, &mira.id, None, false, None)
            .await
            .unwrap();
        let other = user();
        let joined = join(&state, other, &token_of(&sent.link)).await.unwrap();
        assert!(!joined.discord_linked);
        assert!(joined.link_offered);
        assert_eq!(role_in(world, other).await.as_deref(), Some("Player"));
    });
}

/// US4 scenario 8 and the picker: the members the companion reports, by
/// name.
#[test]
fn the_picker_offers_the_servers_members_by_name() {
    with_feature(true, || async {
        let state = test_app_state();
        let (kalas, mira) = (member("Kalas", &[]), member("Mira", &[]));
        let (gm, world, _) = registered_with(vec![kalas.clone(), mira.clone()], vec![]).await;
        let all = guild_members(&state, gm, false, world, None).await.unwrap();
        let names: Vec<_> = all.iter().map(|m| m.display_name.as_str()).collect();
        assert_eq!(names, ["Kalas", "Mira"]);
        let found = guild_members(&state, gm, false, world, Some("mir"))
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].discord_user_id, mira.id);
    });
}

/// US4 from Discord: `/thunderforge invite @member [character] [trusted]` in
/// the world's channel, by its linked Game Master; the reply holds the link.
#[test]
fn a_game_master_invites_from_discord() {
    with_feature(true, || async {
        let state = test_app_state();
        let kalas = member("Kalas", &[]);
        let (gm, world, server) = registered_with(vec![], vec![]).await;
        let hero = open_character(world, gm, "Hero");
        let gm_discord = {
            let mut conn = own_connection().await.unwrap();
            sqlx::query_scalar!(
                "SELECT discord_user_id FROM discord_links WHERE user_id = $1",
                gm
            )
            .fetch_one(&mut *conn)
            .await
            .unwrap()
        };
        let channel = &server.channels[0].id;
        let outcome = ask_in_discord(
            "invite",
            &gm_discord,
            &server.id,
            channel,
            json!({"member_discord_user_id": kalas.id, "character": "hero", "trusted": true}),
        )
        .await;
        assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
        assert!(outcome.ephemeral);
        assert!(outcome.text.contains("/join/discord/"), "{}", outcome.text);
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(listed[0].discord_user_id, kalas.id);
        assert_eq!(listed[0].offered_actor_id, Some(hero));
        assert_eq!(listed[0].role, Grant::TrustedPlayer);
        assert_eq!(direct_messages(&kalas.id).await.len(), 1);

        // Not the Game Master; a channel no world uses; no such character.
        let stranger = link(user()).await;
        let refused = ask_in_discord(
            "invite",
            &stranger,
            &server.id,
            channel,
            json!({"member_discord_user_id": kalas.id}),
        )
        .await;
        assert_eq!(refused.result, OutcomeResult::Refused);
        assert_eq!(
            refused.reason,
            Some(thunderforge_discord_protocol::RefusalReason::NotGameMaster)
        );
        let refused = ask_in_discord(
            "invite",
            &gm_discord,
            &server.id,
            &snowflake(),
            json!({"member_discord_user_id": kalas.id}),
        )
        .await;
        assert_eq!(
            refused.reason,
            Some(thunderforge_discord_protocol::RefusalReason::ChannelNotBound)
        );
        let refused = ask_in_discord(
            "invite",
            &gm_discord,
            &server.id,
            channel,
            json!({"member_discord_user_id": kalas.id, "character": "Nobody"}),
        )
        .await;
        assert_eq!(refused.result, OutcomeResult::Refused);
        assert!(refused.text.contains("Nobody"), "{}", refused.text);
    });
}

/// FR-001: with the feature off, none of it is there.
#[test]
fn with_the_feature_off_nothing_is_offered() {
    with_feature(false, || async {
        let state = test_app_state();
        let (gm, world) = gm_world();
        for refused in [
            send_invite(&state, gm, false, world, &snowflake(), None, false, None)
                .await
                .map(|_| ())
                .unwrap_err(),
            guild_members(&state, gm, false, world, None)
                .await
                .map(|_| ())
                .unwrap_err(),
            preview(&state, gm, "x").await.map(|_| ()).unwrap_err(),
        ] {
            assert_eq!(code(&refused).as_deref(), Some("FEATURE_OFF"));
        }
    });
}
