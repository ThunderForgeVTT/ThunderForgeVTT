//! Spec 046 T058: an attack's rules — C1, C2, C3, C4, C5, C10, multiattack,
//! and where a copy's defence comes from.
//!
//! C6 and C7/C8 through an offer are `offers_tests`; C7 and C8 themselves are
//! `hit_points_tests`; C9 is `budget_tests`. Redaction (§3) is `redaction_tests`.
//!
//! Spec 109: through sqlx — the fixtures are `combat::fixtures::pg`, and the
//! attack is `make_attack_pg`.

use super::*;
use crate::combat::fixtures::pg::*;
use crate::combat::records::*;
use crate::test_support::pg::{TestDb, test_db};

fn events(conn: &mut TestDb, world_id: Uuid, code: i32) -> Vec<serde_json::Value> {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT token_event FROM world_events
                 WHERE world_id = $1 AND event_code = $2 ORDER BY id",
                world_id,
                code,
            )
            .fetch_all(c)
            .await
            .expect("events")
            .into_iter()
            .flatten()
            .collect()
        })
    })
}

fn roll_records(conn: &mut TestDb, world_id: Uuid) -> i64 {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "n!" FROM world_roll_records WHERE world_id = $1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .expect("count rolls")
        })
    })
}

/// `make_attack_pg` on a connection of its own.
fn make(conn: &mut TestDb, user: Uuid, request: AttackRequest) -> Result<MadeAttack, FightRefusal> {
    conn.run(move |c| {
        Box::pin(
            async move { make_attack_pg(c, SYSTEMS_DIR, user, false, &request, &mut rng()).await },
        )
    })
}

fn auto_apply_on(conn: &mut TestDb, world_id: Uuid) {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET auto_apply_npc_damage = true WHERE id = $1",
                world_id
            )
            .execute(c)
            .await
            .expect("auto-apply on");
        })
    })
}

fn combat_auto_apply(conn: &mut TestDb, combat_id: Uuid, on: bool) {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_combats SET auto_apply = $2 WHERE id = $1",
                combat_id,
                Some(on),
            )
            .execute(c)
            .await
            .expect("the encounter's override");
        })
    })
}

// ---------------------------------------------------------------------------
// C2: control
// ---------------------------------------------------------------------------

#[test]
fn c2_a_player_cannot_attack_with_a_creature_they_do_not_control() {
    let mut conn = test_db();
    let t = table(&mut conn);

    // Aria is the player's; the stranger controls nothing.
    let refused = attack(&mut conn, t.stranger, t.aria, t.longsword, Some(t.goblin)).unwrap_err();
    assert_eq!(refused, FightRefusal::NotControlled);
    assert_eq!(refused.message(), "You do not control that creature");
    // Nor may the player swing the ogre's greatclub from the ogre.
    let refused = attack(&mut conn, t.player, t.ogre, t.greatclub, Some(t.aria)).unwrap_err();
    assert_eq!(refused, FightRefusal::NotControlled);
    assert_eq!(attacks_in(&mut conn, t.scene_id), 0, "nothing is recorded");
    assert_eq!(roll_records(&mut conn, t.world_id), 0, "nothing is rolled");

    // The controller, and a Game Master for any creature, may.
    attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("Aria's player");
    attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("the Game Master");
}

#[test]
fn a_player_attacks_only_with_what_their_creature_has() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let refused = attack(&mut conn, t.player, t.aria, t.greatclub, Some(t.goblin)).unwrap_err();
    assert!(matches!(refused, FightRefusal::NotFound(_)), "{refused:?}");
}

// ---------------------------------------------------------------------------
// C1: the turn
// ---------------------------------------------------------------------------

#[test]
fn c1_an_attack_on_somebody_elses_turn_is_refused_names_whose_and_spends_nothing() {
    let mut conn = test_db();
    let t = table(&mut conn);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut conn, &t);
    fight(&mut conn, &t, &[(t.aria, "Aria"), (t.ogre, "Ogre")], t.ogre);

    let refused = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).unwrap_err();
    assert_eq!(
        refused,
        FightRefusal::NotYourTurn("It is Ogre's turn".into())
    );
    assert_eq!(attacks_in(&mut conn, t.scene_id), 0);
    assert_eq!(roll_records(&mut conn, t.world_id), 0, "no die was rolled");
    assert_eq!(offers_in(&mut conn, t.world_id), 0);
}

