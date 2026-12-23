//! Spec 123 T040, US7: rolls asked from Discord are decided by the app's own
//! roll functions as the linked person, recorded once with
//! `source = 'discord'`, shown on the table, and refused privately exactly
//! where the app would refuse them.

use thunderforge_discord_protocol::{OutcomeResult, RefusalReason};
use uuid::Uuid;

use super::rolls::GM_SECRET_IN_APP;
use super::table_tests::{ALL_OFF, ALL_ON, link, table};
use crate::test_support::own_connection;
use crate::world_events::EVENT_CODE_ROLL_MADE;

fn refused_for(outcome: &thunderforge_discord_protocol::Outcome) -> Option<RefusalReason> {
    (outcome.result == OutcomeResult::Refused)
        .then_some(outcome.reason)
        .flatten()
}

/// US7 scenario 1, T040: a roll is adjudicated by `roll_and_settle_pg` as
/// the linked user, recorded with `source = 'discord'`, on the table (its
/// roll event), and the channel and the table show the same total.
#[tokio::test]
async fn a_linked_players_roll_is_theirs_recorded_from_discord_and_on_the_table() {
    let t = table(ALL_ON).await;
    let outcome = t.roll(&t.player_discord, "1d20+5", false).await;
    assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
    assert!(outcome.ephemeral, "the asker's answer is theirs alone");

    let rolls = t.rolls().await;
    assert_eq!(rolls.len(), 1, "recorded once");
    let roll = &rolls[0];
    assert_eq!(roll.triggered_by, t.player, "as the linked person");
    assert_eq!(roll.source, "discord");
    assert_eq!(roll.visibility, "everyone");

    let mut conn = own_connection().await.unwrap();
    let events: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM world_events
           WHERE world_id = $1 AND event_code = $2 AND token_event->>'rollId' = $3"#,
        t.world,
        EVENT_CODE_ROLL_MADE,
        roll.id.to_string(),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(events, 1, "the table hears of it as of any roll");

    let total = format!("= {}", roll.result_value as i64);
    assert!(outcome.text.ends_with(&total), "{} / {total}", outcome.text);
    let posts = t.posts().await;
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].0, format!("roll:{}", roll.id));
    assert!(posts[0].2.ends_with(&total), "the same total: {posts:?}");
    assert!(
        posts[0]
            .2
            .starts_with(&crate::discord::post_sources::escape_markdown(
                &t.username(t.player).await
            ))
    );
}

/// US7 scenarios 1 and 2, T040: a check is rolled through `roll_check_impl`
/// as the character the person claimed in that world, even when they own
/// others.
#[tokio::test]
async fn a_check_is_rolled_as_the_claimed_character() {
    let t = table(ALL_OFF).await;
    // Another character of theirs, not the claimed one.
    {
        let mut conn = own_connection().await.unwrap();
        let scene: Uuid =
            sqlx::query_scalar!("SELECT scene_id FROM world_actors WHERE id = $1", t.actor)
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        drop(conn);
        let mut db = crate::test_support::pg::test_db();
        crate::test_support::pg::insert_test_actor(&mut db, t.world, scene, t.player);
    }
    let outcome = t.check(&t.player_discord, "stealth").await;
    assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");

    let rolls = t.rolls().await;
    assert_eq!(rolls.len(), 1);
    assert_eq!(rolls[0].actor_id, Some(t.actor), "the claimed character");
    assert_eq!(rolls[0].check_id.as_deref(), Some("stealth"));
    assert_eq!(rolls[0].source, "discord");
    assert_eq!(rolls[0].triggered_by, t.player);
    assert!(
        t.posts().await.is_empty(),
        "the channel did not choose rolls"
    );
}

