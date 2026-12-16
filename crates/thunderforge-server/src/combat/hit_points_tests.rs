//! Spec 046 T014 (C7, M1) and T015 (C8): the hit-point operation.
//!
//! The arithmetic is tested alone; everything that needs a lock, a validator
//! or a combatant runs against the database, committed rather than inside a
//! test transaction, because "two changes that land together both land" is a
//! claim about two connections.

use super::*;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_app_state;
use crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED;
use serde_json::json;
use sqlx::PgConnection as SqlxConnection;

const SYSTEMS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");

fn hp(current: i32, max: i32, temporary: i32) -> HitPoints {
    HitPoints {
        current,
        max,
        temporary,
    }
}

// ---------------------------------------------------------------------------
// C7: the arithmetic
// ---------------------------------------------------------------------------

#[test]
fn c7_temporary_hit_points_absorb_damage_first() {
    assert_eq!(
        apply_to(hp(10, 10, 4), HitPointChangeKind::Damage, 3),
        hp(10, 10, 1)
    );
    assert_eq!(
        apply_to(hp(10, 10, 4), HitPointChangeKind::Damage, 6),
        hp(8, 10, 0)
    );
}

#[test]
fn c7_current_never_goes_below_zero() {
    assert_eq!(
        apply_to(hp(7, 7, 0), HitPointChangeKind::Damage, 50),
        hp(0, 7, 0)
    );
}

#[test]
fn c7_healing_never_exceeds_the_maximum_and_leaves_temporary_alone() {
    assert_eq!(
        apply_to(hp(2, 7, 3), HitPointChangeKind::Healing, 40),
        hp(7, 7, 3)
    );
    // A sheet holding more than its maximum is not cut down by a heal.
    assert_eq!(
        apply_to(hp(9, 7, 0), HitPointChangeKind::Healing, 1),
        hp(9, 7, 0)
    );
}

#[test]
fn the_declared_fields_are_read_and_written_and_nothing_else_is_touched() {
    let declared = SystemHitPoints {
        slot: "resourceData".into(),
        current: "current_hp".into(),
        max: "max_hp".into(),
        temporary: Some("temporary_hp".into()),
    };
    let slot = json!({ "max_hp": 7, "hit_dice": "2d6" });
    // No current recorded: at full.
    assert_eq!(read_hit_points(&slot, &declared).unwrap(), hp(7, 7, 0));
    let written = write_hit_points(&slot, &declared, hp(2, 7, 0));
    assert_eq!(
        written,
        json!({ "max_hp": 7, "hit_dice": "2d6", "current_hp": 2 })
    );
    assert!(read_hit_points(&json!({}), &declared).is_err());
}

// ---------------------------------------------------------------------------
// Against the database
// ---------------------------------------------------------------------------

struct Creature {
    world_id: Uuid,
    token_id: Uuid,
    actor_id: Uuid,
    user_id: Uuid,
}

async fn creature(
    conn: &mut SqlxConnection,
    system: &str,
    resources: serde_json::Value,
) -> Creature {
    let mut db = test_db();
    let user_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, user_id);
    let scene_id = insert_test_scene(&mut db, world_id, user_id);
    let actor_id = insert_test_actor(&mut db, world_id, scene_id, user_id);
    sqlx::query!(
        "UPDATE world_actors SET game_system_id = $2 WHERE id = $1",
        actor_id,
        system,
    )
    .execute(&mut *conn)
    .await
    .expect("set system");
    sqlx::query!(
        "INSERT INTO world_actor_system_data
             (actor_id, game_system_id, resource_data, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $4)",
        actor_id,
        system,
        resources,
        user_id,
    )
    .execute(&mut *conn)
    .await
    .expect("insert system data");
    let token_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, actor_id, x, y, rotation, scale, created_at,
                             updated_at)
         VALUES ($1, $2, $3, 0, 0, 0, 1, $4, $4)",
        token_id,
        scene_id,
        actor_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("insert token");
    Creature {
        world_id,
        token_id,
        actor_id,
        user_id,
    }
}

async fn goblin(conn: &mut SqlxConnection) -> Creature {
    creature(conn, "dnd5e", json!({ "current_hp": 7, "max_hp": 7 })).await
}