#[test]
fn c1_a_reaction_is_not_held_to_the_turn() {
    let mut conn = test_db();
    let t = table(&mut conn);
    fight(&mut conn, &t, &[(t.aria, "Aria"), (t.ogre, "Ogre")], t.ogre);

    let made = make(
        &mut conn,
        t.player,
        AttackRequest {
            attacker: crate::combat::attack::Attacker::Token(t.aria),
            ability_id: Some(t.longsword),
            target_token_id: Some(t.ogre),
            action_cost: Some(ActionCost::Reaction),
            ..Default::default()
        },
    )
    .expect("a reaction between turns");
    assert_eq!(
        attack_row(&mut conn, made.attack_ids[0]).action_cost,
        "reaction"
    );
}

#[test]
fn c1_a_game_master_is_never_held_to_the_turn() {
    let mut conn = test_db();
    let t = table(&mut conn);
    fight(&mut conn, &t, &[(t.aria, "Aria"), (t.ogre, "Ogre")], t.aria);
    attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("on Aria's turn");
}

// ---------------------------------------------------------------------------
// The roll, the defence and the outcome
// ---------------------------------------------------------------------------

#[test]
fn a_hit_is_recorded_with_attacker_target_total_defence_and_damage() {
    let mut conn = test_db();
    let t = table(&mut conn);

    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.ogre)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.attacker_token_id, Some(t.aria));
    assert_eq!(row.target_token_id, Some(t.ogre));
    assert_eq!(row.outcome, OUTCOME_HIT);
    assert_eq!(
        row.defence,
        Some(OGRE_AC),
        "the ogre's armour class, read from its sheet"
    );
    assert_eq!(row.ability_name, "Longsword");
    assert!(row.to_hit_roll_id.is_some() && row.damage_roll_id.is_some());
    // Forty five-foot squares apart on the test scene's grid (5 units a cell,
    // anchored to its 100×100 map), measured from square to square.
    assert_eq!(row.distance, Some(200.0));
    assert_eq!(
        row.flags,
        vec![Some(FLAG_NO_REACH_DECLARED.to_string())],
        "a longsword that says nothing about reach is flagged so, and still made (C3)"
    );

    // Event 29 carries the attack's id and nothing else (contract §4).
    let announced = events(
        &mut conn,
        t.world_id,
        crate::world_events::EVENT_CODE_ATTACK_MADE,
    );
    assert_eq!(
        announced,
        vec![serde_json::json!({ "attackId": made.attack_ids[0] })]
    );

    // Spec 081 (research R4): each of the attack's rolls is announced like
    // any other, in the open, so every board animates it.
    let rolls = events(
        &mut conn,
        t.world_id,
        crate::world_events::EVENT_CODE_ROLL_MADE,
    );
    let to_hit = row.to_hit_roll_id.unwrap();
    let damage = row.damage_roll_id.unwrap();
    assert_eq!(
        rolls,
        vec![
            serde_json::json!({ "rollId": to_hit, "visibility": "everyone" }),
            serde_json::json!({ "rollId": damage, "visibility": "everyone" }),
        ]
    );
    let label: Option<String> = conn.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!("SELECT label FROM world_roll_records WHERE id = $1", to_hit)
                .fetch_one(c)
                .await
                .expect("the to-hit roll")
        })
    });
    assert!(label.is_some_and(|l| l.contains("Longsword")));
}

#[test]
fn a_copy_reads_its_defence_from_the_npc_it_copies() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.defence, Some(GOBLIN_AC));
    assert_eq!(row.outcome, OUTCOME_HIT);
}

