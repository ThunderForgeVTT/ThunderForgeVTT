//! Spec 126 T017: the effective set (sources, implications, levels), what
//! conditions do to a roll, how advantage combines, and what they forbid.
//! The conditions here are a test system's, shaped like the ones the 5e pack
//! declares, so the crate stays free of any system's names.

use serde_json::json;

use super::*;
use crate::manifest::{AdvantageRule, Apply, Restriction, RollEffectKind, RollSide};

fn declared() -> Vec<ConditionRules> {
    conditions_from_manifest(&json!({
        "conditions": [
            { "id": "out", "effects": { "restrict": ["actions", "reactions"] } },
            { "id": "down", "effects": {
                "rolls": [
                    { "on": "rolls_by", "kinds": ["to_hit"], "apply": "disadvantage" },
                    { "on": "rolls_against", "kinds": ["to_hit"], "when": { "withinFeet": 5 }, "apply": "advantage" },
                    { "on": "rolls_against", "kinds": ["to_hit"], "when": { "beyondFeet": 5 }, "apply": "disadvantage" }
                ],
                "speed": { "standUpCost": "half" } } },
            { "id": "frozen", "effects": {
                "implies": ["out"],
                "speed": { "set": 0 },
                "rolls": [
                    { "on": "rolls_against", "kinds": ["to_hit"], "apply": "advantage" },
                    { "on": "rolls_against", "kinds": ["to_hit"], "when": { "withinFeet": 5 }, "apply": "crit_on_hit" },
                    { "on": "rolls_by", "kinds": ["check"], "checks": ["saveMight", "saveGrace"], "apply": "auto_fail" }
                ] } },
            { "id": "asleep", "effects": { "implies": ["out", "down"] } },
            { "id": "sick", "effects": { "rolls": [
                { "on": "rolls_by", "kinds": ["to_hit"], "apply": "disadvantage" },
                { "on": "rolls_by", "kinds": ["check"], "checkGroups": ["abilities", "skills"], "apply": "disadvantage" }
            ] } },
            { "id": "scared", "effects": { "rolls": [
                { "on": "rolls_by", "kinds": ["to_hit"], "when": { "sourceInSight": true }, "apply": "disadvantage" }
            ] } },
            { "id": "tired", "levels": { "max": 6 }, "effects": {
                "rolls": [ { "on": "rolls_by", "kinds": ["to_hit", "check"], "apply": "penalty", "perLevel": 2 } ],
                "speed": { "minusPerLevel": 5 } } },
            { "id": "loop_a", "effects": { "implies": ["loop_b"] } },
            { "id": "loop_b", "effects": { "implies": ["loop_a"] } },
            { "id": "label_only" }
        ]
    }))
}

fn row(id: &str, source: &str) -> HeldRow {
    HeldRow {
        condition_id: id.to_string(),
        source_key: source.to_string(),
        level: None,
    }
}

fn holding(rows: &[HeldRow]) -> EffectiveConditions {
    effective(rows, &declared())
}

fn attack<'a>(
    roller: Option<&'a EffectiveConditions>,
    target: Option<&'a EffectiveConditions>,
    distance: Distance,
) -> RollInput<'a> {
    RollInput {
        kind: RollEffectKind::ToHit,
        check_id: None,
        check_group: None,
        roller,
        target,
        distance,
        source_in_sight: None,
    }
}

fn check<'a>(roller: &'a EffectiveConditions, id: &'a str, group: &'a str) -> RollInput<'a> {
    RollInput {
        kind: RollEffectKind::Check,
        check_id: Some(id),
        check_group: Some(group),
        roller: Some(roller),
        target: None,
        distance: Distance::Unknown,
        source_in_sight: None,
    }
}

#[test]
fn a_condition_held_by_two_sources_stays_until_both_are_gone() {
    let both = holding(&[row("down", "manual"), row("down", "effect-1")]);
    assert_eq!(both.held["down"].sources, vec!["manual", "effect-1"]);
    let one = holding(&[row("down", "effect-1")]);
    assert!(one.holds("down"));
    let none = holding(&[]);
    assert!(!none.holds("down"));
}

