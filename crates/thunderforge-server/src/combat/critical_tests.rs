//! Spec 126 T023 (O1, FR-007, FR-008): critical hits through the server —
//! the natural face, a widened range from the sheet or the ability, a
//! condition's critical, and the world's critical damage mode.

use uuid::Uuid;

use crate::combat::attack::{AttackRequest, Attacker, MadeAttack, make_attack_pg};
use crate::combat::fixtures::pg::*;
use crate::graphql::mutations_attacks::{
    GraphQLCriticalDamage, critical_damage_of_pg, update_world_critical_damage_impl,
};
use crate::models::RollRecord;
use crate::test_support::pg::{TestDb, test_db};
use crate::test_support::test_app_state;
use thunderforge_combat::dice::ScriptedDice;

/// Aria's axe: `1d20+5` to hit, `2d6+3` damage.
fn axe(db: &mut TestDb, t: &FightTable, rules: Option<serde_json::Value>) -> Uuid {
    let axe = ability(db, t.world_id, t.gm, "Axe", "1d20+5", "2d6+3");
    attach(db, t.aria_actor, axe);
    if let Some(rules) = rules {
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_abilities SET rules = $2 WHERE id = $1",
                    axe,
                    rules
                )
                .execute(c)
                .await
                .expect("rules");
            })
        });
    }
    axe
}

fn widen_aria(db: &mut TestDb, t: &FightTable, from: i64) {
    let actor = t.aria_actor;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
                actor,
                serde_json::json!({ "critical_range": from, "critical_range_source": "Improved Critical" }),
            )
            .execute(c)
            .await
            .expect("a widened range");
        })
    })
}

fn swing(db: &mut TestDb, t: &FightTable, weapon: Uuid, target: Uuid, faces: &[u32]) -> MadeAttack {
    let (player, aria) = (t.player, t.aria);
    let faces = faces.to_vec();
    db.run(move |c| {
        Box::pin(async move {
            make_attack_pg(
                c,
                SYSTEMS_DIR,
                player,
                false,
                &AttackRequest {
                    attacker: Attacker::Token(aria),
                    ability_id: Some(weapon),
                    target_token_id: Some(target),
                    ..Default::default()
                },
                &mut ScriptedDice::faces(faces),
            )
            .await
            .expect("the attack is made")
        })
    })
}

fn roll(db: &mut TestDb, id: Uuid) -> RollRecord {
    db.run(move |c| {
        Box::pin(async move {
            crate::rolls::reroll::roll_record_pg(c, id)
                .await
                .expect("the roll")
                .expect("the roll")
        })
    })
}

/// The outcome, the to-hit's facets, the damage's facets and formula, the
/// offered amount.
struct Seen {
    outcome: String,
    to_hit: Vec<String>,
    damage: Vec<String>,
    damage_formula: String,
    amount: Option<i32>,
}

fn seen(db: &mut TestDb, made: &MadeAttack) -> Seen {
    let row = attack_row(db, made.attack_ids[0]);
    let to_hit = roll(db, row.to_hit_roll_id.expect("a to-hit"));
    let damage = row.damage_roll_id.map(|id| roll(db, id));
    let amount = made.offer_ids.first().map(|id| offer_row(db, *id).amount);
    Seen {
        outcome: row.outcome,
        to_hit: to_hit.facet_ids(),
        damage: damage.as_ref().map(|d| d.facet_ids()).unwrap_or_default(),
        damage_formula: damage.map(|d| d.formula).unwrap_or_default(),
        amount,
    }
}

#[test]
fn a_natural_twenty_is_critical_and_rolls_the_dice_twice() {
    let mut db = test_db();
    let t = table(&mut db);
    let axe = axe(&mut db, &t, None);
    let made = swing(&mut db, &t, axe, t.ogre, &[20, 1, 2, 3, 4]);
    let s = seen(&mut db, &made);
    assert_eq!(s.outcome, "critical");
    assert!(
        s.to_hit.contains(&"critical:natural:20".to_string()),
        "{:?}",
        s.to_hit
    );
    assert!(
        s.damage
            .contains(&"critical_damage:roll_dice_twice".to_string()),
        "{:?}",
        s.damage
    );
    assert_eq!(s.damage_formula, "4d6 + 3");
    assert_eq!(s.amount, Some(1 + 2 + 3 + 4 + 3));
}

#[test]
fn a_sheet_s_widened_range_crits_on_nineteen_and_an_unwidened_one_does_not() {
    let mut db = test_db();
    let t = table(&mut db);
    let axe = axe(&mut db, &t, None);
    let plain = swing(&mut db, &t, axe, t.ogre, &[19, 1, 1]);
    assert_eq!(seen(&mut db, &plain).outcome, "hit");

    widen_aria(&mut db, &t, 19);
    let made = swing(&mut db, &t, axe, t.ogre, &[19, 1, 1, 1, 1]);
    let s = seen(&mut db, &made);
    assert_eq!(s.outcome, "critical");
    assert!(
        s.to_hit.contains(&"critical:range:19:actor".to_string()),
        "{:?}",
        s.to_hit
    );
    let eighteen = swing(&mut db, &t, axe, t.ogre, &[18, 1, 1]);
    assert_eq!(seen(&mut db, &eighteen).outcome, "hit");
}