#[test]
fn a_copy_whose_npc_is_gone_has_no_defence_and_offers_nothing() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let goblin_actor = t.goblin_actor;
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!("DELETE FROM world_actors WHERE id = $1", goblin_actor)
                .execute(c)
                .await
                .expect("delete the goblin NPC");
        })
    });

    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.defence, None);
    assert_eq!(row.outcome, OUTCOME_NO_DEFENCE);
    assert_eq!(row.damage_roll_id, None);
    assert!(made.offer_ids.is_empty());
    assert_eq!(
        copy_hp(&mut conn, t.goblin),
        GOBLIN_HP as i64,
        "and nothing changed"
    );
}

// ---------------------------------------------------------------------------
// C4: nothing is offered for a miss, or at nothing
// ---------------------------------------------------------------------------

#[test]
fn c4_a_miss_creates_no_offer_and_rolls_no_damage() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let made = attack(&mut conn, t.player, t.aria, t.whiff, Some(t.goblin)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.outcome, OUTCOME_MISS);
    assert_eq!(row.damage_roll_id, None);
    assert!(made.offer_ids.is_empty());
    assert_eq!(offers_in(&mut conn, t.world_id), 0);
}

#[test]
fn c4_an_attack_at_nothing_creates_no_offer() {
    let mut conn = test_db();
    let t = table(&mut conn);
    // Auto-apply on, to show a roll into the air applies to nothing either.
    auto_apply_on(&mut conn, t.world_id);
    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, None).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.outcome, OUTCOME_NO_TARGET);
    assert_eq!(row.target_token_id, None);
    assert!(made.offer_ids.is_empty());
    assert_eq!(offers_in(&mut conn, t.world_id), 0);
}

// ---------------------------------------------------------------------------
// C5: a hit offers, or auto-applies to what the Game Master runs
// ---------------------------------------------------------------------------

#[test]
fn c5_a_hit_creates_a_pending_offer_and_changes_nothing() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    assert_eq!(made.offer_ids.len(), 1);
    let offer = offer_row(&mut conn, made.offer_ids[0]);
    assert_eq!(offer.status, OFFER_PENDING);
    assert_eq!(offer.kind, OFFER_DAMAGE);
    assert_eq!(offer.amount, 5);
    assert_eq!(offer.target_token_id, t.goblin);
    assert!(!offer.target_linked, "made against a copy");
    assert_eq!(copy_hp(&mut conn, t.goblin), GOBLIN_HP as i64);
    let announced = events(
        &mut conn,
        t.world_id,
        crate::world_events::EVENT_CODE_OFFER_CHANGED,
    );
    assert_eq!(announced, vec![serde_json::json!({ "offerId": offer.id })]);
}

#[test]
fn c5_auto_apply_applies_a_hit_on_a_game_master_npc_in_the_same_action() {
    let mut conn = test_db();
    let t = table(&mut conn);
    auto_apply_on(&mut conn, t.world_id);

    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    let offer = offer_row(&mut conn, made.offer_ids[0]);
    assert_eq!(offer.status, OFFER_APPLIED);
    assert!(offer.resolved_at.is_some());
    assert_eq!(copy_hp(&mut conn, t.goblin), (GOBLIN_HP - 5) as i64);
}

#[test]
fn c5_damage_to_a_creature_a_player_controls_is_always_an_offer() {
    let mut conn = test_db();
    let t = table(&mut conn);
    auto_apply_on(&mut conn, t.world_id);
    let combat = fight(&mut conn, &t, &[(t.ogre, "Ogre"), (t.aria, "Aria")], t.ogre);
    combat_auto_apply(&mut conn, combat, true);

    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    let offer = offer_row(&mut conn, made.offer_ids[0]);
    assert_eq!(offer.status, OFFER_PENDING, "Aria is her player's to take");
    assert_eq!(actor_hp(&mut conn, t.aria_actor), ARIA_HP as i64);

    // An NPC a Game Master handed to a player is that player's, too.
    let (goblin, stranger) = (t.goblin, t.stranger);
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE tokens SET owner_user_id = $2 WHERE token_id = $1",
                goblin,
                Some(stranger),
            )
            .execute(c)
            .await
            .expect("give the goblin away");
        })
    });
    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.goblin)).expect("attack");
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_PENDING
    );
}

