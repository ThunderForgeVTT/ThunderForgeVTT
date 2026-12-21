//! Spec 123 US5 (T037): Discord roles limit who may be invited, and what
//! becomes of a member who loses the role they joined through.

use serde_json::json;
use thunderforge_discord_protocol::state::CompanionRole;
use thunderforge_discord_protocol::{OutcomeResult, RefusalReason, RoleLossChoice};
use uuid::Uuid;

use super::fixtures::{ask_in_discord, gm_world, link, snowflake, user, with_feature};
use super::invite_tests::{member, open_character, registered_with, token_of};
use super::invites::{guild_members, invites_sent, join, send_invite};
use super::link_tests::code;
use super::role_limits::{
    Admission, Grant, RoleLimit, admit, clear_limit, dismiss_role_loss, role_limits, role_lost,
    set_limit, set_role_loss,
};
use crate::test_support::pg::{insert_test_world_member, test_db};
use crate::test_support::{own_connection, test_app_state};

fn role(name: &str) -> CompanionRole {
    CompanionRole {
        id: snowflake(),
        name: name.to_owned(),
    }
}

fn limit(role_id: &str, grants: Grant, self_join: bool) -> RoleLimit {
    RoleLimit {
        role_id: role_id.to_owned(),
        grants,
        self_join,
    }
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

#[test]
fn admission_follows_the_members_roles() {
    let party = "1".to_owned();
    let trusted = "2".to_owned();
    let other = "3".to_owned();
    // No limits: anyone may be invited; nobody joins by themselves.
    assert_eq!(admit(&[], &[], false), Admission::Open);
    assert_eq!(admit(&[], &[party.clone()], true), Admission::NotAllowed);

    let limits = [
        limit(&party, Grant::Player, true),
        limit(&trusted, Grant::TrustedPlayer, false),
    ];
    assert_eq!(
        admit(&limits, std::slice::from_ref(&other), false),
        Admission::NotAllowed
    );
    assert_eq!(
        admit(&limits, std::slice::from_ref(&party), false),
        Admission::Through {
            role_id: party.clone(),
            grants: Grant::Player
        }
    );
    // Of several, the one granting most.
    assert_eq!(
        admit(&limits, &[party.clone(), trusted.clone()], false),
        Admission::Through {
            role_id: trusted.clone(),
            grants: Grant::TrustedPlayer
        }
    );
    // Self-join: only through a self-join role.
    assert_eq!(
        admit(&limits, std::slice::from_ref(&trusted), true),
        Admission::NotAllowed
    );
    assert_eq!(
        admit(&limits, &[party.clone(), trusted.clone()], true),
        Admission::Through {
            role_id: party,
            grants: Grant::Player
        }
    );
}

/// No role binding can grant Game Master (FR-036).
#[test]
fn no_grant_is_game_master() {
    assert_eq!(Grant::parse("GM"), None);
    assert_eq!(Grant::parse("Owner"), None);
    assert_eq!(Grant::parse("TrustedPlayer"), Some(Grant::TrustedPlayer));
    with_feature(true, || async {
        let state = test_app_state();
        let party = role("Party");
        let (gm, world, _) = registered_with(vec![], vec![party.clone()]).await;
        for grants in ["GM", "Owner", "Game Master"] {
            let refused = set_limit(&state, gm, false, world, &party.id, grants, false)
                .await
                .unwrap_err();
            assert_eq!(code(&refused).as_deref(), Some("INVALID_GRANT"), "{grants}");
        }
        let refused = set_limit(&state, gm, false, world, "not-an-id", "Player", false)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("INVALID_DISCORD_ID"));
    });
}

