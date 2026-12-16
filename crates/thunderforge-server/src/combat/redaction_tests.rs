//! Spec 046 T060: FR-002a, per-viewer redaction (contract §3).
//!
//! Proved at two levels: the sight (`SceneSight::party`), and the answer a
//! client actually receives (`types_attacks::build_attacks`), searched as
//! text for the hidden ogre's id and name — the claim is "in no field", so the
//! test reads every field.

use super::*;
use crate::combat::fixtures::pg::*;
use crate::graphql::types::types_attacks::{Sights, build_attacks_pg, build_offers_pg};
use crate::test_support::pg::{TestDb, test_db};
use crate::test_support::test_app_state;
use sqlx::PgConnection as SqlxConnection;

async fn sight(conn: &mut SqlxConnection, user: Uuid, t: &FightTable) -> SceneSight {
    SceneSight::for_viewer_pg(conn, SYSTEMS_DIR, user, false, t.scene_id)
        .await
        .expect("sight")
}

async fn hide_name(conn: &mut SqlxConnection, token: Uuid) {
    sqlx::query!(
        "UPDATE tokens SET name_visible_to_players = false WHERE token_id = $1",
        token
    )
    .execute(&mut *conn)
    .await
    .expect("hide the name");
}

async fn hide_ogre_name(conn: &mut SqlxConnection, t: &FightTable) {
    hide_name(conn, t.ogre).await;
}

/// A wall between Aria (at the origin) and the ogre (200 east), leaving the
/// goblin (100 east) in plain sight.
fn wall_off_ogre(db: &mut TestDb, t: &FightTable) {
    wall(db, t, (150.0, -500.0), (150.0, 500.0));
}

async fn move_to(conn: &mut SqlxConnection, token: Uuid, x: f64, y: f64) {
    sqlx::query!(
        "UPDATE tokens SET x = $2, y = $3 WHERE token_id = $1",
        token,
        x,
        y,
    )
    .execute(&mut *conn)
    .await
    .expect("move");
}

#[tokio::test]
async fn a_game_master_sees_everyone() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    hide_ogre_name(&mut conn, &t).await;
    wall_off_ogre(&mut db, &t);
    let gm = sight(&mut conn, t.gm, &t).await;
    assert_eq!(
        gm.party(Some(t.ogre), OGRE_NAME),
        Party {
            token_id: Some(t.ogre),
            label: OGRE_NAME.into(),
            redacted: false
        }
    );
}

#[tokio::test]
async fn a_creature_in_plain_sight_is_named() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut db, &t);
    let player = sight(&mut conn, t.player, &t).await;
    assert_eq!(player.party(Some(t.ogre), OGRE_NAME).token_id, Some(t.ogre));
    assert_eq!(player.party(Some(t.goblin), "Goblin").label, "Goblin");
}

#[tokio::test]
async fn a_hidden_name_reads_unknown_even_in_plain_sight() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    hide_ogre_name(&mut conn, &t).await;
    let player = sight(&mut conn, t.player, &t).await;
    assert_eq!(
        player.party(Some(t.ogre), OGRE_NAME),
        Party {
            token_id: None,
            label: UNKNOWN.into(),
            redacted: true
        }
    );
}

#[tokio::test]
async fn a_creature_behind_a_wall_reads_unknown_and_one_in_front_of_it_does_not() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut db, &t);
    wall_off_ogre(&mut db, &t);
    let player = sight(&mut conn, t.player, &t).await;
    assert!(player.party(Some(t.ogre), OGRE_NAME).redacted);
    assert!(!player.party(Some(t.goblin), "Goblin").redacted);
}

#[tokio::test]
async fn darkness_hides_and_a_light_or_darkvision_reveals() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut db, &t);
    sqlx::query!(
        "UPDATE scenes SET ambient_light = 'dark' WHERE scene_id = $1",
        t.scene_id
    )
    .execute(&mut *conn)
    .await
    .expect("lights out");
    assert!(
        sight(&mut conn, t.player, &t)
            .await
            .party(Some(t.ogre), OGRE_NAME)
            .redacted
    );

    // A torch by the ogre.
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO light_sources (light_id, scene_id, x, y, radius, bright_radius, intensity,
                                    casts_shadows, created_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, 200, 0, 60, 30, 1, true, $3, $3, $4, $4)",
        Uuid::now_v7(),
        t.scene_id,
        t.gm,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("a torch");
    assert!(
        !sight(&mut conn, t.player, &t)
            .await
            .party(Some(t.ogre), OGRE_NAME)
            .redacted
    );
}

