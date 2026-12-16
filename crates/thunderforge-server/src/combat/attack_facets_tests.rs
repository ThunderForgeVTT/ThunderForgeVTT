//! Spec 084 US1: an attack's to-hit is rolled with advantage or
//! disadvantage, judged on the die kept, and says whose attack it was.

use uuid::Uuid;

use crate::combat::attack::{ActionCost, AttackRequest, Attacker, FightRefusal, make_attack_pg};
use crate::combat::fixtures::pg::*;
use crate::combat::lair::LAIR_NO_ADVANTAGE;
use crate::graphql::mutations_combat::{CombatantKind, StartCombatInput, start_combat_impl};
use crate::graphql::mutations_combat_lair::add_lair_combatant_impl;
use crate::models::RollRecord;
use crate::test_support::pg::{TestDb, test_db};
use crate::test_support::test_app_state;
use thunderforge_canvas_core::roll_facets::Advantage;
use thunderforge_dice::RollResolution;

fn roll_row(conn: &mut TestDb, id: Uuid) -> RollRecord {
    conn.run(move |c| {
        Box::pin(async move {
            crate::rolls::reroll::roll_record_pg(c, id)
                .await
                .expect("the roll")
                .expect("the roll")
        })
    })
}

fn attack_with(
    conn: &mut TestDb,
    t: &FightTable,
    ability: Uuid,
    target: Uuid,
    advantage: Advantage,
) -> Result<crate::combat::attack::MadeAttack, FightRefusal> {
    let (player, aria) = (t.player, t.aria);
    conn.run(move |c| {
        Box::pin(async move {
            make_attack_pg(
                c,
                SYSTEMS_DIR,
                player,
                false,
                &AttackRequest {
                    attacker: Attacker::Token(aria),
                    ability_id: Some(ability),
                    target_token_id: Some(target),
                    advantage,
                    ..Default::default()
                },
                &mut rng(),
            )
            .await
        })
    })
}

#[test]
fn an_attack_with_advantage_rolls_two_d20s_for_the_to_hit_and_names_the_attacker() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let made = attack_with(&mut conn, &t, t.longsword, t.ogre, Advantage::Advantage)
        .expect("Aria attacks with advantage");
    let row = attack_row(&mut conn, made.attack_ids[0]);

    let to_hit = roll_row(&mut conn, row.to_hit_roll_id.expect("a to-hit"));
    assert_eq!(to_hit.formula, "2d20kh1 + 100");
    assert_eq!(to_hit.roll_kind.as_deref(), Some("to_hit"));
    assert_eq!(to_hit.actor_id, Some(t.aria_actor));
    assert_eq!(to_hit.facet_ids(), vec!["advantage".to_string()]);

    // Damage never takes the choice.
    let damage = roll_row(&mut conn, row.damage_roll_id.expect("a hit rolls damage"));
    assert_eq!(damage.formula, "5");
    assert_eq!(damage.roll_kind.as_deref(), Some("damage"));
    assert_eq!(damage.actor_id, Some(t.aria_actor));
    assert!(damage.facet_ids().is_empty());
}

#[test]
fn the_hit_is_judged_on_the_die_kept() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let sling = ability(&mut conn, t.world_id, t.gm, "Sling", "1d20", "3");
    attach(&mut conn, t.aria_actor, sling);

    for (advantage, keep) in [
        (
            Advantage::Advantage,
            Iterator::max as fn(std::vec::IntoIter<i64>) -> Option<i64>,
        ),
        (Advantage::Disadvantage, Iterator::min),
    ] {
        let made = attack_with(&mut conn, &t, sling, t.goblin, advantage).expect("attack");
        let row = attack_row(&mut conn, made.attack_ids[0]);
        let to_hit = roll_row(&mut conn, row.to_hit_roll_id.expect("a to-hit"));
        let resolution: RollResolution = serde_json::from_value(to_hit.detail).expect("detail");
        let dice: Vec<i64> = resolution.dice.iter().map(|d| d.final_value).collect();
        assert_eq!(dice.len(), 2, "{advantage:?} rolls two d20s");
        let kept = keep(dice.into_iter()).expect("two dice") as f64;
        assert_eq!(to_hit.result_value, kept, "{advantage:?} keeps one die");
        let expected = thunderforge_combat::attack::judge(true, Some(GOBLIN_AC), kept);
        assert_eq!(row.outcome, expected, "{advantage:?} is judged on {kept}");
    }
}

#[tokio::test]
async fn a_lairs_attack_has_no_actor_and_refuses_advantage() {
    let mut state = test_app_state();
    state.directories.systems_dir = SYSTEMS_DIR.to_string();
    let mut db = test_db();
    let t = table(&mut db);
    let combat = start_combat_impl(
        &state,
        t.gm,
        false,
        StartCombatInput {
            world_id: t.world_id,
            scene_id: Some(t.scene_id),
        },
    )
    .await
    .expect("started");
    let combat = add_lair_combatant_impl(&state, t.gm, false, combat.id, "The Crypt".into())
        .await
        .expect("lair");
    let lair = combat
        .combatants
        .iter()
        .find(|c| c.kind == CombatantKind::Lair)
        .expect("lair")
        .id;
    let rocks = ability(&mut db, t.world_id, t.gm, "Falling Rocks", "1d20+100", "4");
    let request = |advantage| AttackRequest {
        attacker: Attacker::Lair(lair),
        ability_id: Some(rocks),
        target_token_id: Some(t.aria),
        action_cost: Some(ActionCost::Action),
        advantage,
        ..Default::default()
    };

    let mut conn = state.pg.acquire().await.expect("conn");
    let refused = make_attack_pg(
        &mut conn,
        SYSTEMS_DIR,
        t.gm,
        false,
        &request(Advantage::Advantage),
        &mut rng(),
    )
    .await;
    assert_eq!(
        refused.unwrap_err(),
        FightRefusal::Invalid(LAIR_NO_ADVANTAGE.to_string())
    );

    let made = make_attack_pg(
        &mut conn,
        SYSTEMS_DIR,
        t.gm,
        false,
        &request(Advantage::Normal),
        &mut rng(),
    )
    .await
    .expect("the lair acts");
    let row = attack_row(&mut db, made.attack_ids[0]);
    let to_hit = roll_row(&mut db, row.to_hit_roll_id.expect("a to-hit"));
    assert_eq!(to_hit.formula, "1d20+100");
    assert_eq!(to_hit.actor_id, None);
    assert_eq!(to_hit.roll_kind.as_deref(), Some("to_hit"));
}