/// US5 scenarios 1 and 2: with limits, only holders are offered, and an
/// invite to anyone else is refused, from the app and from Discord alike.
#[test]
fn with_limits_only_holders_are_offered_and_invited() {
    with_feature(true, || async {
        let state = test_app_state();
        let party = role("Party");
        let gone = role("Gone");
        let holder = member("Holder", &[&party.id]);
        let outsider = member("Outsider", &[]);
        let (gm, world, server) =
            registered_with(vec![holder.clone(), outsider.clone()], vec![party.clone()]).await;
        assert_eq!(
            guild_members(&state, gm, false, world, None)
                .await
                .unwrap()
                .len(),
            2,
            "no limits: anyone"
        );

        let limits = set_limit(&state, gm, false, world, &party.id, "Player", false)
            .await
            .unwrap();
        assert_eq!(limits.limits.len(), 1);
        assert_eq!(limits.limits[0].role_name.as_deref(), Some("Party"));
        assert!(!limits.limits[0].missing);
        assert_eq!(limits.roles.len(), 1);

        let offered = guild_members(&state, gm, false, world, None).await.unwrap();
        let ids: Vec<_> = offered.iter().map(|m| m.discord_user_id.as_str()).collect();
        assert_eq!(ids, [holder.id.as_str()]);

        let refused = send_invite(&state, gm, false, world, &outsider.id, None, false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("ROLE_NOT_ALLOWED"));
        let sent = send_invite(&state, gm, false, world, &holder.id, None, false, None)
            .await
            .unwrap();
        assert_eq!(sent.invite.via_role_id.as_deref(), Some(party.id.as_str()));

        // From Discord: the member's roles as Discord says them.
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
        let refused = ask_in_discord(
            "invite",
            &gm_discord,
            &server.id,
            &server.channels[0].id,
            json!({"member_discord_user_id": snowflake(), "member_role_ids": []}),
        )
        .await;
        assert_eq!(refused.reason, Some(RefusalReason::RoleNotAllowed));
        let done = ask_in_discord(
            "invite",
            &gm_discord,
            &server.id,
            &server.channels[0].id,
            json!({"member_discord_user_id": snowflake(), "member_role_ids": [party.id]}),
        )
        .await;
        assert_eq!(done.result, OutcomeResult::Done, "{done:?}");

        // A role gone from the server is shown missing and lets nobody in.
        set_limit(&state, gm, false, world, &gone.id, "Player", false)
            .await
            .unwrap();
        let limits = role_limits(&state, gm, false, world).await.unwrap();
        let missing = limits.limits.iter().find(|l| l.role_id == gone.id).unwrap();
        assert!(missing.missing);
        let ghost = member("Ghost", &[&gone.id]);
        super::invite_tests::add_member(world, ghost.clone()).await;
        let refused = send_invite(&state, gm, false, world, &ghost.id, None, false, None)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("ROLE_NOT_ALLOWED"));

        let cleared = clear_limit(&state, gm, false, world, &party.id)
            .await
            .unwrap();
        assert_eq!(cleared.limits.len(), 1);
    });
}

/// Role limits are the Game Master's (membership administration).
#[test]
fn only_the_game_master_sets_limits_and_the_role_loss_choice() {
    with_feature(true, || async {
        let state = test_app_state();
        let party = role("Party");
        let (_, world, _) = registered_with(vec![], vec![party.clone()]).await;
        let player = user();
        insert_test_world_member(&mut test_db(), world, player, "TrustedPlayer");
        let refused = set_limit(&state, player, false, world, &party.id, "Player", true)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
        let refused = role_limits(&state, player, false, world).await.unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));
        let refused = set_role_loss(&state, player, false, world, RoleLossChoice::Remove)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_GAME_MASTER"));

        let (gm, unregistered) = gm_world();
        let refused = set_limit(&state, gm, false, unregistered, &party.id, "Player", true)
            .await
            .unwrap_err();
        assert_eq!(code(&refused).as_deref(), Some("NOT_REGISTERED"));
    });
}

