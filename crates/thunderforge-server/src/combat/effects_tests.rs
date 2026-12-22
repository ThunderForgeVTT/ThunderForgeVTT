//! Spec 126 T040 (US2, R9, O2): the effects a source keeps running — the
//! conditions they hold, the saves repeated at a turn's end, durations that
//! end on their own, and concentration.

use serde_json::json;
use uuid::Uuid;

use crate::combat::effects::{EffectRecord, end_effect_pg, turn_boundary_pg};
use crate::combat::fixtures::pg::*;
use crate::combat::save_tests::{call, hold_person, request, spell};
use crate::test_support::pg::{TestDb, test_db};

fn take(db: &mut TestDb, user: Uuid, offer: Uuid) {
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::offers::resolve_offer_pg(c, SYSTEMS_DIR, user, false, offer, true)
                .await
                .expect("taken");
        })
    })
}

fn sources(db: &mut TestDb, actor: Uuid, condition: &'static str) -> Vec<String> {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT source_key FROM world_actor_conditions
                 WHERE actor_id = $1 AND condition_id = $2",
                actor,
                condition
            )
            .fetch_all(c)
            .await
            .expect("rows")
        })
    })
}

fn effect(db: &mut TestDb, id: Uuid) -> EffectRecord {
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::effects::effect_pg(c, id)
                .await
                .expect("read")
                .expect("there")
        })
    })
}

fn pending_kinds(db: &mut TestDb, t: &FightTable) -> Vec<(String, Option<String>)> {
    let world = t.world_id;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "SELECT kind, condition_id FROM world_offers
                 WHERE world_id = $1 AND status = 'pending' ORDER BY created_at, id",
                world
            )
            .fetch_all(c)
            .await
            .expect("offers")
            .into_iter()
            .map(|r| (r.kind, r.condition_id))
            .collect()
        })
    })
}

fn combatant(db: &mut TestDb, combat: Uuid, token: Uuid) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT id FROM world_combatants WHERE combat_id = $1 AND token_id = $2",
                combat,
                token
            )
            .fetch_one(c)
            .await
            .expect("combatant")
        })
    })
}

/// The turn boundary between `ended` and `started`, as `advanceTurn` runs it.
fn boundary(db: &mut TestDb, t: &FightTable, combat: Uuid, ended: Uuid, started: Uuid) {
    let gm = t.gm;
    db.run(move |c| {
        Box::pin(async move {
            turn_boundary_pg(
                c,
                SYSTEMS_DIR,
                combat,
                Some(ended),
                Some(started),
                gm,
                &mut rng(),
            )
            .await
            .expect("boundary");
        })
    })
}

/// Hold Person on the goblin (always failed), its offer taken.
fn held_goblin(db: &mut TestDb, t: &FightTable, repeat_dc: i32) -> Uuid {
    // The DC is the call's; the repeat uses the same declared DC.
    let spell = spell(
        db,
        t,
        t.ogre_actor,
        "Hold Person",
        hold_person(repeat_dc),
        None,
    );
    let action =
        call(db, t.gm, request(t, Some(t.ogre), Some(spell), &[t.goblin])).expect("called");
    take(db, t.gm, action.offers[0].id);
    action.effect_id.expect("an effect")
}

#[test]
fn taking_the_paralyzed_offer_keys_the_condition_to_the_effect() {
    let mut db = test_db();
    let t = table(&mut db);
    let effect_id = held_goblin(&mut db, &t, 100);
    assert_eq!(
        sources(&mut db, t.goblin_actor, "paralyzed"),
        vec![effect_id.to_string()]
    );
    let row = effect(&mut db, effect_id);
    assert_eq!(row.status, "active");
    assert!(row.concentration);
    assert_eq!(row.caster_actor_id, Some(t.ogre_actor));
}

#[test]
fn the_repeat_save_at_the_end_of_the_targets_turn_offers_the_ending_on_a_success() {
    let mut db = test_db();
    let t = table(&mut db);
    // Fail the first save, then make the repeat: the repeat reads the DC
    // stored on the effect, which this test lowers after the call.
    let effect_id = held_goblin(&mut db, &t, 100);
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_active_effects SET repeat = jsonb_set(repeat, '{dc}', '-100')
                 WHERE id = $1",
                effect_id
            )
            .execute(c)
            .await
            .expect("lower the dc");
        })
    });
    let combat = fight(
        &mut db,
        &t,
        &[(t.goblin, "Goblin"), (t.ogre, "Ogre")],
        t.goblin,
    );
    let (goblin, ogre) = (
        combatant(&mut db, combat, t.goblin),
        combatant(&mut db, combat, t.ogre),
    );
    boundary(&mut db, &t, combat, goblin, ogre);
    assert_eq!(
        pending_kinds(&mut db, &t),
        vec![("condition_end".to_string(), Some("paralyzed".to_string()))]
    );
    let saves: i64 = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "n!" FROM world_saves WHERE effect_id = $1 AND cause = 'repeat'"#,
                effect_id
            )
            .fetch_one(c)
            .await
            .expect("count")
        })
    });
    assert_eq!(saves, 1);
}