#[test]
fn an_undeclared_row_is_inert() {
    let conditions = holding(&[row("vanished", "manual")]);
    assert!(!conditions.holds("vanished"));
    assert!(conditions.held.is_empty());
}

#[test]
fn implied_conditions_are_derived_and_end_with_what_implied_them() {
    let asleep = holding(&[row("asleep", "manual")]);
    assert!(asleep.holds("out") && asleep.holds("down"));
    assert_eq!(
        asleep.implied(),
        vec!["down".to_string(), "out".to_string()]
    );
    assert_eq!(asleep.held["out"].implied_by, vec!["asleep"]);
    assert!(asleep.held["out"].sources.is_empty());

    // FR-004: ending the implying condition keeps the one applied on its own.
    let frozen_and_out = holding(&[row("frozen", "manual"), row("out", "manual")]);
    assert_eq!(frozen_and_out.held["out"].sources, vec!["manual"]);
    let out_alone = holding(&[row("out", "manual")]);
    assert!(out_alone.holds("out"));
    assert!(out_alone.implied().is_empty());
}

#[test]
fn a_cycle_of_implications_ends() {
    let conditions = holding(&[row("loop_a", "manual")]);
    assert!(conditions.holds("loop_a") && conditions.holds("loop_b"));
}

#[test]
fn a_level_is_the_highest_over_rows_and_capped() {
    let mut a = row("tired", "manual");
    a.level = Some(2);
    let mut b = row("tired", "effect-1");
    b.level = Some(9);
    let conditions = holding(&[a.clone()]);
    assert_eq!(conditions.held["tired"].level, Some(2));
    let capped = holding(&[a, b]);
    assert_eq!(capped.held["tired"].level, Some(6));
    // A levelled condition with no level stored is level 1.
    let bare = holding(&[row("tired", "manual")]);
    assert_eq!(bare.held["tired"].level, Some(1));
}

#[test]
fn attacks_against_a_downed_creature_depend_on_distance() {
    let target = holding(&[row("down", "manual")]);
    let near = modify(&attack(None, Some(&target), Distance::Measured(5.0)));
    assert!(near.advantage && !near.disadvantage);
    assert_eq!(
        near.reasons,
        vec![ConditionReason {
            condition: "down".into(),
            apply: Apply::Advantage,
            on: RollSide::RollsAgainst
        }]
    );
    assert_eq!(near.reasons[0].facet(), "condition:down:advantage");

    let far = modify(&attack(None, Some(&target), Distance::Measured(30.0)));
    assert!(far.disadvantage && !far.advantage);
    assert_eq!(far.reasons[0].facet(), "condition:down:disadvantage");

    let declared_near = modify(&attack(
        None,
        Some(&target),
        Distance::Declared { within: true },
    ));
    assert!(declared_near.advantage && declared_near.distance_declared);

    let unknown = modify(&attack(None, Some(&target), Distance::Unknown));
    assert!(!unknown.advantage && !unknown.disadvantage);
    assert!(unknown.distance_unknown);
    assert!(unknown.reasons.is_empty());
}

#[test]
fn a_frozen_target_is_hit_critically_only_up_close() {
    let target = holding(&[row("frozen", "manual")]);
    let near = modify(&attack(None, Some(&target), Distance::Measured(5.0)));
    assert!(near.advantage);
    assert_eq!(near.crit_on_hit.as_deref(), Some("frozen"));
    assert!(
        near.reasons
            .iter()
            .any(|r| r.facet() == "condition:frozen:crit_on_hit")
    );
    let far = modify(&attack(None, Some(&target), Distance::Measured(10.0)));
    assert!(far.advantage);
    assert_eq!(far.crit_on_hit, None);
}

#[test]
fn a_roller_s_own_conditions_shape_its_rolls() {
    let sick = holding(&[row("sick", "manual")]);
    let to_hit = modify(&attack(Some(&sick), None, Distance::Unknown));
    assert!(to_hit.disadvantage);
    assert_eq!(to_hit.reasons[0].facet(), "condition:sick:disadvantage");

    let ability = modify(&check(&sick, "might", "abilities"));
    assert!(ability.disadvantage);
    let save = modify(&check(&sick, "saveMight", "saves"));
    assert!(!save.disadvantage, "a save is not in the declared groups");
}

