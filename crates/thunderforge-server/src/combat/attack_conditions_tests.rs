//! Spec 126 T020 (US1, FR-001–FR-004, R3, R11): an attack reads both sides'
//! conditions, names each change it makes, and flags what a condition
//! forbids instead of refusing it.

use uuid::Uuid;

use crate::combat::attack::{AttackRequest, Attacker, MadeAttack, make_attack_pg};
use crate::combat::fixtures::pg::*;
use crate::models::RollRecord;
use crate::test_support::pg::TestDb;
use crate::test_support::pg::test_db;
use thunderforge_rules::conditions::Distance;

fn condition(db: &mut TestDb, t: &FightTable, actor: Uuid, id: &'static str) {
    let gm = t.gm;
    db.run(move |c| {
        Box::pin(async move {
            crate::actor_conditions::apply_pg(c, SYSTEMS_DIR, actor, id, gm, None)
                .await
                .expect("applied");
        })
    })
}

/// A goblin at `x` on Aria's row: the test scene is 5 units a square,
/// 5 feet a square (`attack_tests`).
fn goblin_at(db: &mut TestDb, t: &FightTable, x: f64) -> Uuid {
    place(
        db,
        t.scene_id,
        Some(t.goblin_actor),
        Some(t.gm),
        false,
        Some(
            serde_json::json!({ "current_hp": GOBLIN_HP, "max_hp": GOBLIN_HP, "temporary_hp": 0 }),
        ),
        "Goblin",
        (x, 0.0),
    )
}

fn strike(db: &mut TestDb, t: &FightTable, target: Uuid) -> MadeAttack {
    let (player, aria, longsword) = (t.player, t.aria, t.longsword);
    db.run(move |c| {
        Box::pin(async move {
            make_attack_pg(
                c,
                SYSTEMS_DIR,
                player,
                false,
                &AttackRequest {
                    attacker: Attacker::Token(aria),
                    ability_id: Some(longsword),
                    target_token_id: Some(target),
                    ..Default::default()
                },
                &mut rng(),
            )
            .await
            .expect("the attack is made")
        })
    })
}

fn to_hit_of(db: &mut TestDb, made: &MadeAttack) -> RollRecord {
    let row = attack_row(db, made.attack_ids[0]);
    let id = row.to_hit_roll_id.expect("a to-hit");
    db.run(move |c| {
        Box::pin(async move {
            crate::rolls::reroll::roll_record_pg(c, id)
                .await
                .expect("the roll")
                .expect("the roll")
        })
    })
}

#[test]
fn a_prone_target_is_easier_to_hit_up_close_and_harder_from_afar() {
    let mut db = test_db();
    let t = table(&mut db);
    condition(&mut db, &t, t.goblin_actor, "prone");

    let near = goblin_at(&mut db, &t, 5.0);
    let made = strike(&mut db, &t, near);
    let to_hit = to_hit_of(&mut db, &made);
    assert_eq!(to_hit.formula, "2d20kh1 + 100");
    let facets = to_hit.facet_ids();
    assert!(facets.contains(&"advantage".to_string()), "{facets:?}");
    assert!(
        facets.contains(&"condition:prone:advantage:target".to_string()),
        "{facets:?}"
    );

    let far = goblin_at(&mut db, &t, 30.0);
    let made = strike(&mut db, &t, far);
    let facets = to_hit_of(&mut db, &made).facet_ids();
    assert!(facets.contains(&"disadvantage".to_string()), "{facets:?}");
    assert!(
        facets.contains(&"condition:prone:disadvantage:target".to_string()),
        "{facets:?}"
    );
}

#[test]
fn a_paralyzed_target_hit_up_close_takes_a_critical() {
    let mut db = test_db();
    let t = table(&mut db);
    condition(&mut db, &t, t.goblin_actor, "paralyzed");
    let near = goblin_at(&mut db, &t, 5.0);
    let made = strike(&mut db, &t, near);
    let row = attack_row(&mut db, made.attack_ids[0]);
    assert_eq!(row.outcome, "critical");
    let facets = to_hit_of(&mut db, &made).facet_ids();
    assert!(
        facets.contains(&"condition:paralyzed:crit_on_hit".to_string()),
        "{facets:?}"
    );
}

#[test]
fn a_poisoned_attacker_attacks_with_disadvantage() {
    let mut db = test_db();
    let t = table(&mut db);
    condition(&mut db, &t, t.aria_actor, "poisoned");
    let made = strike(&mut db, &t, t.goblin);
    let facets = to_hit_of(&mut db, &made).facet_ids();
    assert!(facets.contains(&"disadvantage".to_string()), "{facets:?}");
    assert!(
        facets.contains(&"condition:poisoned:disadvantage:attacker".to_string()),
        "{facets:?}"
    );
}

#[test]
fn an_incapacitated_attacker_is_flagged_not_refused() {
    let mut db = test_db();
    let t = table(&mut db);
    condition(&mut db, &t, t.aria_actor, "stunned");
    let made = strike(&mut db, &t, t.goblin);
    let row = attack_row(&mut db, made.attack_ids[0]);
    let flags: Vec<String> = row.flags.iter().flatten().cloned().collect();
    assert!(
        flags.contains(&"condition_forbids_action".to_string()),
        "{flags:?}"
    );
}

#[test]
fn a_clear_target_is_attacked_normally() {
    let mut db = test_db();
    let t = table(&mut db);
    let made = strike(&mut db, &t, t.goblin);
    let to_hit = to_hit_of(&mut db, &made);
    assert_eq!(to_hit.formula, "1d20+100");
    assert!(to_hit.facet_ids().is_empty());
}

/// R11: with no measured distance, the attacker's answer decides a
/// distance-bound effect and the attack says so; with no answer the effect
/// is left out and the attack says that.
#[test]
fn an_unmeasured_distance_is_declared_or_unknown() {
    use crate::combat::attack::distance_for;
    assert_eq!(
        distance_for(Some(5.0), Some(false)),
        Distance::Measured(5.0)
    );
    assert_eq!(
        distance_for(None, Some(true)),
        Distance::Declared { within: true }
    );
    assert_eq!(distance_for(None, None), Distance::Unknown);

    use crate::combat::attack::condition_flags;
    use thunderforge_rules::conditions::RollModification;
    let declared = RollModification {
        distance_declared: true,
        ..Default::default()
    };
    assert_eq!(
        condition_flags(&declared),
        vec!["distance_declared".to_string()]
    );
    let unknown = RollModification {
        distance_unknown: true,
        ..Default::default()
    };
    assert_eq!(
        condition_flags(&unknown),
        vec!["distance_unknown".to_string()]
    );
}
