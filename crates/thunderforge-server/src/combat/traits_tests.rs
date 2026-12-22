//! Spec 126 T075 (US3, FR-019–FR-021): offered damage is adjusted per typed
//! part by the target's damage traits and conditions, with reasons; a
//! Game Master may still decline.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::combat::attack::{AttackRequest, Attacker, MadeAttack, make_attack_pg};
use crate::combat::fixtures::pg::*;
use crate::combat::records::{OFFER_DECLINED, OFFER_TAKEN, OfferRecord};
use crate::combat::save_tests::{call, request, sheet, spell};
use crate::test_support::pg::{TestDb, test_db};

/// An ability that always hits, with one damage effect per `(formula,
/// type)`, on Aria.
fn typed_blade(db: &mut TestDb, t: &FightTable, damage: &[(&str, Option<&str>)]) -> Uuid {
    let (world_id, gm) = (t.world_id, t.gm);
    let damage: Vec<(String, Option<String>)> = damage
        .iter()
        .map(|(f, k)| (f.to_string(), k.map(str::to_string)))
        .collect();
    let id = db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO world_abilities (origin, id, world_id, name, classification,
                     created_by, updated_by)
                 VALUES ('Authored', $1, $2, 'Flame Blade', 'attack', $3, $3)",
                id,
                world_id,
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("insert blade");
            sqlx::query!(
                "INSERT INTO world_ability_effects (id, ability_id, effect_type, formula,
                     target, sort_order)
                 VALUES ($1, $2, 'attack_roll', '1d20+100', 'one creature', 0)",
                Uuid::now_v7(),
                id,
            )
            .execute(&mut *c)
            .await
            .expect("insert to-hit");
            for (index, (formula, kind)) in damage.into_iter().enumerate() {
                sqlx::query!(
                    "INSERT INTO world_ability_effects (id, ability_id, effect_type, formula,
                         target, sort_order, damage_type)
                     VALUES ($1, $2, 'damage', $3, 'one creature', $4, $5)",
                    Uuid::now_v7(),
                    id,
                    formula,
                    index as i32 + 1,
                    kind,
                )
                .execute(&mut *c)
                .await
                .expect("insert damage");
            }
            id
        })
    });
    attach(db, t.aria_actor, id);
    id
}

/// A goblin beside Aria with hit points to spare, its sheet's traits set.
fn goblin_with(db: &mut TestDb, t: &FightTable, traits: Value) -> Uuid {
    sheet(db, t.goblin_actor, "trait_data", traits);
    place(
        db,
        t.scene_id,
        Some(t.goblin_actor),
        Some(t.gm),
        false,
        Some(json!({ "current_hp": 40, "max_hp": 40, "temporary_hp": 0 })),
        "Goblin",
        (5.0, 0.0),
    )
}

fn strike(db: &mut TestDb, t: &FightTable, weapon: Uuid, target: Uuid) -> MadeAttack {
    let (player, aria) = (t.player, t.aria);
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
                &mut rng(),
            )
            .await
            .expect("the attack is made")
        })
    })
}

fn resolve(db: &mut TestDb, user: Uuid, offer: Uuid, take: bool) -> OfferRecord {
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::offers::resolve_offer_pg(c, SYSTEMS_DIR, user, false, offer, take)
                .await
                .expect("resolved")
        })
    })
}