#[test]
fn a_duration_until_the_end_of_the_casters_next_turn_ends_on_its_own() {
    let mut db = test_db();
    let t = table(&mut db);
    let combat = fight(
        &mut db,
        &t,
        &[(t.ogre, "Ogre"), (t.goblin, "Goblin")],
        t.ogre,
    );
    let roar = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Roar",
        json!({ "save": { "ability": "wisdom", "dc": { "fixed": 100 },
                          "onFail": { "damage": "none", "conditions": ["frightened"] },
                          "onSuccess": { "damage": "none" } },
                "duration": { "until": "end_of_next_turn" } }),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(roar), &[t.goblin]),
    )
    .expect("called");
    take(&mut db, t.gm, action.offers[0].id);
    let effect_id = action.effect_id.expect("a duration starts an effect");
    let (ogre, goblin) = (
        combatant(&mut db, combat, t.ogre),
        combatant(&mut db, combat, t.goblin),
    );
    // This turn's end is not the next one.
    boundary(&mut db, &t, combat, ogre, goblin);
    assert_eq!(effect(&mut db, effect_id).status, "active");
    // The ogre's next turn ends: the round has moved on.
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_combats SET round = round + 1 WHERE id = $1",
                combat
            )
            .execute(c)
            .await
            .expect("next round");
        })
    });
    boundary(&mut db, &t, combat, ogre, goblin);
    let row = effect(&mut db, effect_id);
    assert_eq!(row.status, "ended");
    assert_eq!(row.ended_reason.as_deref(), Some("duration"));
    assert!(
        sources(&mut db, t.goblin_actor, "frightened").is_empty(),
        "its conditions go with it"
    );
    assert!(
        pending_kinds(&mut db, &t).is_empty(),
        "no offer: it simply ends"
    );
    let world = t.world_id;
    let events: i64 = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "n!" FROM world_events WHERE world_id = $1 AND event_code = 51"#,
                world
            )
            .fetch_one(c)
            .await
            .expect("events")
        })
    });
    assert!(events >= 2, "started and ended both said");
}

#[test]
fn ending_an_effect_leaves_its_awaited_repeat_saves_unrolled() {
    let mut db = test_db();
    let t = table(&mut db);
    let effect_id = held_goblin(&mut db, &t, 100);
    let (gm, scene, world, goblin) = (t.gm, t.scene_id, t.world_id, t.goblin);
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_saves (id, world_id, scene_id, action_id, effect_id, cause,
                     target_token_id, ability, dc, status, visibility, created_by, updated_by)
                 VALUES ($1, $2, $3, $1, $4, 'repeat', $5, 'wisdom', 15, 'awaiting_roll',
                     'everyone', $6, $6)",
                Uuid::now_v7(),
                world,
                scene,
                effect_id,
                goblin,
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("an awaited save");
            end_effect_pg(c, effect_id, "by_person", gm)
                .await
                .expect("ended");
        })
    });
    let statuses: Vec<String> = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT status FROM world_saves WHERE effect_id = $1 AND cause = 'repeat'",
                effect_id
            )
            .fetch_all(c)
            .await
            .expect("saves")
        })
    });
    assert_eq!(statuses, vec!["not_rolled".to_string()]);
    assert!(sources(&mut db, t.goblin_actor, "paralyzed").is_empty());
    let again = db
        .run(move |c| Box::pin(async move { end_effect_pg(c, effect_id, "by_person", gm).await }));
    assert!(again.is_err(), "ended once");
}

#[test]
fn damage_taken_by_a_concentrating_caster_rolls_concentration_and_failure_offers_the_end() {
    let mut db = test_db();
    let t = table(&mut db);
    let effect_id = held_goblin(&mut db, &t, 100);
    // Constitution 12 is +1; damage 9 is DC 10. Make it unmakeable.
    crate::combat::save_tests::sheet(
        &mut db,
        t.ogre_actor,
        "ability_data",
        json!({ "strength": 14, "dexterity": 12, "constitution": 1, "intelligence": 10,
                "wisdom": 10, "charisma": 10, "armor_class": OGRE_AC }),
    );
    let made = attack(&mut db, t.player, t.aria, t.longsword, Some(t.ogre)).expect("a hit");
    let offer = attack_row(&mut db, made.attack_ids[0]);
    let offer = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!("SELECT id FROM world_offers WHERE attack_id = $1", offer.id)
                .fetch_one(c)
                .await
                .expect("the damage offer")
        })
    });
    take(&mut db, t.gm, offer);
    let concentration: Vec<(String, Option<String>)> = db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "SELECT status, outcome FROM world_saves WHERE effect_id = $1 AND cause = 'concentration'",
                effect_id
            )
            .fetch_all(c)
            .await
            .expect("saves")
            .into_iter()
            .map(|r| (r.status, r.outcome))
            .collect()
        })
    });
    assert_eq!(concentration.len(), 1, "one concentration save");
    if concentration[0].1.as_deref() == Some("failure") {
        assert!(
            pending_kinds(&mut db, &t)
                .iter()
                .any(|(kind, _)| kind == "effect_end")
        );
    }
}