/// US5 scenarios 3 and 4: a self-join role's holder asks in Discord and gets
/// their own single-use invite, joining with that role's grant; a
/// non-holder is told privately they may not.
#[test]
fn a_self_join_holder_gets_their_own_invite_and_joins_with_its_grant() {
    with_feature(true, || async {
        let state = test_app_state();
        let party = role("Party");
        let (gm, world, server) = registered_with(vec![], vec![party.clone()]).await;
        set_limit(&state, gm, false, world, &party.id, "TrustedPlayer", true)
            .await
            .unwrap();
        let channel = &server.channels[0].id;

        let asker = snowflake();
        let refused = ask_in_discord(
            "self_join",
            &asker,
            &server.id,
            channel,
            json!({"member_role_ids": []}),
        )
        .await;
        assert_eq!(refused.result, OutcomeResult::Refused);
        assert_eq!(refused.reason, Some(RefusalReason::RoleNotAllowed));
        assert!(refused.ephemeral, "told privately");

        let done = ask_in_discord(
            "self_join",
            &asker,
            &server.id,
            channel,
            json!({"member_role_ids": [party.id]}),
        )
        .await;
        assert_eq!(done.result, OutcomeResult::Done, "{done:?}");
        assert!(done.ephemeral);
        let link_start = done.text.find("/join/discord/").expect("the link");
        let link: String = done.text[link_start..]
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != ')' && *c != '>')
            .collect();

        let sent = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].discord_user_id, asker);
        assert_eq!(sent[0].role, Grant::TrustedPlayer);
        assert_eq!(sent[0].via_role_id.as_deref(), Some(party.id.as_str()));

        let joiner = user();
        let joined = join(&state, joiner, &token_of(&link)).await.unwrap();
        assert_eq!(joined.role, Grant::TrustedPlayer);
        assert_eq!(
            role_in(world, joiner).await.as_deref(),
            Some("TrustedPlayer")
        );
        // Single use.
        assert!(join(&state, user(), &token_of(&link)).await.is_err());
    });
}

/// Someone who joined through `role` in a world whose choice is `choice`,
/// holding `actor`. (world, gm, the member's account, their Discord id,
/// the server's id, the invite's id).
async fn joined_through_role(
    choice: RoleLossChoice,
) -> (Uuid, Uuid, Uuid, String, String, String, Uuid, Uuid) {
    let state = test_app_state();
    let party = role("Party");
    let holder = member("Holder", &[&party.id]);
    let (gm, world, server) = registered_with(vec![holder.clone()], vec![party.clone()]).await;
    set_limit(&state, gm, false, world, &party.id, "Player", true)
        .await
        .unwrap();
    set_role_loss(&state, gm, false, world, choice)
        .await
        .unwrap();
    let hero = open_character(world, gm, "Hero");
    let sent = send_invite(
        &state,
        gm,
        false,
        world,
        &holder.id,
        Some(hero),
        false,
        None,
    )
    .await
    .unwrap();
    let joiner = user();
    join(&state, joiner, &token_of(&sent.link)).await.unwrap();
    crate::graphql::mutations_actor_claims::claim_actor_impl(&state, joiner, world, hero)
        .await
        .unwrap();
    (
        world,
        gm,
        joiner,
        holder.id,
        server.id,
        party.id,
        hero,
        sent.invite.id,
    )
}

async fn claimed(actor: Uuid) -> bool {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM world_actor_claims WHERE actor_id = $1)",
        actor
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
    .unwrap_or(false)
}

async fn actor_exists(actor: Uuid) -> bool {
    let mut conn = own_connection().await.unwrap();
    sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM world_actors WHERE id = $1)",
        actor
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
    .unwrap_or(false)
}