#[test]
fn c5_the_encounter_override_decides_over_the_world_setting() {
    let mut conn = test_db();
    let t = table(&mut conn);
    // The world says no; this encounter says yes.
    let combat = fight(
        &mut conn,
        &t,
        &[(t.aria, "Aria"), (t.goblin, "Goblin")],
        t.aria,
    );
    combat_auto_apply(&mut conn, combat, true);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_APPLIED
    );

    // And the other way: the world says yes, this encounter says no.
    auto_apply_on(&mut conn, t.world_id);
    combat_auto_apply(&mut conn, combat, false);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_PENDING
    );
}

#[test]
fn auto_apply_is_skipped_without_line_of_sight_unless_the_attack_ignores_walls() {
    // Phase 7 sets the flag; the rule that reads it is here.
    let flags = vec!["no_line_of_sight".to_string()];
    assert!(!auto_apply_holds(true, &[], &flags, true));
    assert!(auto_apply_holds(true, &[], &flags, false));
    assert!(auto_apply_holds(true, &[], &[], true));
    assert!(!auto_apply_holds(false, &[], &[], true));
    assert!(!auto_apply_holds(true, &[Uuid::now_v7()], &[], true));
}

#[test]
fn a_creature_with_no_hit_points_recorded_leaves_an_auto_applied_offer_pending() {
    let mut conn = test_db();
    let t = table(&mut conn);
    auto_apply_on(&mut conn, t.world_id);
    // A copy placed before its NPC's sheet had hit points.
    let bare = place(
        &mut conn,
        t.scene_id,
        Some(t.goblin_actor),
        Some(t.gm),
        false,
        None,
        "Bare",
        (50.0, 0.0),
    );
    let made =
        attack(&mut conn, t.player, t.aria, t.longsword, Some(bare)).expect("the attack stands");
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_PENDING
    );
}

// ---------------------------------------------------------------------------
// Multiattack (FR-044)
// ---------------------------------------------------------------------------

#[test]
fn a_multiattack_makes_one_row_per_part_each_against_its_own_target() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let fist = ability(&mut conn, t.world_id, t.gm, "Fist", "1d20+100", "2");
    let multi = ability(&mut conn, t.world_id, t.gm, "Multiattack", "1d20", "0");
    let parts = [t.greatclub, fist];
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_abilities SET multiattack = $2 WHERE id = $1",
                multi,
                &parts[..],
            )
            .execute(c)
            .await
            .expect("name its parts");
        })
    });

    let made = make(
        &mut conn,
        t.gm,
        AttackRequest {
            attacker: crate::combat::attack::Attacker::Token(t.ogre),
            ability_id: Some(multi),
            target_token_id: Some(t.aria),
            targets: Some(vec![t.aria, t.goblin]),
            ..Default::default()
        },
    )
    .expect("multiattack");
    assert_eq!(made.attack_ids.len(), 2);
    let first = attack_row(&mut conn, made.attack_ids[0]);
    let second = attack_row(&mut conn, made.attack_ids[1]);
    assert_eq!(first.ability_name, "Greatclub");
    assert_eq!(first.target_token_id, Some(t.aria));
    assert_eq!(first.multiattack_of, None, "the first part is the parent");
    assert_eq!(second.ability_name, "Fist");
    assert_eq!(second.target_token_id, Some(t.goblin));
    assert_eq!(second.multiattack_of, Some(first.id));
    assert_eq!(made.offer_ids.len(), 2, "each hit its own offer");
}

// ---------------------------------------------------------------------------
// C10: a paused world
// ---------------------------------------------------------------------------

#[test]
fn c10_a_paused_world_refuses_an_attack_before_anything_else() {
    let mut conn = test_db();
    let t = table(&mut conn);
    pause(&mut conn, &t);
    // Even from somebody who controls nothing: the pause speaks first.
    let refused = attack(&mut conn, t.stranger, t.aria, t.longsword, Some(t.goblin)).unwrap_err();
    assert!(matches!(refused, FightRefusal::Paused(_)), "{refused:?}");
    let refused = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).unwrap_err();
    assert!(matches!(refused, FightRefusal::Paused(_)), "{refused:?}");
    assert_eq!(attacks_in(&mut conn, t.scene_id), 0);
}