#[test]
fn an_incapacitated_caster_is_offered_the_end_of_its_concentration() {
    let mut db = test_db();
    let t = table(&mut db);
    held_goblin(&mut db, &t, 100);
    let (gm, ogre) = (t.gm, t.ogre_actor);
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::effects::apply_condition_and_check_pg(
                c,
                SYSTEMS_DIR,
                ogre,
                "incapacitated",
                gm,
            )
            .await
            .expect("applied");
        })
    });
    assert!(
        pending_kinds(&mut db, &t)
            .iter()
            .any(|(kind, _)| kind == "effect_end")
    );
}

#[test]
fn a_new_concentration_effect_replaces_the_old() {
    let mut db = test_db();
    let t = table(&mut db);
    let first = held_goblin(&mut db, &t, 100);
    let second = held_goblin(&mut db, &t, 100);
    assert_ne!(first, second);
    let old = effect(&mut db, first);
    assert_eq!(old.status, "ended");
    assert_eq!(old.ended_reason.as_deref(), Some("concentration_replaced"));
    assert_eq!(effect(&mut db, second).status, "active");
}

/// Spec 126 T085: a condition held by an effect and by hand stays when the
/// effect ends; only the effect's own source goes.
#[test]
fn a_condition_from_two_sources_ended_by_one_stays() {
    let mut db = test_db();
    let t = table(&mut db);
    let effect_id = held_goblin(&mut db, &t, 100);
    let (actor, gm) = (t.goblin_actor, t.gm);
    db.run(move |c| {
        Box::pin(async move {
            crate::actor_conditions::apply_pg(c, SYSTEMS_DIR, actor, "paralyzed", gm, None)
                .await
                .expect("applied by hand");
            end_effect_pg(c, effect_id, "by_person", gm)
                .await
                .expect("ended");
        })
    });
    assert_eq!(
        sources(&mut db, t.goblin_actor, "paralyzed"),
        vec!["manual".to_string()]
    );
}

/// Spec 126 T085: a duration that starts outside a turn order has no turn
/// to end on. It stays active, with its length shown, until a person ends it.
#[test]
fn a_duration_outside_a_turn_order_waits_for_a_person() {
    let mut db = test_db();
    let t = table(&mut db);
    let roar = spell(
        &mut db,
        &t,
        t.ogre_actor,
        "Roar",
        json!({ "save": { "ability": "wisdom", "dc": { "fixed": 100 },
                          "onFail": { "damage": "none", "conditions": ["frightened"] },
                          "onSuccess": { "damage": "none" } },
                "duration": { "minutes": 1 } }),
        None,
    );
    let action = call(
        &mut db,
        t.gm,
        request(&t, Some(t.ogre), Some(roar), &[t.goblin]),
    )
    .expect("called");
    take(&mut db, t.gm, action.offers[0].id);
    let effect_id = action.effect_id.expect("a duration starts an effect");
    let row = effect(&mut db, effect_id);
    assert_eq!(row.status, "active");
    assert!(row.combat_id.is_none(), "no turn order to end it");
    assert!(row.ends_wall_clock.is_some(), "its length is shown");
    let gm = t.gm;
    db.run(move |c| {
        Box::pin(async move {
            end_effect_pg(c, effect_id, "by_person", gm)
                .await
                .expect("a person ends it");
        })
    });
    let row = effect(&mut db, effect_id);
    assert_eq!(row.status, "ended");
    assert_eq!(row.ended_reason.as_deref(), Some("by_person"));
    assert!(sources(&mut db, t.goblin_actor, "frightened").is_empty());
}

/// Spec 126 T085: concentration lost (here, to a new concentration spell)
/// leaves the old effect's awaited repeat save unrolled.
#[test]
fn a_save_from_a_lost_concentration_effect_is_not_rolled() {
    let mut db = test_db();
    let t = table(&mut db);
    let first = held_goblin(&mut db, &t, 100);
    let (gm, scene, world, goblin) = (t.gm, t.scene_id, t.world_id, t.goblin);
    let save_id = Uuid::now_v7();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_saves (id, world_id, scene_id, action_id, effect_id, cause,
                     target_token_id, ability, dc, status, visibility, created_by, updated_by)
                 VALUES ($1, $2, $3, $1, $4, 'repeat', $5, 'wisdom', 15, 'awaiting_roll',
                     'everyone', $6, $6)",
                save_id,
                world,
                scene,
                first,
                goblin,
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("an awaited save");
        })
    });
    held_goblin(&mut db, &t, 100);
    assert_eq!(
        effect(&mut db, first).ended_reason.as_deref(),
        Some("concentration_replaced")
    );
    let status: String = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!("SELECT status FROM world_saves WHERE id = $1", save_id)
                .fetch_one(c)
                .await
                .expect("the save")
        })
    });
    assert_eq!(status, "not_rolled");
}