/// US5 scenario 5, `tell` (the default): they stay, and the Game Master is
/// told with one action to remove them.
#[test]
fn losing_the_role_tells_the_gm_by_default() {
    with_feature(true, || async {
        let state = test_app_state();
        let (world, gm, joiner, discord, guild_id, party, hero, invite) =
            joined_through_role(RoleLossChoice::Tell).await;
        // Losing another role changes nothing.
        assert!(
            role_lost(&state, &guild_id, &discord, std::slice::from_ref(&party))
                .await
                .unwrap()
                .is_empty()
        );
        let done = role_lost(&state, &guild_id, &discord, &[]).await.unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].choice, RoleLossChoice::Tell);
        assert!(!done[0].removed);
        assert_eq!(role_in(world, joiner).await.as_deref(), Some("Player"));
        assert!(claimed(hero).await);
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        let told = listed.iter().find(|i| i.id == invite).unwrap();
        assert!(told.role_lost_at.is_some());
        assert_eq!(told.role_loss.as_deref(), Some("told"));
        assert!(told.still_member);
        // Told once: a second notice of the same loss does nothing more.
        assert!(
            role_lost(&state, &guild_id, &discord, &[])
                .await
                .unwrap()
                .is_empty()
        );
        // The Game Master keeps them: the notice goes.
        assert!(dismiss_role_loss(&state, gm, false, invite).await.unwrap());
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(
            listed
                .iter()
                .find(|i| i.id == invite)
                .unwrap()
                .role_loss
                .as_deref(),
            Some("dismissed")
        );
    });
}

/// US5 scenario 5, `remove`: removed, their character staying in the world,
/// unclaimed.
#[test]
fn losing_the_role_removes_them_when_the_world_chose_so() {
    with_feature(true, || async {
        let state = test_app_state();
        let (world, _gm, joiner, discord, guild_id, _party, hero, _invite) =
            joined_through_role(RoleLossChoice::Remove).await;
        // Asked as the companion asks it.
        let outcome = ask_in_discord(
            "role_lost",
            &discord,
            &guild_id,
            &snowflake(),
            json!({"member_discord_user_id": discord, "member_role_ids": []}),
        )
        .await;
        assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
        assert_eq!(role_in(world, joiner).await, None);
        assert!(actor_exists(hero).await, "the character stays");
        assert!(!claimed(hero).await, "unclaimed");
    });
}

/// US5 scenario 5, `nothing`.
#[test]
fn losing_the_role_does_nothing_when_the_world_chose_so() {
    with_feature(true, || async {
        let state = test_app_state();
        let (world, gm, joiner, discord, guild_id, _party, hero, invite) =
            joined_through_role(RoleLossChoice::Nothing).await;
        let done = role_lost(&state, &guild_id, &discord, &[]).await.unwrap();
        assert!(done.iter().all(|d| !d.removed));
        assert_eq!(role_in(world, joiner).await.as_deref(), Some("Player"));
        assert!(claimed(hero).await);
        let listed = invites_sent(&state, gm, false, world).await.unwrap();
        assert_eq!(
            listed.iter().find(|i| i.id == invite).unwrap().role_loss,
            None
        );
    });
}

/// FR-038: a Game Master is never removed by a Discord role change.
#[test]
fn a_game_master_is_never_removed() {
    with_feature(true, || async {
        let state = test_app_state();
        let (world, gm, joiner, discord, guild_id, _party, _hero, _invite) =
            joined_through_role(RoleLossChoice::Remove).await;
        crate::graphql::mutations_invites::update_member_role_impl(
            &state,
            gm,
            crate::graphql::mutations_invites::UpdateMemberRoleInput {
                world_id: world,
                user_id: joiner,
                role: "GM".to_owned(),
            },
        )
        .await
        .expect("promoted");
        let done = role_lost(&state, &guild_id, &discord, &[]).await.unwrap();
        assert!(done.iter().all(|d| !d.removed));
        assert_eq!(role_in(world, joiner).await.as_deref(), Some("GM"));
    });
}

/// The role-loss choice is kept on the registration, and read back on the
/// Connections page.
#[test]
fn the_role_loss_choice_is_kept() {
    with_feature(true, || async {
        let state = test_app_state();
        let (gm, world, _) = registered_with(vec![], vec![]).await;
        let view = set_role_loss(&state, gm, false, world, RoleLossChoice::Nothing)
            .await
            .unwrap();
        assert_eq!(view.registration.unwrap().role_loss, "nothing");
        let _ = link;
    });
}
