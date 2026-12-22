//! Spec 126 T038, T039 (US2, R6, R7): a save called for by a caster's one
//! action is rolled on the server per target, recorded, and its outcome
//! offered to whoever controls each target, as a hit's damage is.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::fixtures::pg::*;
use crate::combat::records::{OFFER_APPLIED, OFFER_PENDING, OfferRecord};
use crate::combat::save::{
    SaveAction, SaveRecord, SaveRequest, answer_save_modifier_pg, call_for_save_pg, roll_save_pg,
    scene_saves_pg,
};
use crate::test_support::pg::{TestDb, test_db};
use thunderforge_rules::block::SaveDecl;

/// An ability with a `rules` block (and a damage effect when given), on
/// `actor`.
pub(crate) fn spell(
    db: &mut TestDb,
    t: &FightTable,
    actor: Uuid,
    name: &str,
    rules: Value,
    damage: Option<&str>,
) -> Uuid {
    let (world_id, gm) = (t.world_id, t.gm);
    let (name, damage) = (name.to_owned(), damage.map(str::to_owned));
    let id = db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO world_abilities (origin, id, world_id, name, classification,
                     created_by, updated_by, rules)
                 VALUES ('Authored', $1, $2, $3, 'spell', $4, $4, $5)",
                id,
                world_id,
                name,
                gm,
                rules,
            )
            .execute(&mut *c)
            .await
            .expect("insert spell");
            if let Some(formula) = damage {
                sqlx::query!(
                    "INSERT INTO world_ability_effects (id, ability_id, effect_type, formula,
                         target, sort_order, damage_type)
                     VALUES ($1, $2, 'damage', $3, 'each creature', 0, 'fire')",
                    Uuid::now_v7(),
                    id,
                    formula,
                )
                .execute(&mut *c)
                .await
                .expect("insert damage");
            }
            id
        })
    });
    attach(db, actor, id);
    id
}

/// Hold Person: Wisdom, Paralyzed on a failure, repeated at the end of each
/// of the target's turns, concentration, a minute.
pub(crate) fn hold_person(dc: i32) -> Value {
    json!({
        "save": { "ability": "wisdom", "dc": { "fixed": dc },
                  "onFail": { "damage": "none", "conditions": ["paralyzed"] },
                  "onSuccess": { "damage": "none" } },
        "repeat": { "at": "end_of_turn", "ends": "condition" },
        "concentration": true,
        "duration": { "minutes": 1 }
    })
}

/// Writes one slot of an actor's sheet whole.
pub(crate) fn sheet(db: &mut TestDb, actor: Uuid, slot: &'static str, data: Value) {
    db.run(move |c| {
        Box::pin(async move {
            let sql = format!("UPDATE world_actor_system_data SET {slot} = $2 WHERE actor_id = $1");
            // `slot` is one of the fixture's own column names.
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(actor)
                .bind(data)
                .execute(c)
                .await
                .expect("sheet");
        })
    })
}

pub(crate) fn call(
    db: &mut TestDb,
    user: Uuid,
    request: SaveRequest,
) -> Result<SaveAction, FightRefusal> {
    db.run(move |c| {
        Box::pin(async move {
            call_for_save_pg(c, SYSTEMS_DIR, user, false, &request, &mut rng()).await
        })
    })
}

pub(crate) fn request(
    t: &FightTable,
    caster: Option<Uuid>,
    ability: Option<Uuid>,
    targets: &[Uuid],
) -> SaveRequest {
    SaveRequest {
        world_id: t.world_id,
        scene_id: t.scene_id,
        caster_token_id: caster,
        ability_id: ability,
        target_token_ids: targets.to_vec(),
        ..Default::default()
    }
}

fn offers_of(db: &mut TestDb, save: Uuid) -> Vec<OfferRecord> {
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::records::offers_of_save_pg(c, save)
                .await
                .expect("offers")
        })
    })
}

fn held(db: &mut TestDb, actor: Uuid) -> Vec<String> {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT condition_id FROM world_actor_conditions WHERE actor_id = $1
                 ORDER BY condition_id",
                actor
            )
            .fetch_all(c)
            .await
            .expect("held")
        })
    })
}