// ---------------------------------------------------------------------------
// Phase 7 (T079): reach, range and line of sight, from footprint to footprint
// ---------------------------------------------------------------------------

/// A 50-unit square grid anchored to a 1000×1000 map — its origin 10 cells
/// from the world origin on each axis — so the cell holding (q, r) here
/// has its centre at (50q + 25, 50r + 25). Five feet a cell.
fn open_grid(conn: &mut TestDb, t: &FightTable) {
    let scene_id = t.scene_id;
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE scenes SET grid_size = 50, width = 1000, height = 1000
                 WHERE scene_id = $1",
                scene_id
            )
            .execute(c)
            .await
            .expect("grid");
        })
    })
}

/// Stand a one-cell token in cell (q, r).
fn stand(conn: &mut TestDb, token: Uuid, q: i32, r: i32) {
    move_to(conn, token, 50.0 * q as f64 + 25.0, 50.0 * r as f64 + 25.0);
}

fn move_to(conn: &mut TestDb, token: Uuid, x: f64, y: f64) {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE tokens SET x = $2, y = $3 WHERE token_id = $1",
                token,
                x,
                y
            )
            .execute(c)
            .await
            .expect("move");
        })
    })
}

fn set_reach(
    conn: &mut TestDb,
    ability: Uuid,
    reach: Option<f64>,
    range: (Option<f64>, Option<f64>),
    needs_line_of_sight: bool,
) {
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_abilities
                 SET reach = $2, range_normal = $3, range_long = $4, needs_line_of_sight = $5
                 WHERE id = $1",
                ability,
                reach,
                range.0,
                range.1,
                needs_line_of_sight,
            )
            .execute(c)
            .await
            .expect("set reach");
        })
    })
}

fn set_size(conn: &mut TestDb, actor: Uuid, size: &str) {
    let trait_data = serde_json::json!({ "class": "monster", "level": 1, "size": size });
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
                actor,
                trait_data,
            )
            .execute(c)
            .await
            .expect("set size");
        })
    })
}

fn flags_of(row: &AttackRecord) -> Vec<String> {
    row.flags.iter().flatten().cloned().collect()
}

fn preview(
    conn: &mut TestDb,
    user: Uuid,
    attacker: Uuid,
    ability: Uuid,
    target: Uuid,
) -> AttackPreview {
    conn.run(move |c| {
        Box::pin(async move {
            preview_attack_pg(
                c,
                SYSTEMS_DIR,
                user,
                false,
                &AttackRequest {
                    attacker: crate::combat::attack::Attacker::Token(attacker),
                    ability_id: Some(ability),
                    target_token_id: Some(target),
                    ..Default::default()
                },
            )
            .await
            .expect("preview")
        })
    })
}

#[test]
fn within_reach_is_unflagged_and_four_squares_away_is_out_of_reach_and_still_made() {
    let mut conn = test_db();
    let t = table(&mut conn);
    open_grid(&mut conn, &t);
    set_reach(&mut conn, t.longsword, Some(5.0), (None, None), true);
    stand(&mut conn, t.aria, 0, 0);
    stand(&mut conn, t.ogre, 10, 10);

    stand(&mut conn, t.goblin, 1, 1);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("adjacent");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, Some(5.0), "a diagonal neighbour is five feet");
    assert!(flags_of(&row).is_empty(), "{:?}", row.flags);

    // SC-004: four squares away. Warned before, flagged after, never refused.
    stand(&mut conn, t.goblin, 4, 0);
    let warned = preview(&mut conn, t.player, t.aria, t.longsword, t.goblin);
    assert_eq!(warned.distance, Some(20.0));
    assert_eq!(warned.flags, [FLAG_OUT_OF_REACH]);
    assert_eq!(warned.reach.reach, Some(5.0));
    assert_eq!(warned.unit_label, "ft");
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin))
        .expect("C3: out of reach is not refused");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, Some(20.0));
    assert_eq!(flags_of(&row), [FLAG_OUT_OF_REACH]);
    assert_eq!(row.outcome, OUTCOME_HIT, "and it is rolled and judged");
    assert_eq!(made.offer_ids.len(), 1, "and its hit offered");
}