/// Spec 084 US6 (research R6): Great Weapon Fighting, on a hit's damage.
mod great_weapon_fighting {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use serde_json::json;
    use thunderforge_dice::PlaceholderBindings;

    /// A weapon Aria carries: certain to hit, `2d6` damage.
    fn weapon(conn: &mut TestDb, t: &FightTable, reach: f64, properties: &[&str]) -> Uuid {
        let item = crate::test_support::pg::insert_test_item(conn, t.world_id, t.gm);
        let properties: Vec<String> = properties.iter().map(|p| p.to_string()).collect();
        let aria_actor = t.aria_actor;
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_items SET name = 'Greatsword', reach = $2, properties = $3
                     WHERE id = $1",
                    item,
                    Some(reach),
                    &properties[..],
                )
                .execute(&mut *c)
                .await
                .expect("the weapon");
                for (order, (kind, formula)) in [("attack_roll", "1d20+100"), ("damage", "2d6")]
                    .into_iter()
                    .enumerate()
                {
                    sqlx::query!(
                        "INSERT INTO world_item_effects
                             (id, item_id, effect_type, formula, target, sort_order)
                         VALUES ($1, $2, $3, $4, 'one creature', $5)",
                        Uuid::now_v7(),
                        item,
                        kind,
                        formula,
                        order as i32,
                    )
                    .execute(&mut *c)
                    .await
                    .expect("an effect");
                }
                sqlx::query!(
                    "INSERT INTO world_actor_inventory
                         (id, actor_id, item_id, item_name_snapshot, quantity)
                     VALUES ($1, $2, $3, 'Greatsword', 1)",
                    Uuid::now_v7(),
                    aria_actor,
                    Some(item),
                )
                .execute(&mut *c)
                .await
                .expect("carried");
            })
        });
        item
    }

    /// The first seed whose to-hit, then `2d6`, rolls the damage dice `[1, 5]`.
    fn seed_for_one_and_five() -> u64 {
        let bindings = PlaceholderBindings::default();
        (0..10_000)
            .find(|seed| {
                let mut rng = StdRng::seed_from_u64(*seed);
                thunderforge_combat::attack::roll("1d20 + 100", &bindings, &mut rng).unwrap();
                let (damage, _) =
                    thunderforge_combat::attack::roll("2d6", &bindings, &mut rng).unwrap();
                let raw: Vec<i64> = damage.dice.iter().map(|d| d.rolls[0]).collect();
                raw == [1, 5]
            })
            .expect("a seed")
    }

    /// Aria, with Great Weapon Fighting, hits `target` with a weapon of
    /// `reach` marked `properties`: the damage dice's final values and tags.
    fn hit(
        target: fn(&FightTable) -> Uuid,
        reach: f64,
        properties: &[&str],
    ) -> (Vec<i64>, Vec<String>) {
        let mut conn = test_db();
        let t = table(&mut conn);
        let aria_actor = t.aria_actor;
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
                    aria_actor,
                    json!({ "facets": ["great_weapon_fighting"] }),
                )
                .execute(c)
                .await
                .expect("the fighting style");
            })
        });
        let item = weapon(&mut conn, &t, reach, properties);
        let (player, aria, target) = (t.player, t.aria, target(&t));
        let seed = seed_for_one_and_five();
        let made = conn
            .run(move |c| {
                Box::pin(async move {
                    make_attack_pg(
                        c,
                        SYSTEMS_DIR,
                        player,
                        false,
                        &AttackRequest {
                            attacker: Attacker::Token(aria),
                            item_id: Some(item),
                            target_token_id: Some(target),
                            ..Default::default()
                        },
                        &mut StdRng::seed_from_u64(seed),
                    )
                    .await
                })
            })
            .expect("Aria swings");
        let row = attack_row(&mut conn, made.attack_ids[0]);
        assert_eq!(row.outcome, "hit");
        let damage = roll_row(&mut conn, row.damage_roll_id.expect("damage rolled"));
        assert_eq!(damage.roll_kind.as_deref(), Some("damage"));
        let resolution: RollResolution = serde_json::from_value(damage.detail).unwrap();
        let values = resolution.dice.iter().map(|d| d.final_value).collect();
        (values, damage.facets.into_iter().flatten().collect())
    }

    #[test]
    fn a_two_handed_melee_hit_treats_a_one_as_a_three() {
        let (values, facets) = hit(|t| t.goblin, 100.0, &["two_handed", "heavy"]);
        assert_eq!(values, [3, 5]);
        assert_eq!(facets, ["great_weapon_fighting"]);
    }

    #[test]
    fn at_range_or_one_handed_the_one_stands() {
        // The goblin is 100 units off and the ogre 200: beyond the reach, the
        // swing is not a melee attack.
        assert_eq!(
            hit(|t| t.ogre, 100.0, &["two_handed"]),
            (vec![1, 5], vec![])
        );
        assert_eq!(hit(|t| t.goblin, 100.0, &[]), (vec![1, 5], vec![]));
    }
}
