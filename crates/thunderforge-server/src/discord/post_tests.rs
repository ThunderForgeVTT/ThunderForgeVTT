//! Spec 123 T043, T044, T045, US8: what a world's channel hears. Each kind
//! posts only when chosen; a roll for the Game Master only never posts; one
//! for their eyes posts masked as players see it, and whole once revealed;
//! a recap posts its player-visible words; each happening posts once;
//! sessions start and end by the Game Master's hand.

use rand::SeedableRng;
use thunderforge_discord_protocol::PostKind;
use uuid::Uuid;

use super::post_choices::{RECAPS_OFF, post_recap_pg, posts_to_discord_pg, set_post_choices_pg};
use super::sessions::{
    ALREADY_STARTED, NOT_STARTED, ONLY_THE_GM, change_session_pg, world_session_pg,
};
use super::table_tests::{ALL_OFF, ALL_ON, Table, set_choices, table};
use crate::graphql::mutations_roll::{RollDiceInput, reveal_roll_impl, roll_dice_impl};
use crate::graphql::types::RollVisibility;
use crate::test_support::own_connection;
use crate::world_events::{EVENT_CODE_SESSION_ENDED, EVENT_CODE_SESSION_STARTED};

async fn app_roll(t: &Table, who: Uuid, formula: &str, visibility: RollVisibility) -> Uuid {
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);
    roll_dice_impl(
        &t.state,
        who,
        RollDiceInput {
            world_id: t.world,
            formula: formula.to_owned(),
            bindings: None,
            visibility: Some(visibility),
            label: Some("Stealth".to_owned()),
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .expect("rolled");
    t.rolls().await.last().unwrap().id
}

async fn recap(t: &Table, body: &str) -> Uuid {
    let mut conn = own_connection().await.unwrap();
    crate::graphql::lore_recaps::create_session_recap_pg(
        &mut conn,
        &crate::auth::viewer::Viewer::caller(t.gm, false),
        t.world,
        "The crypt",
        body,
        None,
    )
    .await
    .expect("written")
    .id
}

async fn session(t: &Table, who: Uuid, started: bool) -> async_graphql::Result<bool> {
    let mut conn = own_connection().await.unwrap();
    change_session_pg(&mut conn, &t.state, who, false, t.world, started)
        .await
        .map(|s| s.in_progress)
}

async fn join(t: &Table) -> Uuid {
    let mut db = crate::test_support::pg::test_db();
    let newcomer = crate::test_support::pg::insert_test_user(&mut db);
    crate::test_support::pg::insert_test_world_member(&mut db, t.world, newcomer, "Player");
    let mut conn = own_connection().await.unwrap();
    super::post_sources::member_joined(&mut conn, &t.state, t.world, newcomer).await;
    newcomer
}

fn kinds(posts: &[(String, String, String)]) -> Vec<&str> {
    posts.iter().map(|(_, kind, _)| kind.as_str()).collect()
}

/// US8 scenario 2, T043: each kind posts only when the world chose it.
#[tokio::test]
async fn each_kind_posts_only_when_chosen() {
    let t = table(ALL_OFF).await;
    app_roll(&t, t.player, "1d20", RollVisibility::Everyone).await;
    assert!(session(&t, t.gm, true).await.unwrap());
    assert!(!session(&t, t.gm, false).await.unwrap());
    join(&t).await;
    let id = recap(&t, "We met.").await;
    let mut conn = own_connection().await.unwrap();
    let off = post_recap_pg(&mut conn, &t.state, t.gm, false, id).await;
    assert_eq!(off.unwrap_err().message, RECAPS_OFF);
    drop(conn);
    assert!(t.posts().await.is_empty(), "nothing chosen, nothing posted");

    set_choices(t.world, ALL_ON).await;
    app_roll(&t, t.player, "1d20", RollVisibility::Everyone).await;
    session(&t, t.gm, true).await.unwrap();
    session(&t, t.gm, false).await.unwrap();
    join(&t).await;
    let mut conn = own_connection().await.unwrap();
    assert!(
        post_recap_pg(&mut conn, &t.state, t.gm, false, id)
            .await
            .unwrap()
            .queued
    );
    drop(conn);
    assert_eq!(
        kinds(&t.posts().await),
        [
            "roll",
            "session_started",
            "session_ended",
            "joined",
            "recap"
        ]
    );
}

/// T043: a roll for the Game Master only never posts, revealed or not.
#[tokio::test]
async fn a_gm_only_roll_never_posts() {
    let t = table(ALL_ON).await;
    let roll = app_roll(&t, t.gm, "1d20", RollVisibility::GmOnly).await;
    reveal_roll_impl(&t.state, t.gm, false, t.world, roll)
        .await
        .expect("revealed");
    assert!(t.posts().await.is_empty(), "{:?}", t.posts().await);
}

/// T043, US7 scenarios 3 and 4: a roll for the Game Master's eyes posts as
/// the players' masked card shows it, nothing of its formula, dice or total;
/// once revealed, the channel is shown it whole.
#[tokio::test]
async fn a_gm_eyes_roll_posts_masked_then_whole_when_revealed() {
    let t = table(ALL_ON).await;
    let roll = app_roll(&t, t.player, "1d20+7", RollVisibility::GmEyes).await;
    let total = t.rolls().await[0].result_value as i64;
    let posts = t.posts().await;
    assert_eq!(posts.len(), 1);
    let masked = &posts[0].2;
    assert_eq!(
        *masked,
        format!(
            "{} rolled for the GM: ****",
            crate::discord::post_sources::escape_markdown(&t.username(t.player).await)
        )
    );
    assert!(!masked.contains("1d20") && !masked.contains("Stealth"));

    reveal_roll_impl(&t.state, t.gm, false, t.world, roll)
        .await
        .expect("revealed");
    let posts = t.posts().await;
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert_eq!(posts[1].0, format!("roll-revealed:{roll}"));
    assert!(posts[1].2.starts_with("Revealed: "), "{posts:?}");
    assert!(posts[1].2.contains("Stealth: 1d20+7"));
    assert!(posts[1].2.ends_with(&format!("= {total}")));
}

/// T043: a recap posts its player-visible rendering, once.
#[tokio::test]
async fn a_recap_posts_what_players_read_once() {
    let t = table(ALL_ON).await;
    let id = recap(&t, "We met [[Mira]] in [[The Crypt|the old crypt]].").await;
    let mut conn = own_connection().await.unwrap();
    assert!(
        post_recap_pg(&mut conn, &t.state, t.gm, false, id)
            .await
            .unwrap()
            .queued
    );
    let again = post_recap_pg(&mut conn, &t.state, t.gm, false, id)
        .await
        .unwrap();
    assert!(!again.queued, "a recap posts once");
    let player = post_recap_pg(&mut conn, &t.state, t.player, false, id).await;
    assert!(player.is_err(), "the Game Master's alone");
    drop(conn);
    let posts = t.posts().await;
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, format!("recap:{id}"));
    assert_eq!(
        posts[0].2,
        "Session 1: The crypt\n\nWe met Mira in the old crypt."
    );
}