#[test]
fn a_ranged_attack_is_flagged_long_range_then_beyond_range() {
    let mut conn = test_db();
    let t = table(&mut conn);
    open_grid(&mut conn, &t);
    // A shortbow scaled down to the board: 20 ft normal, 40 ft long.
    set_reach(&mut conn, t.longsword, None, (Some(20.0), Some(40.0)), true);
    stand(&mut conn, t.aria, 0, 0);
    stand(&mut conn, t.ogre, 20, 20);

    for (column, expected) in [
        (4, vec![]),
        (5, vec![FLAG_LONG_RANGE]),
        (8, vec![FLAG_LONG_RANGE]),
        (9, vec![FLAG_BEYOND_RANGE]),
    ] {
        stand(&mut conn, t.goblin, column, 0);
        let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin))
            .expect("never refused");
        let row = attack_row(&mut conn, made.attack_ids[0]);
        assert_eq!(flags_of(&row), expected, "{column} squares");
        assert_eq!(
            preview(&mut conn, t.player, t.aria, t.longsword, t.goblin).flags,
            expected,
            "the preview warns with the same measurement ({column} squares)"
        );
    }
}

#[test]
fn an_attack_that_declares_no_reach_is_flagged_so() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    assert_eq!(
        flags_of(&attack_row(&mut conn, made.attack_ids[0])),
        [FLAG_NO_REACH_DECLARED]
    );
    // At nothing, there is nothing to measure.
    let made = attack(&mut conn, t.player, t.aria, t.longsword, None).expect("into the air");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, None);
    assert!(flags_of(&row).is_empty());
}

#[test]
fn a_large_creatures_reach_is_its_attacks_measured_from_every_square_it_fills() {
    let mut conn = test_db();
    let t = table(&mut conn);
    open_grid(&mut conn, &t);
    set_size(&mut conn, t.ogre_actor, "large");
    set_reach(&mut conn, t.greatclub, Some(5.0), (None, None), true);
    // The ogre fills cells (0,0)..(1,1); its centre is the vertex (50, 50).
    move_to(&mut conn, t.ogre, 50.0, 50.0);
    stand(&mut conn, t.goblin, 20, 20);

    // Aria diagonal to its lower-left square. From the cell holding the
    // ogre's centre she would be two squares off; from the squares it fills
    // she is adjacent.
    stand(&mut conn, t.aria, -1, -1);
    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, Some(5.0));
    assert!(flags_of(&row).is_empty(), "{:?}", row.flags);
    stand(&mut conn, t.aria, 2, 1);
    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    assert!(
        flags_of(&attack_row(&mut conn, made.attack_ids[0])).is_empty(),
        "adjacent to its right-hand squares"
    );

    // Two squares off: being Large does not give it ten feet (FR-032, US4 #4).
    stand(&mut conn, t.aria, 3, 0);
    let made = attack(&mut conn, t.gm, t.ogre, t.greatclub, Some(t.aria)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, Some(10.0));
    assert_eq!(flags_of(&row), [FLAG_OUT_OF_REACH]);

    // And a Medium hero is measured to the ogre the same way round.
    stand(&mut conn, t.aria, -1, 1);
    set_reach(&mut conn, t.longsword, Some(5.0), (None, None), true);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.ogre)).expect("attack");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(row.distance, Some(5.0));
    assert!(flags_of(&row).is_empty());
}