#[tokio::test]
async fn a_viewer_always_knows_their_own_creature_and_one_with_no_token_knows_nobody() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    wall_off_ogre(&mut db, &t);
    // Aria's name hidden and she is her player's: her player still knows her.
    hide_name(&mut conn, t.aria).await;
    assert!(
        !sight(&mut conn, t.player, &t)
            .await
            .party(Some(t.aria), "Aria")
            .redacted
    );
    // The stranger has no token here, so sees nobody, even in daylight.
    let stranger = sight(&mut conn, t.stranger, &t).await;
    assert!(stranger.party(Some(t.goblin), "Goblin").redacted);
    // And a deleted token is known to no player.
    assert!(
        sight(&mut conn, t.player, &t)
            .await
            .party(None, "Gone")
            .redacted
    );
}

#[tokio::test]
async fn redaction_is_decided_when_the_answer_is_built_so_it_follows_the_board() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut db, &t);
    wall_off_ogre(&mut db, &t);
    let made = attack(&mut db, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    let record = attack_row(&mut db, made.attack_ids[0]);

    async fn read(
        conn: &mut SqlxConnection,
        player: Uuid,
        record: &crate::combat::records::AttackRecord,
    ) -> crate::graphql::types::types_attacks::GraphQLAttack {
        let mut sights = Sights::new(SYSTEMS_DIR, player, false);
        build_attacks_pg(conn, &mut sights, vec![record.clone()])
            .await
            .expect("built")
            .remove(0)
    }
    assert_eq!(
        read(&mut conn, t.player, &record).await.attacker.label,
        UNKNOWN
    );

    // Aria walks round the wall's end.
    move_to(&mut conn, t.aria, 150.0, 600.0).await;
    assert_eq!(
        read(&mut conn, t.player, &record).await.attacker.label,
        OGRE_NAME
    );
}

#[tokio::test]
async fn a_redacted_attacker_leaves_no_id_name_or_ability_in_any_field_of_the_answer() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    hide_ogre_name(&mut conn, &t).await;
    wall_off_ogre(&mut db, &t);

    let made = attack(&mut db, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("the ogre swings");
    let record = attack_row(&mut db, made.attack_ids[0]);

    let mut sights = Sights::new(SYSTEMS_DIR, t.player, false);
    let seen = build_attacks_pg(&mut conn, &mut sights, vec![record.clone()])
        .await
        .expect("built")
        .remove(0);
    assert_eq!(seen.attacker.token_id, None);
    assert_eq!(seen.attacker.label, UNKNOWN);
    assert_eq!(
        seen.ability_name, None,
        "attacker redaction nulls the ability"
    );
    // Aria's player knows what was hit: their own creature.
    assert_eq!(seen.target.as_ref().and_then(|p| p.token_id), Some(t.aria));
    assert_eq!(seen.defence, Some(ARIA_AC));
    let offer = seen.offer.as_ref().expect("Aria's offer");
    assert!(offer.may_resolve);

    let everything = format!("{seen:?}");
    for secret in [
        t.ogre.to_string(),
        t.ogre_actor.to_string(),
        OGRE_NAME.to_string(),
        "Greatclub".to_string(),
    ] {
        assert!(
            !everything.contains(&secret),
            "{secret} reached the player in {everything}"
        );
    }

    // The same attack, read by the Game Master, is whole.
    let mut sights = Sights::new(SYSTEMS_DIR, t.gm, false);
    let whole = build_attacks_pg(&mut conn, &mut sights, vec![record])
        .await
        .expect("built")
        .remove(0);
    assert_eq!(whole.attacker.token_id, Some(t.ogre));
    assert_eq!(whole.ability_name.as_deref(), Some("Greatclub"));

    // Nor is it in any event payload.
    let payloads: Vec<Option<serde_json::Value>> = sqlx::query_scalar!(
        "SELECT token_event FROM world_events WHERE world_id = $1",
        t.world_id
    )
    .fetch_all(&mut *conn)
    .await
    .expect("events");
    let payloads = format!("{payloads:?}");
    assert!(!payloads.contains(&t.ogre.to_string()), "{payloads}");
    assert!(!payloads.contains(OGRE_NAME), "{payloads}");
}