/// T043: each happening posts at most once, however often it is told.
#[tokio::test]
async fn each_happening_posts_at_most_once() {
    let t = table(ALL_ON).await;
    let roll = app_roll(&t, t.player, "1d4", RollVisibility::Everyone).await;
    let mut conn = own_connection().await.unwrap();
    let again = super::post_sources::queue_rolls(&mut conn, &t.state, t.world, &[roll])
        .await
        .unwrap();
    assert!(again.is_empty());
    drop(conn);
    assert_eq!(t.posts().await.len(), 1);
}

/// T044, research D7: sessions start and end by the Game Master's hand,
/// each a world event; not twice, and not by a player.
#[tokio::test]
async fn sessions_start_and_end_by_the_game_masters_hand() {
    let t = table(ALL_ON).await;
    assert_eq!(
        session(&t, t.player, true).await.unwrap_err().message,
        ONLY_THE_GM
    );
    assert_eq!(
        session(&t, t.gm, false).await.unwrap_err().message,
        NOT_STARTED
    );
    assert!(session(&t, t.gm, true).await.unwrap());
    assert_eq!(
        session(&t, t.gm, true).await.unwrap_err().message,
        ALREADY_STARTED
    );
    let mut conn = own_connection().await.unwrap();
    assert!(
        world_session_pg(&mut conn, t.world)
            .await
            .unwrap()
            .in_progress
    );
    drop(conn);
    assert!(!session(&t, t.gm, false).await.unwrap());

    let mut conn = own_connection().await.unwrap();
    let codes: Vec<i32> = sqlx::query_scalar!(
        "SELECT event_code FROM world_events WHERE world_id = $1 AND event_code IN ($2, $3)
         ORDER BY id",
        t.world,
        EVENT_CODE_SESSION_STARTED,
        EVENT_CODE_SESSION_ENDED,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        codes,
        [EVENT_CODE_SESSION_STARTED, EVENT_CODE_SESSION_ENDED]
    );
    assert!(
        !world_session_pg(&mut conn, t.world)
            .await
            .unwrap()
            .in_progress
    );
    drop(conn);
    let posts = t.posts().await;
    assert_eq!(kinds(&posts), ["session_started", "session_ended"]);
}

/// T046: the post choices are the Game Master's, for a registered world.
#[tokio::test]
async fn post_choices_are_the_game_masters_and_kept() {
    let t = table(ALL_OFF).await;
    let mut conn = own_connection().await.unwrap();
    let chosen = thunderforge_discord_protocol::PostChoices {
        rolls: false,
        sessions: true,
        recaps: true,
        joins: false,
    };
    assert!(
        set_post_choices_pg(&mut conn, t.player, false, t.world, chosen)
            .await
            .is_err()
    );
    assert_eq!(
        set_post_choices_pg(&mut conn, t.gm, false, t.world, chosen)
            .await
            .unwrap(),
        chosen
    );
    assert!(
        super::post_sources::world_posts(&mut conn, &t.state, t.world, PostKind::Recap)
            .await
            .unwrap()
    );
    assert!(
        !super::post_sources::world_posts(&mut conn, &t.state, t.world, PostKind::Roll)
            .await
            .unwrap()
    );
    assert!(
        posts_to_discord_pg(&mut conn, &t.state, t.world)
            .await
            .unwrap()
    );

    // Not registered: nothing to choose, nothing posts.
    let (_, other, _) =
        crate::graphql::mutations_roll_check::tests::world_with_actor(&t.state, "dnd5e");
    let owner: Uuid = sqlx::query_scalar!("SELECT created_by FROM worlds WHERE id = $1", other)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(
        set_post_choices_pg(&mut conn, owner, false, other, chosen)
            .await
            .is_err()
    );
    assert!(
        !posts_to_discord_pg(&mut conn, &t.state, other)
            .await
            .unwrap()
    );
}