/// `(type, rolled, applied, reasons)` per part, as the offer stores them.
fn parts_of(offer: &OfferRecord) -> Vec<(Option<String>, i64, i64, Vec<String>)> {
    offer
        .parts
        .as_ref()
        .and_then(Value::as_array)
        .expect("parts")
        .iter()
        .map(|p| {
            (
                p["damageType"].as_str().map(str::to_string),
                p["rolled"].as_i64().expect("rolled"),
                p["applied"].as_i64().expect("applied"),
                p["reasons"]
                    .as_array()
                    .map(|r| {
                        r.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn a_fire_and_slashing_hit_on_a_fire_resistant_target_halves_only_the_fire() {
    let mut db = test_db();
    let t = table(&mut db);
    let blade = typed_blade(&mut db, &t, &[("7", Some("slashing")), ("5", Some("fire"))]);
    let goblin = goblin_with(&mut db, &t, json!({ "resistances": ["fire"] }));

    let made = strike(&mut db, &t, blade, goblin);
    let offer = offer_row(&mut db, made.offer_ids[0]);
    assert_eq!(offer.rolled_amount, Some(12));
    assert_eq!(offer.amount, 9, "7 slashing + 5 fire halved to 2");
    assert_eq!(
        parts_of(&offer),
        vec![
            (Some("slashing".into()), 7, 7, vec![]),
            (
                Some("fire".into()),
                5,
                2,
                vec!["resistant:fire".to_string()]
            ),
        ]
    );

    let taken = resolve(&mut db, t.gm, offer.id, true);
    assert_eq!(taken.status, OFFER_TAKEN);
    assert_eq!(copy_hp(&mut db, goblin), 31, "the adjusted 9 lands");
}

#[test]
fn an_immune_target_is_offered_nothing_with_the_reason_and_a_vulnerable_one_double() {
    let mut db = test_db();
    let t = table(&mut db);
    let blade = typed_blade(&mut db, &t, &[("6", Some("fire"))]);
    let goblin = goblin_with(&mut db, &t, json!({ "immunities": ["fire"] }));
    let made = strike(&mut db, &t, blade, goblin);
    let offer = offer_row(&mut db, made.offer_ids[0]);
    assert_eq!((offer.rolled_amount, offer.amount), (Some(6), 0));
    assert_eq!(parts_of(&offer)[0].3, vec!["immune:fire".to_string()]);

    sheet(
        &mut db,
        t.goblin_actor,
        "trait_data",
        json!({ "vulnerabilities": ["fire"] }),
    );
    let made = strike(&mut db, &t, blade, goblin);
    let offer = offer_row(&mut db, made.offer_ids[0]);
    assert_eq!(offer.amount, 12);
}

#[test]
fn untyped_damage_and_a_target_with_no_traits_are_offered_as_rolled() {
    let mut db = test_db();
    let t = table(&mut db);
    let goblin = goblin_with(&mut db, &t, json!({ "resistances": ["fire"] }));
    let made = strike(&mut db, &t, t.longsword, goblin);
    let offer = offer_row(&mut db, made.offer_ids[0]);
    assert_eq!(offer.amount, 5);
    assert_eq!(
        parts_of(&offer),
        vec![(None, 5, 5, vec!["untyped".to_string()])]
    );
}

#[test]
fn a_game_master_may_still_decline_an_adjusted_offer() {
    let mut db = test_db();
    let t = table(&mut db);
    let blade = typed_blade(&mut db, &t, &[("8", Some("fire"))]);
    let goblin = goblin_with(&mut db, &t, json!({ "vulnerabilities": ["fire"] }));
    let made = strike(&mut db, &t, blade, goblin);
    let declined = resolve(&mut db, t.gm, made.offer_ids[0], false);
    assert_eq!(declined.status, OFFER_DECLINED);
    assert_eq!(copy_hp(&mut db, goblin), 40);
}

#[test]
fn half_on_a_successful_save_comes_before_resistance() {
    let mut db = test_db();
    let t = table(&mut db);
    sheet(
        &mut db,
        t.goblin_actor,
        "trait_data",
        json!({ "resistances": ["fire"] }),
    );
    let burst = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Burst",
        json!({ "save": { "ability": "dexterity", "dc": { "fixed": -100 },
                          "onFail": { "damage": "full" },
                          "onSuccess": { "damage": "half" } } }),
        Some("9"),
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(burst), &[t.goblin]),
    )
    .expect("called");
    let offer = action
        .offers
        .iter()
        .find(|o| o.kind == "damage")
        .expect("a damage offer");
    assert_eq!((offer.rolled_amount, offer.amount), (Some(9), 2));
    assert_eq!(
        parts_of(offer)[0].3,
        vec!["half_on_success".to_string(), "resistant:fire".to_string()]
    );
}

#[test]
fn a_poisoned_immune_target_is_not_offered_poisoned_and_the_save_says_why() {
    let mut db = test_db();
    let t = table(&mut db);
    sheet(
        &mut db,
        t.goblin_actor,
        "trait_data",
        json!({ "condition_immunities": ["poisoned"] }),
    );
    let venom = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Venom",
        json!({ "save": { "ability": "constitution", "dc": { "fixed": 100 },
                          "onFail": { "damage": "none", "conditions": ["poisoned"] },
                          "onSuccess": { "damage": "none" } } }),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(venom), &[t.goblin]),
    )
    .expect("called");
    let save = &action.saves[0];
    let reasons: Vec<String> = save.reasons.iter().flatten().cloned().collect();
    assert!(
        reasons.contains(&"immune_condition:poisoned".to_string()),
        "{reasons:?}"
    );
    assert!(action.offers.iter().all(|o| o.condition_id.is_none()));
}