#[tokio::test]
async fn a_redacted_target_nulls_its_defence_and_leaves_no_trace_in_the_answer() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut db, &t);
    hide_ogre_name(&mut conn, &t).await;
    // The goblin swings at the ogre; Aria's player can see the goblin, not
    // who it swung at.
    let made = attack(&mut db, t.gm, t.goblin, t.greatclub, Some(t.ogre)).expect("attack");
    let record = attack_row(&mut db, made.attack_ids[0]);
    let mut sights = Sights::new(SYSTEMS_DIR, t.player, false);
    let seen = build_attacks_pg(&mut conn, &mut sights, vec![record])
        .await
        .expect("built")
        .remove(0);
    let target = seen.target.as_ref().expect("there was a target");
    assert_eq!(target.token_id, None);
    assert_eq!(target.label, UNKNOWN);
    assert_eq!(seen.defence, None, "target redaction nulls the defence");
    assert_eq!(seen.attacker.label, "Goblin");
    let everything = format!("{seen:?}");
    assert!(!everything.contains(&t.ogre.to_string()), "{everything}");
    assert!(!everything.contains(OGRE_NAME), "{everything}");
}

#[tokio::test]
async fn pending_offers_read_by_their_controller_are_never_redacted() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    wall_off_ogre(&mut db, &t);
    hide_ogre_name(&mut conn, &t).await;
    attack(&mut db, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    let offers = crate::combat::offers::pending_offers_pg(&mut conn, t.player, false, t.world_id)
        .await
        .expect("offers");
    let mut sights = Sights::new(SYSTEMS_DIR, t.player, false);
    let built = build_offers_pg(&mut conn, &mut sights, offers)
        .await
        .expect("built");
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].target.token_id, Some(t.aria));
    assert!(!format!("{built:?}").contains(OGRE_NAME));
}

/// Spec 046 Phase 7's decision, pinned (research R11, contract §3): an
/// attack's line of sight is judged from the squares a creature fills, and a
/// viewer's redaction from token centres, as the engine draws tokens. A Large
/// ogre half round a corner can be swung at with line of sight, while the
/// player whose board does not draw it still reads "Unknown".
#[tokio::test]
async fn redaction_follows_the_board_by_centres_while_an_attacks_sight_follows_footprints() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let mut db = test_db();
    let t = table(&mut db);
    // A 50-unit grid whose lines fall on multiples of 50; the ogre is Large.
    sqlx::query!(
        "UPDATE scenes SET grid_size = 50, width = 1000, height = 1000 WHERE scene_id = $1",
        t.scene_id
    )
    .execute(&mut *conn)
    .await
    .expect("grid");
    sqlx::query!(
        "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
        t.ogre_actor,
        serde_json::json!({ "class": "monster", "level": 1, "size": "large" }),
    )
    .execute(&mut *conn)
    .await
    .expect("Large");
    // Aria in cell (0,3). The ogre fills (1..2, 0..1), centred at (100, 50).
    // A wall along y = 100 ends at x = 75: the line between the two centres
    // meets it at x = 70, while the ogre's right-hand squares are past it.
    move_to(&mut conn, t.aria, 25.0, 175.0).await;
    move_to(&mut conn, t.ogre, 100.0, 50.0).await;
    move_to(&mut conn, t.goblin, 1025.0, 1025.0).await;
    wall(&mut db, &t, (-500.0, 100.0), (75.0, 100.0));

    let made = attack(&mut db, t.player, t.aria, t.longsword, Some(t.ogre)).expect("attack");
    let row = attack_row(&mut db, made.attack_ids[0]);
    assert!(
        !row.flags
            .iter()
            .flatten()
            .any(|f| f == crate::combat::records::FLAG_NO_LINE_OF_SIGHT),
        "the swing has line of sight from Aria's square to the ogre's: {:?}",
        row.flags
    );
    assert!(
        sight(&mut conn, t.player, &t)
            .await
            .party(Some(t.ogre), OGRE_NAME)
            .redacted,
        "and her log still names what her board draws: nothing, by centres"
    );
}