fn auto_apply(db: &mut TestDb, t: &FightTable, on: bool) {
    let world = t.world_id;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET auto_apply_npc_damage = $2 WHERE id = $1",
                world,
                on
            )
            .execute(c)
            .await
            .expect("auto-apply");
        })
    })
}

fn players_roll(db: &mut TestDb, t: &FightTable) {
    let world = t.world_id;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET players_roll_saves = true WHERE id = $1",
                world
            )
            .execute(c)
            .await
            .expect("setting");
        })
    })
}

fn the_save(action: &SaveAction, target: Uuid) -> &SaveRecord {
    action
        .saves
        .iter()
        .find(|s| s.target_token_id == target)
        .expect("a save for the target")
}

#[test]
fn hold_person_on_a_goblin_records_a_save_and_offers_paralyzed_on_a_failure() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin);
    assert_eq!(save.ability, "wisdom");
    assert_eq!(save.dc, 100);
    assert_eq!(save.status, "rolled");
    assert_eq!(save.outcome.as_deref(), Some("failure"));
    assert!(save.roll_id.is_some(), "the server rolled it");
    let offers = offers_of(&mut db, save.id);
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].kind, "condition");
    assert_eq!(offers[0].condition_id.as_deref(), Some("paralyzed"));
    assert_eq!(offers[0].status, OFFER_PENDING, "auto-apply is off");
    assert_eq!(offers[0].target_token_id, t.goblin);
    assert!(
        action.effect_id.is_some(),
        "concentration and a repeat start an effect"
    );
    assert_eq!(offers[0].effect_id, action.effect_id);
}

#[test]
fn a_success_with_no_damage_and_no_condition_offers_nothing() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(-100),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin);
    assert_eq!(save.outcome.as_deref(), Some("success"));
    assert!(offers_of(&mut db, save.id).is_empty());
}

#[test]
fn an_area_with_half_damage_on_a_success_makes_three_saves_and_three_offers_in_one_action() {
    let mut db = test_db();
    let t = table(&mut db);
    let fireball = spell(
        &mut db,
        &t,
        t.aria_actor,
        "Fireball",
        json!({ "save": { "ability": "dexterity", "dc": { "fixed": -100 },
                          "onFail": { "damage": "full" }, "onSuccess": { "damage": "half" } } }),
        Some("8"),
    );
    let second = place(
        &mut db,
        t.scene_id,
        Some(t.goblin_actor),
        Some(t.gm),
        false,
        Some(json!({ "current_hp": GOBLIN_HP, "max_hp": GOBLIN_HP, "temporary_hp": 0 })),
        "Goblin",
        (150.0, 0.0),
    );
    let action = call(
        &mut db,
        t.player,
        request(
            &t,
            Some(t.aria),
            Some(fireball),
            &[t.goblin, second, t.ogre],
        ),
    )
    .expect("called");
    assert_eq!(action.saves.len(), 3);
    let ids: std::collections::BTreeSet<Uuid> = action.saves.iter().map(|s| s.action_id).collect();
    assert_eq!(ids.len(), 1, "one action");
    assert_eq!(action.offers.len(), 3);
    for offer in &action.offers {
        assert_eq!(offer.kind, "damage");
        assert_eq!(offer.amount, 4, "half of 8 on a success");
        assert_eq!(offer.rolled_amount, Some(8));
    }
}

#[test]
fn a_game_master_calls_a_save_on_behalf_and_an_ad_hoc_trap_save() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.aria_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    call(
        &mut db,
        t.gm,
        request(&t, Some(t.aria), Some(spell), &[t.goblin]),
    )
    .expect("a GM acts for the player's caster");
    let trap: SaveDecl = serde_json::from_value(json!({
        "ability": "dexterity", "dc": { "fixed": 100 },
        "onFail": { "damage": "none", "conditions": ["prone"] }, "onSuccess": { "damage": "none" }
    }))
    .expect("decl");
    let action = call(
        &mut db,
        t.gm,
        SaveRequest {
            ad_hoc: Some(trap.clone()),
            ..request(&t, None, None, &[t.aria])
        },
    )
    .expect("a trap");
    assert_eq!(the_save(&action, t.aria).cause, "ad_hoc");
    assert!(matches!(
        call(
            &mut db,
            t.player,
            SaveRequest {
                ad_hoc: Some(trap),
                ..request(&t, None, None, &[t.goblin])
            },
        ),
        Err(FightRefusal::NotControlled)
    ));
}