#[test]
fn an_ability_s_range_crits_for_its_own_attacks_only() {
    let mut db = test_db();
    let t = table(&mut db);
    let keen = axe(
        &mut db,
        &t,
        Some(serde_json::json!({ "critical": { "from": 19 } })),
    );
    let plain = axe(&mut db, &t, None);
    let made = swing(&mut db, &t, keen, t.ogre, &[19, 1, 1, 1, 1]);
    let s = seen(&mut db, &made);
    assert_eq!(s.outcome, "critical");
    assert!(
        s.to_hit.contains(&"critical:range:19:ability".to_string()),
        "{:?}",
        s.to_hit
    );
    let other = swing(&mut db, &t, plain, t.ogre, &[19, 1, 1]);
    assert_eq!(seen(&mut db, &other).outcome, "hit");
}

#[test]
fn a_paralyzed_target_hit_up_close_takes_the_world_s_critical_damage() {
    let mut db = test_db();
    let t = table(&mut db);
    let axe = axe(&mut db, &t, None);
    let gm = t.gm;
    let goblin = t.goblin_actor;
    db.run(move |c| {
        Box::pin(async move {
            crate::actor_conditions::apply_pg(c, SYSTEMS_DIR, goblin, "paralyzed", gm, None)
                .await
                .expect("applied");
        })
    });
    let near = place(
        &mut db,
        t.scene_id,
        Some(t.goblin_actor),
        Some(t.gm),
        false,
        Some(serde_json::json!({ "current_hp": 30, "max_hp": 30, "temporary_hp": 0 })),
        "Goblin",
        (5.0, 0.0),
    );
    let made = swing(&mut db, &t, axe, near, &[10, 1, 1, 1, 1]);
    let s = seen(&mut db, &made);
    assert_eq!(s.outcome, "critical");
    assert!(
        s.to_hit
            .contains(&"condition:paralyzed:crit_on_hit".to_string()),
        "{:?}",
        s.to_hit
    );
    assert!(
        s.damage
            .contains(&"critical_damage:roll_dice_twice".to_string()),
        "{:?}",
        s.damage
    );
}

#[tokio::test]
async fn a_game_master_switches_the_world_to_doubled_totals_and_back() {
    let mut state = test_app_state();
    state.directories.systems_dir = SYSTEMS_DIR.to_string();
    let mut db = test_db();
    let t = table(&mut db);
    let axe = axe(&mut db, &t, None);

    let refused = update_world_critical_damage_impl(
        &state,
        t.player,
        false,
        t.world_id,
        Some(GraphQLCriticalDamage::DoubleTotal),
    )
    .await;
    assert!(refused.is_err(), "a player may not change it");

    update_world_critical_damage_impl(
        &state,
        t.gm,
        false,
        t.world_id,
        Some(GraphQLCriticalDamage::DoubleTotal),
    )
    .await
    .expect("the Game Master changes it");
    let made = swing(&mut db, &t, axe, t.ogre, &[20, 3, 4]);
    let s = seen(&mut db, &made);
    assert_eq!(s.outcome, "critical");
    assert_eq!(s.damage_formula, "2d6+3");
    assert_eq!(s.amount, Some(20), "10 doubled");
    assert!(
        s.damage
            .contains(&"critical_damage:double_total".to_string()),
        "{:?}",
        s.damage
    );

    let mut conn = state.pg.acquire().await.expect("conn");
    let setting = critical_damage_of_pg(&mut conn, SYSTEMS_DIR, t.world_id)
        .await
        .expect("read")
        .expect("5e declares criticals");
    assert_eq!(setting.mode, GraphQLCriticalDamage::DoubleTotal);
    assert!(!setting.is_default);
    drop(conn);

    update_world_critical_damage_impl(&state, t.gm, false, t.world_id, None)
        .await
        .expect("back to the default");
    let mut conn = state.pg.acquire().await.expect("conn");
    let setting = critical_damage_of_pg(&mut conn, SYSTEMS_DIR, t.world_id)
        .await
        .expect("read")
        .expect("5e declares criticals");
    assert_eq!(setting.mode, GraphQLCriticalDamage::RollDiceTwice);
    assert!(setting.is_default);
}

#[tokio::test]
async fn a_system_without_criticals_answers_no_criticals() {
    let mut state = test_app_state();
    state.directories.systems_dir = SYSTEMS_DIR.to_string();
    let mut db = test_db();
    let t = table(&mut db);
    let world = t.world_id;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET game_system_id = 'genie' WHERE id = $1",
                world
            )
            .execute(c)
            .await
            .expect("genie");
        })
    });
    let err = update_world_critical_damage_impl(
        &state,
        t.gm,
        false,
        t.world_id,
        Some(GraphQLCriticalDamage::DoubleTotal),
    )
    .await
    .expect_err("genie has no criticals");
    assert!(format!("{err:?}").contains("NO_CRITICALS"), "{err:?}");
    let mut conn = state.pg.acquire().await.expect("conn");
    assert!(
        critical_damage_of_pg(&mut conn, SYSTEMS_DIR, t.world_id)
            .await
            .expect("read")
            .is_none()
    );
}

#[test]
fn the_switch_is_kept_from_assistants_and_the_setting_is_readable() {
    use crate::graphql::mcp_surface_tables::{NOT_EXPOSED, R7};
    assert!(
        NOT_EXPOSED.contains(&("updateWorldCriticalDamage", R7)),
        "updateWorldCriticalDamage is a world setup switch (R7)"
    );
}