async fn stored(conn: &mut SqlxConnection, actor_id: Uuid) -> serde_json::Value {
    sqlx::query_scalar!(
        "SELECT resource_data FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("read")
    .expect("present")
}

/// A running combat with this creature in it; returns the combatant id.
async fn in_combat(conn: &mut SqlxConnection, c: &Creature) -> Uuid {
    let combat_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_combats (id, world_id, scene_id, created_by) VALUES ($1, $2, NULL, $3)",
        combat_id,
        c.world_id,
        c.user_id,
    )
    .execute(&mut *conn)
    .await
    .expect("start combat");
    let combatant_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_combatants
             (id, combat_id, actor_id, token_id, label, initiative, tiebreak, is_npc)
         VALUES ($1, $2, $3, $4, 'Goblin', 10, 0, true)",
        combatant_id,
        combat_id,
        c.actor_id,
        c.token_id,
    )
    .execute(&mut *conn)
    .await
    .expect("add combatant");
    combatant_id
}

async fn combatant_state(conn: &mut SqlxConnection, id: Uuid) -> (bool, Option<String>) {
    let row = sqlx::query!(
        "SELECT active, downed_by FROM world_combatants WHERE id = $1",
        id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("combatant");
    (row.active, row.downed_by)
}

async fn change(
    c: &Creature,
    conn: &mut SqlxConnection,
    kind: HitPointChangeKind,
    amount: i32,
) -> HitPoints {
    apply_hit_point_change_pg(conn, SYSTEMS_DIR, c.token_id, kind, amount, c.user_id)
        .await
        .expect("applied")
        .after
}

#[tokio::test]
async fn damage_is_written_to_the_actor_and_announced_as_a_sheet_change() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = creature(
        &mut conn,
        "dnd5e",
        json!({ "current_hp": 7, "max_hp": 7, "temporary_hp": 2 }),
    )
    .await;

    let after = change(&c, &mut conn, HitPointChangeKind::Damage, 5).await;
    assert_eq!(after, hp(4, 7, 0));
    assert_eq!(
        stored(&mut conn, c.actor_id).await,
        json!({ "current_hp": 4, "max_hp": 7, "temporary_hp": 0 })
    );

    let payload = sqlx::query_scalar!(
        "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2 LIMIT 1",
        c.world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("event 26 recorded")
    .expect("with a payload");
    assert_eq!(payload["actorId"], json!(c.actor_id));
    assert_eq!(payload["dataType"], json!("resource_data"));
}

#[tokio::test]
async fn c7_healing_is_bounded_at_the_maximum_in_the_store() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = creature(&mut conn, "dnd5e", json!({ "current_hp": 1, "max_hp": 7 })).await;
    assert_eq!(
        change(&c, &mut conn, HitPointChangeKind::Healing, 99).await,
        hp(7, 7, 0)
    );
    assert_eq!(stored(&mut conn, c.actor_id).await["current_hp"], json!(7));
}

#[tokio::test]
async fn a_negative_amount_is_refused() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = goblin(&mut conn).await;
    let error = apply_hit_point_change_pg(
        &mut conn,
        SYSTEMS_DIR,
        c.token_id,
        HitPointChangeKind::Damage,
        -3,
        c.user_id,
    )
    .await
    .expect_err("refused");
    assert!(error.contains("negative"), "{error}");
}