#[test]
fn named_saves_fail_automatically() {
    let frozen = holding(&[row("frozen", "manual")]);
    let might = modify(&check(&frozen, "saveMight", "saves"));
    assert!(might.auto_fail);
    assert_eq!(might.reasons[0].facet(), "condition:frozen:auto_fail");
    let wits = modify(&check(&frozen, "saveWits", "saves"));
    assert!(!wits.auto_fail);
}

#[test]
fn a_sight_bound_effect_applies_unless_the_source_is_out_of_sight() {
    let scared = holding(&[row("scared", "manual")]);
    let unknown = modify(&attack(Some(&scared), None, Distance::Unknown));
    assert!(unknown.disadvantage);
    let mut input = attack(Some(&scared), None, Distance::Unknown);
    input.source_in_sight = Some(false);
    assert!(!modify(&input).disadvantage);
}

#[test]
fn exhaustion_like_levels_reduce_every_d20_test() {
    let mut tired = row("tired", "manual");
    tired.level = Some(3);
    let conditions = holding(&[tired]);
    let to_hit = modify(&attack(Some(&conditions), None, Distance::Unknown));
    assert_eq!(to_hit.penalty, 6);
    assert_eq!(to_hit.reasons[0].facet(), "condition:tired:penalty");
    let save = modify(&check(&conditions, "saveMight", "saves"));
    assert_eq!(save.penalty, 6);
}

#[test]
fn advantage_and_disadvantage_cancel_under_the_rule() {
    let target = holding(&[row("down", "manual")]);
    let sick = holding(&[row("sick", "manual")]);
    let both = modify(&attack(Some(&sick), Some(&target), Distance::Measured(5.0)));
    assert!(both.advantage && both.disadvantage);
    let cancel = Some(AdvantageRule::Cancel);
    assert_eq!(combine(cancel, Edge::Normal, &both), Edge::Normal);

    let only_advantage = modify(&attack(None, Some(&target), Distance::Measured(5.0)));
    assert_eq!(
        combine(cancel, Edge::Normal, &only_advantage),
        Edge::Advantage
    );
    assert_eq!(
        combine(cancel, Edge::Disadvantage, &only_advantage),
        Edge::Normal
    );
    assert_eq!(
        combine(cancel, Edge::Advantage, &only_advantage),
        Edge::Advantage
    );

    let only_disadvantage = modify(&attack(Some(&sick), None, Distance::Unknown));
    assert_eq!(
        combine(cancel, Edge::Advantage, &only_disadvantage),
        Edge::Normal
    );
    assert_eq!(
        combine(cancel, Edge::Normal, &only_disadvantage),
        Edge::Disadvantage
    );

    // No rule: the roller's choice stands.
    assert_eq!(combine(None, Edge::Normal, &only_advantage), Edge::Normal);
}

#[test]
fn what_conditions_forbid_names_the_condition() {
    let asleep = holding(&[row("asleep", "manual")]);
    let forbidden = restrictions(&asleep);
    assert!(forbidden.contains(&(Restriction::Actions, "out".to_string())));
    assert!(forbidden.contains(&(Restriction::Reactions, "out".to_string())));
    assert!(restrictions(&holding(&[])).is_empty());
}

#[test]
fn speed_follows_conditions() {
    let frozen = holding(&[row("frozen", "manual")]);
    let held = speed(&frozen, 30);
    assert_eq!(held.speed, 0);
    assert_eq!(held.reasons, vec!["frozen".to_string()]);

    let mut tired = row("tired", "manual");
    tired.level = Some(2);
    let slowed = speed(&holding(&[tired]), 30);
    assert_eq!(slowed.speed, 20);

    let down = speed(&holding(&[row("down", "manual")]), 30);
    assert_eq!(down.speed, 30);
    assert_eq!(down.stand_up_half.as_deref(), Some("down"));

    assert_eq!(speed(&holding(&[]), 30).speed, 30);
}

#[test]
fn a_label_only_condition_does_nothing() {
    let conditions = holding(&[row("label_only", "manual")]);
    assert!(conditions.holds("label_only"));
    let roll = modify(&attack(
        Some(&conditions),
        Some(&conditions),
        Distance::Measured(5.0),
    ));
    assert_eq!(roll, RollModification::default());
}
