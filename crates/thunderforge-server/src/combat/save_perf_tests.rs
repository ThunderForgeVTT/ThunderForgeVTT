//! Spec 126 T041 (SC-006): one `callForSave` against eight targets, with
//! damage and a condition, completes with every offer in under a second on
//! the checkout stack. The time is printed.

use serde_json::json;

use crate::combat::fixtures::pg::*;
use crate::combat::save_tests::{call, request, spell};
use crate::test_support::pg::test_db;

#[test]
fn eight_targets_with_damage_and_a_condition_take_under_a_second() {
    let mut db = test_db();
    let t = table(&mut db);
    let targets: Vec<uuid::Uuid> = (0..8)
        .map(|i| {
            place(
                &mut db,
                t.scene_id,
                Some(t.goblin_actor),
                Some(t.gm),
                false,
                Some(json!({ "current_hp": GOBLIN_HP, "max_hp": GOBLIN_HP, "temporary_hp": 0 })),
                "Goblin",
                (100.0 + 10.0 * i as f64, 50.0),
            )
        })
        .collect();
    let blast = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Thunder Blast",
        json!({ "save": { "ability": "constitution", "dc": { "fixed": 100 },
                          "onFail": { "damage": "full", "conditions": ["prone"] },
                          "onSuccess": { "damage": "half" } } }),
        Some("2d8"),
    );
    let started = std::time::Instant::now();
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(blast), &targets),
    )
    .expect("called");
    let took = started.elapsed();
    #[allow(clippy::print_stdout)] // the measured time is what T051 records
    {
        println!("callForSave, 8 targets with damage and a condition: {took:?}");
    }
    assert_eq!(action.saves.len(), 8);
    assert_eq!(action.offers.len(), 16, "damage and prone for each");
    assert!(took < std::time::Duration::from_secs(1), "SC-006: {took:?}");
}