#[tokio::test]
async fn m1_a_system_without_declared_hit_points_refuses_with_a_clear_message() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    // Blades in the Dark tracks stress and trauma, and declares no hit points.
    let c = creature(&mut conn, "blades_in_the_dark", json!({ "stress": 2 })).await;
    let error = apply_hit_point_change_pg(
        &mut conn,
        SYSTEMS_DIR,
        c.token_id,
        HitPointChangeKind::Damage,
        3,
        c.user_id,
    )
    .await
    .expect_err("refused");
    assert!(error.contains("declares no hit points"), "{error}");
    assert_eq!(stored(&mut conn, c.actor_id).await, json!({ "stress": 2 }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_concurrent_changes_both_land() {
    // Needs two changes in flight at once, so it keeps a pool of its own size whatever
    // THUNDERFORGE_TEST_POOL_MAX says (spec 109 T043).
    let mut state = test_app_state();
    state.pg = crate::test_support::test_pool_of(4);
    let c = {
        let mut conn = state.pg.acquire().await.expect("conn");
        creature(
            &mut conn,
            "dnd5e",
            json!({ "current_hp": 30, "max_hp": 30 }),
        )
        .await
    };

    // Twenty hits of 1 across four connections. Without the row lock, two
    // that read 30 together both write 29 and one hit vanishes.
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let pool = state.pg.clone();
            let barrier = barrier.clone();
            let (token_id, user_id) = (c.token_id, c.user_id);
            tokio::spawn(async move {
                let mut conn = pool.acquire().await.expect("conn");
                barrier.wait().await;
                for _ in 0..5 {
                    apply_hit_point_change_pg(
                        &mut conn,
                        SYSTEMS_DIR,
                        token_id,
                        HitPointChangeKind::Damage,
                        1,
                        user_id,
                    )
                    .await
                    .expect("applied");
                }
            })
        })
        .collect();
    for handle in handles {
        handle.await.expect("task");
    }

    let mut conn = state.pg.acquire().await.expect("conn");
    assert_eq!(stored(&mut conn, c.actor_id).await["current_hp"], json!(10));
}

// ---------------------------------------------------------------------------
// C8: zero is out
// ---------------------------------------------------------------------------

#[tokio::test]
async fn c8_reaching_zero_marks_the_combatant_out_by_hit_points() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = goblin(&mut conn).await;
    let combatant = in_combat(&mut conn, &c).await;

    let outcome = apply_hit_point_change_pg(
        &mut conn,
        SYSTEMS_DIR,
        c.token_id,
        HitPointChangeKind::Damage,
        5,
        c.user_id,
    )
    .await
    .expect("applied");
    assert_eq!(outcome.combat_changed, None, "2 left is still in the fight");
    assert_eq!(combatant_state(&mut conn, combatant).await, (true, None));

    let outcome = apply_hit_point_change_pg(
        &mut conn,
        SYSTEMS_DIR,
        c.token_id,
        HitPointChangeKind::Damage,
        2,
        c.user_id,
    )
    .await
    .expect("applied");
    assert!(outcome.combat_changed.is_some());
    assert_eq!(
        combatant_state(&mut conn, combatant).await,
        (false, Some(DOWNED_BY_HIT_POINTS.to_string()))
    );
}

#[tokio::test]
async fn c8_healing_brings_back_a_creature_hit_points_took_out() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = goblin(&mut conn).await;
    let combatant = in_combat(&mut conn, &c).await;

    change(&c, &mut conn, HitPointChangeKind::Damage, 7).await;
    assert!(!combatant_state(&mut conn, combatant).await.0);
    change(&c, &mut conn, HitPointChangeKind::Healing, 3).await;
    assert_eq!(combatant_state(&mut conn, combatant).await, (true, None));
}

#[tokio::test]
async fn c8_healing_never_undoes_a_game_masters_down() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = goblin(&mut conn).await;
    let combatant = in_combat(&mut conn, &c).await;

    // The tracker's Down, as `update_combatant` writes it.
    sqlx::query!(
        "UPDATE world_combatants SET active = false, downed_by = $2 WHERE id = $1",
        combatant,
        DOWNED_BY_GAME_MASTER,
    )
    .execute(&mut *conn)
    .await
    .expect("down");

    change(&c, &mut conn, HitPointChangeKind::Damage, 7).await;
    change(&c, &mut conn, HitPointChangeKind::Healing, 3).await;
    assert_eq!(
        combatant_state(&mut conn, combatant).await,
        (false, Some(DOWNED_BY_GAME_MASTER.to_string())),
        "a creature the Game Master took out stays out when healed"
    );
}

#[tokio::test]
async fn c8_a_creature_with_no_running_combat_changes_nothing_else() {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    let c = goblin(&mut conn).await;
    let outcome = apply_hit_point_change_pg(
        &mut conn,
        SYSTEMS_DIR,
        c.token_id,
        HitPointChangeKind::Damage,
        7,
        c.user_id,
    )
    .await
    .expect("applied");
    assert_eq!(outcome.after.current, 0);
    assert_eq!(outcome.combat_changed, None);
}