#[test]
fn a_stranger_may_not_call_a_save_for_somebody_elses_caster() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.aria_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    assert!(matches!(
        call(
            &mut db,
            t.stranger,
            request(&t, Some(t.aria), Some(spell), &[t.goblin])
        ),
        Err(FightRefusal::NotControlled)
    ));
}

#[test]
fn npc_auto_apply_applies_a_condition_offer() {
    let mut db = test_db();
    let t = table(&mut db);
    auto_apply(&mut db, &t, true);
    let spell = spell(
        &mut db,
        &t,
        t.aria_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    let action = call(
        &mut db,
        t.player,
        request(&t, Some(t.aria), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let offers = offers_of(&mut db, the_save(&action, t.goblin).id);
    assert_eq!(offers[0].status, OFFER_APPLIED);
    assert!(held(&mut db, t.goblin_actor).contains(&"paralyzed".to_string()));
}

#[test]
fn a_gm_only_save_is_hidden_from_players() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    call(
        &mut db,
        t.gm,
        SaveRequest {
            visibility: Some("gm_only".into()),
            ..request(&t, Some(t.ogre), Some(spell), &[t.goblin])
        },
    )
    .expect("called");
    let (gm, player, scene) = (t.gm, t.player, t.scene_id);
    let seen = db.run(move |c| {
        Box::pin(async move {
            (
                scene_saves_pg(c, gm, false, scene, None)
                    .await
                    .expect("gm")
                    .len(),
                scene_saves_pg(c, player, false, scene, None)
                    .await
                    .expect("player")
                    .len(),
            )
        })
    });
    assert_eq!(seen, (1, 0));
}

#[test]
fn a_save_whose_outcome_is_only_ruling_text_records_the_roll_and_offers_nothing() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Suggestion",
        json!({ "save": { "ability": "wisdom", "dc": { "fixed": 100 },
                          "onFail": { "damage": "none", "ruling": "it follows the suggestion" },
                          "onSuccess": { "damage": "none" } } }),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin);
    assert!(save.roll_id.is_some());
    assert_eq!(save.ruling.as_deref(), Some("it follows the suggestion"));
    assert!(offers_of(&mut db, save.id).is_empty());
}

#[test]
fn a_target_with_no_save_and_no_score_waits_for_a_game_master() {
    let mut db = test_db();
    let t = table(&mut db);
    sheet(
        &mut db,
        t.goblin_actor,
        "ability_data",
        json!({ "armor_class": 13 }),
    );
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(15),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin).clone();
    assert_eq!(save.status, "needs_modifier");
    assert!(save.roll_id.is_none());
    let (gm, player, id) = (t.gm, t.player, save.id);
    let refused = db.run(move |c| {
        Box::pin(async move {
            answer_save_modifier_pg(c, SYSTEMS_DIR, player, false, id, 3, &mut rng()).await
        })
    });
    assert!(matches!(refused, Err(FightRefusal::NotControlled)));
    let answered = db
        .run(move |c| {
            Box::pin(async move {
                answer_save_modifier_pg(c, SYSTEMS_DIR, gm, false, id, -200, &mut rng()).await
            })
        })
        .expect("answered");
    assert_eq!(answered.save.status, "rolled");
    assert_eq!(answered.save.outcome.as_deref(), Some("failure"));
    assert_eq!(answered.offers.len(), 1);
}

#[test]
fn a_standing_modifier_applies_and_one_with_condition_text_only_reminds() {
    let mut db = test_db();
    let t = table(&mut db);
    sheet(
        &mut db,
        t.goblin_actor,
        "proficiency_data",
        json!({ "saving_throw_modifiers": [
            { "mode": "bonus", "ability": "wisdom", "amount": 2, "condition": "" },
            { "mode": "advantage", "ability": "all", "condition": "against spells" }
        ] }),
    );
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin);
    let reasons: Vec<String> = save.reasons.iter().flatten().cloned().collect();
    assert!(
        reasons.contains(&"standing:bonus:2".to_string()),
        "{reasons:?}"
    );
    let reminders: Vec<String> = save.reminders.iter().flatten().cloned().collect();
    assert_eq!(reminders, vec!["advantage against spells".to_string()]);
}