#[test]
fn no_line_of_sight_is_flagged_and_skips_auto_apply_unless_the_attack_ignores_walls() {
    let mut conn = test_db();
    let t = table(&mut conn);
    open_grid(&mut conn, &t);
    auto_apply_on(&mut conn, t.world_id);
    set_reach(&mut conn, t.longsword, Some(5.0), (None, None), true);
    stand(&mut conn, t.aria, 0, 0);
    stand(&mut conn, t.goblin, 1, 0);
    stand(&mut conn, t.ogre, 20, 20);
    // A wall between them, on the line x = 50.
    wall(&mut conn, &t, (50.0, -500.0), (50.0, 500.0));

    let made =
        attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("C3: not refused");
    let row = attack_row(&mut conn, made.attack_ids[0]);
    assert_eq!(flags_of(&row), [FLAG_NO_LINE_OF_SIGHT]);
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_PENDING,
        "FR-007: a hit without line of sight is not auto-applied"
    );
    assert_eq!(copy_hp(&mut conn, t.goblin), GOBLIN_HP as i64);

    // An attack that goes through walls is not flagged, and is applied.
    set_reach(&mut conn, t.longsword, Some(5.0), (None, None), false);
    let made = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).expect("attack");
    assert!(flags_of(&attack_row(&mut conn, made.attack_ids[0])).is_empty());
    assert_eq!(
        offer_row(&mut conn, made.offer_ids[0]).status,
        OFFER_APPLIED
    );
    assert_eq!(copy_hp(&mut conn, t.goblin), (GOBLIN_HP - 5) as i64);
}

#[test]
fn a_reach_warning_never_stands_in_front_of_the_turn() {
    let mut conn = test_db();
    let t = table(&mut conn);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut conn, &t);
    open_grid(&mut conn, &t);
    set_reach(&mut conn, t.longsword, Some(5.0), (None, None), true);
    stand(&mut conn, t.aria, 0, 0);
    stand(&mut conn, t.goblin, 4, 0);
    stand(&mut conn, t.ogre, 20, 20);
    fight(&mut conn, &t, &[(t.aria, "Aria"), (t.ogre, "Ogre")], t.ogre);

    // The preview says both: whose turn it is, and that it is out of reach.
    let warned = preview(&mut conn, t.player, t.aria, t.longsword, t.goblin);
    assert!(!warned.turn.allowed);
    assert_eq!(warned.turn.active_label.as_deref(), Some("Ogre"));
    assert_eq!(warned.flags, [FLAG_OUT_OF_REACH]);
    // The attack is refused for the turn (C1), and for nothing else.
    let refused = attack(&mut conn, t.player, t.aria, t.longsword, Some(t.goblin)).unwrap_err();
    assert_eq!(
        refused,
        FightRefusal::NotYourTurn("It is Ogre's turn".into())
    );
    assert_eq!(attacks_in(&mut conn, t.scene_id), 0);
}

#[test]
fn a_tokens_footprint_is_its_actors_size_or_its_npcs_and_one_square_otherwise() {
    let mut conn = test_db();
    let t = table(&mut conn);
    let marker = place(
        &mut conn,
        t.scene_id,
        None,
        Some(t.gm),
        false,
        None,
        "Marker",
        (0.0, 0.0),
    );
    let footprints = footprints_of_scene(&mut conn, t.scene_id);
    assert!(
        [t.aria, t.goblin, t.ogre, marker]
            .iter()
            .all(|token| footprints[token] == 1.0),
        "no sizes recorded: every token fills one square"
    );

    set_size(&mut conn, t.ogre_actor, "large"); // linked
    set_size(&mut conn, t.goblin_actor, "huge"); // the goblin copy's NPC
    let footprints = footprints_of_scene(&mut conn, t.scene_id);
    assert_eq!(
        footprints[&t.ogre], 2.0,
        "a linked token is its actor's size"
    );
    assert_eq!(footprints[&t.goblin], 3.0, "a copy is its NPC's size");
    assert_eq!(footprints[&t.aria], 1.0);
    assert_eq!(footprints[&marker], 1.0, "a token with no actor fills one");

    set_size(&mut conn, t.ogre_actor, "tiny");
    let footprints = footprints_of_scene(&mut conn, t.scene_id);
    assert_eq!(footprints[&t.ogre], 0.5, "and it follows the sheet");
}

fn footprints_of_scene(conn: &mut TestDb, scene_id: Uuid) -> std::collections::HashMap<Uuid, f32> {
    conn.run(move |c| {
        Box::pin(async move {
            crate::combat::size::footprints_in_scene_pg(c, SYSTEMS_DIR, scene_id)
                .await
                .expect("sizes")
        })
    })
}