/// A formula, from someone whose character stands on the active scene, is
/// said as that character (research D6).
#[tokio::test]
async fn a_formula_is_said_as_the_character_on_the_active_scene() {
    let t = table(ALL_OFF).await;
    let token = {
        let mut conn = own_connection().await.unwrap();
        let scene: Uuid =
            sqlx::query_scalar!("SELECT scene_id FROM world_actors WHERE id = $1", t.actor)
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        sqlx::query!(
            "UPDATE worlds SET active_scene_id = $2 WHERE id = $1",
            t.world,
            scene
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        let token = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO tokens (token_id, scene_id, actor_id, owner_user_id, linked, metadata,
                 x, y, rotation, scale, created_at, updated_at)
             VALUES ($1, $2, $3, $4, true, '{\"label\": \"Mira\"}', 0, 0, 0.0, 1.0, now(), now())",
            token,
            scene,
            t.actor,
            t.player,
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        token
    };
    let outcome = t.roll(&t.player_discord, "2d6", false).await;
    assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
    assert_eq!(t.rolls().await[0].speaker_token_id, Some(token));
}

/// US7 scenario 3, T040: `secret-to-gm` is for the Game Master's eyes; a
/// player cannot roll for the Game Master only, and a Game Master's rolls
/// behind the screen are made in the app.
#[tokio::test]
async fn a_secret_roll_is_for_the_gms_eyes_and_never_gm_only() {
    let t = table(ALL_OFF).await;
    let outcome = t.roll(&t.player_discord, "1d20", true).await;
    assert_eq!(outcome.result, OutcomeResult::Done, "{outcome:?}");
    assert!(outcome.ephemeral);
    let rolls = t.rolls().await;
    assert_eq!(rolls.len(), 1);
    assert_eq!(
        rolls[0].visibility, "gm_eyes",
        "never gm_only from a player"
    );

    let refused = t.roll(&t.gm_discord, "1d20", true).await;
    assert_eq!(refused_for(&refused), Some(RefusalReason::Invalid));
    assert_eq!(refused.text, GM_SECRET_IN_APP);
    assert_eq!(t.rolls().await.len(), 1, "nothing recorded");
}

/// US7 scenario 6, T040: a paused world refuses, as the app does.
#[tokio::test]
async fn a_paused_world_refuses_and_records_nothing() {
    let t = table(ALL_ON).await;
    {
        let mut conn = own_connection().await.unwrap();
        sqlx::query!(
            "INSERT INTO world_play_pauses
               (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by, updated_by)
             VALUES ($1, $2, 'A World', $3, 'operator', 'a test', $3, $3)",
            Uuid::now_v7(),
            t.world,
            t.gm,
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    for outcome in [
        t.roll(&t.player_discord, "1d20", false).await,
        t.check(&t.player_discord, "stealth").await,
    ] {
        assert_eq!(refused_for(&outcome), Some(RefusalReason::Paused));
        assert!(outcome.ephemeral);
    }
    assert!(t.rolls().await.is_empty());
    assert!(t.posts().await.is_empty());
}

/// T040, research D6: an attack from Discord only when the character has a
/// token on the active scene; otherwise the command says so.
#[tokio::test]
async fn an_attack_needs_the_characters_token_on_the_active_scene() {
    let t = table(ALL_ON).await;
    {
        let mut db = crate::test_support::pg::test_db();
        let item = crate::test_support::pg::insert_test_item(&mut db, t.world, t.gm);
        let mut conn = own_connection().await.unwrap();
        sqlx::query!(
            "UPDATE world_items SET name = 'Longsword' WHERE id = $1",
            item
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO world_actor_inventory (actor_id, item_id, item_name_snapshot, quantity)
             VALUES ($1, $2, 'Longsword', 1)",
            t.actor,
            item,
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let outcome = t.check(&t.player_discord, "longsword").await;
    assert_eq!(refused_for(&outcome), Some(RefusalReason::NotOnScene));
    assert!(t.rolls().await.is_empty());

    let unknown = t.check(&t.player_discord, "Moonbeam").await;
    assert_eq!(refused_for(&unknown), Some(RefusalReason::Invalid));
    assert!(t.rolls().await.is_empty());
}

/// US7 scenario 5, T040: the unlinked, a non-member, someone with no
/// character for a check, and a channel no world uses are refused privately,
/// with nothing recorded. Scenario 6: someone removed from the world since
/// linking is refused as the app refuses them.
#[tokio::test]
async fn the_unlinked_non_members_and_unbound_channels_are_refused_privately() {
    let t = table(ALL_ON).await;

    let unlinked = t.roll("someone-never-linked", "1d20", false).await;
    assert_eq!(refused_for(&unlinked), Some(RefusalReason::NotLinked));

    let outsider = {
        let mut db = crate::test_support::pg::test_db();
        crate::test_support::pg::insert_test_user(&mut db)
    };
    let outsider_discord = format!("do{}", Uuid::new_v4().simple());
    link(outsider, &outsider_discord).await;
    let stranger = t.roll(&outsider_discord, "1d20", false).await;
    assert_eq!(refused_for(&stranger), Some(RefusalReason::NotMember));

    let elsewhere = t
        .ask_in(
            &t.player_discord,
            "a-channel-no-world-uses",
            "roll",
            serde_json::json!({"expression": "1d20"}),
        )
        .await;
    assert_eq!(
        refused_for(&elsewhere),
        Some(RefusalReason::ChannelNotBound)
    );

    // The Game Master claimed no character: a formula is theirs, a check
    // needs one.
    let no_character = t.check(&t.gm_discord, "stealth").await;
    assert_eq!(refused_for(&no_character), Some(RefusalReason::NoCharacter));

    {
        let mut db = crate::test_support::pg::test_db();
        crate::test_support::pg::remove_test_world_member(&mut db, t.world, t.player);
    }
    let removed = t.roll(&t.player_discord, "1d20", false).await;
    assert_eq!(refused_for(&removed), Some(RefusalReason::NotMember));

    for outcome in [&unlinked, &stranger, &elsewhere, &no_character, &removed] {
        assert!(outcome.ephemeral, "{outcome:?}");
    }
    assert!(t.rolls().await.is_empty(), "nothing recorded");
    assert!(t.posts().await.is_empty(), "nothing posted");
}

/// FR-053: the table's roll says where it came from.
#[tokio::test]
async fn the_table_reads_a_discord_roll_as_from_discord() {
    let t = table(ALL_OFF).await;
    t.roll(&t.player_discord, "1d6", false).await;
    let roll = t.rolls().await.remove(0);
    let entry =
        crate::graphql::queries::roll::world_roll_impl(&t.state, t.gm, false, t.world, roll.id)
            .await
            .unwrap()
            .expect("the GM sees it");
    match entry {
        crate::graphql::types::WorldRollEntry::WorldRoll(roll) => {
            assert_eq!(roll.source, crate::rolls::facets::RollSource::Discord)
        }
        other => panic!("whole for the GM: {other:?}"),
    }
}