#[test]
fn a_condition_shapes_the_save_and_an_immune_target_is_not_offered_it() {
    let mut db = test_db();
    let t = table(&mut db);
    let gm = t.gm;
    let goblin = t.goblin_actor;
    db.run(move |c| {
        Box::pin(async move {
            crate::actor_conditions::apply_pg(c, SYSTEMS_DIR, goblin, "stunned", gm, None)
                .await
                .expect("stunned");
        })
    });
    sheet(
        &mut db,
        t.goblin_actor,
        "trait_data",
        json!({ "condition_immunities": ["prone"] }),
    );
    let trip = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Trip",
        json!({ "save": { "ability": "dexterity", "dc": { "fixed": -100 },
                          "onFail": { "damage": "none", "conditions": ["prone"] },
                          "onSuccess": { "damage": "none" } } }),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(trip), &[t.goblin]),
    )
    .expect("called");
    let save = the_save(&action, t.goblin);
    assert_eq!(save.status, "auto_failed", "stunned fails Dexterity saves");
    assert_eq!(save.outcome.as_deref(), Some("failure"));
    let reasons: Vec<String> = save.reasons.iter().flatten().cloned().collect();
    assert!(
        reasons.contains(&"condition:stunned:auto_fail".to_string()),
        "{reasons:?}"
    );
    assert!(
        reasons.contains(&"immune_condition:prone".to_string()),
        "{reasons:?}"
    );
    assert!(offers_of(&mut db, save.id).is_empty());
}

#[test]
fn no_more_than_twenty_targets_and_an_entry_without_a_save_is_refused() {
    let mut db = test_db();
    let t = table(&mut db);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(15),
        None,
    );
    let many = vec![t.goblin; 21];
    assert!(matches!(
        call(&mut db, t.gm, request(&t, Some(t.ogre), Some(spell), &many)),
        Err(FightRefusal::Invalid(ref s)) if s.contains("20")
    ));
    assert!(matches!(
        call(
            &mut db,
            t.gm,
            request(&t, Some(t.ogre), Some(t.greatclub), &[t.goblin])
        ),
        Err(FightRefusal::Invalid(_))
    ));
}

// ---------------------------------------------------------------------------
// T039: players roll their own saves (R7).
// ---------------------------------------------------------------------------

#[test]
fn players_roll_saves_a_pc_waits_for_its_player_and_an_npc_is_rolled_at_once() {
    let mut db = test_db();
    let t = table(&mut db);
    players_roll(&mut db, &t);
    let spell = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Hold Person",
        hold_person(100),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(spell), &[t.aria, t.goblin]),
    )
    .expect("called");
    let aria = the_save(&action, t.aria).clone();
    assert_eq!(aria.status, "awaiting_roll");
    assert!(aria.roll_id.is_none());
    assert_eq!(the_save(&action, t.goblin).status, "rolled");

    let (player, stranger, id) = (t.player, t.stranger, aria.id);
    let refused = db.run(move |c| {
        Box::pin(async move { roll_save_pg(c, SYSTEMS_DIR, stranger, false, id, &mut rng()).await })
    });
    assert!(matches!(refused, Err(FightRefusal::NotControlled)));
    let rolled = db
        .run(move |c| {
            Box::pin(
                async move { roll_save_pg(c, SYSTEMS_DIR, player, false, id, &mut rng()).await },
            )
        })
        .expect("rolled by its player");
    assert_eq!(rolled.save.status, "rolled");
    assert_eq!(rolled.save.outcome.as_deref(), Some("failure"));
    assert_eq!(rolled.offers.len(), 1);
    assert_eq!(rolled.offers[0].condition_id.as_deref(), Some("paralyzed"));
    let again = db.run(move |c| {
        Box::pin(async move { roll_save_pg(c, SYSTEMS_DIR, player, false, id, &mut rng()).await })
    });
    assert!(
        matches!(again, Err(FightRefusal::Invalid(_))),
        "rolled once"
    );
}
