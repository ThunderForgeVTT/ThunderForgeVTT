//! Spec 126 T074: damage adjusted per typed part by a creature's declared
//! resistances, vulnerabilities and immunities and by its conditions, in the
//! order the system declares. The system here is a test one shaped like
//! 5e's declarations, so the crate names none.

use serde_json::json;

use super::*;
use crate::conditions::{EffectiveConditions, HeldRow, conditions_from_manifest, effective};
use crate::manifest::DamageTraitsRule;

fn rule() -> DamageTraitsRule {
    serde_json::from_value(json!({
        "resistances": "trait_data.resistances",
        "vulnerabilities": "trait_data.vulnerabilities",
        "immunities": "trait_data.immunities",
        "conditionImmunities": "trait_data.condition_immunities",
        "rounding": "down",
        "order": ["half_on_success", "resistance", "vulnerability"]
    }))
    .expect("rule")
}

fn holding(ids: &[&str]) -> EffectiveConditions {
    let declared = conditions_from_manifest(&json!({
        "conditions": [
            { "id": "stone", "effects": { "damage": { "resistAll": true, "immuneConditions": ["sick"] } } },
            { "id": "warded", "effects": { "damage": { "immuneTypes": ["frost"] } } },
            { "id": "sick" }
        ]
    }));
    let rows: Vec<HeldRow> = ids
        .iter()
        .map(|id| HeldRow {
            condition_id: id.to_string(),
            source_key: "manual".into(),
            level: None,
        })
        .collect();
    effective(&rows, &declared)
}

fn sheet(resist: &[&str], vulnerable: &[&str], immune: &[&str]) -> Traits {
    Traits::from_sheet(
        &json!({ "trait_data": {
            "resistances": resist, "vulnerabilities": vulnerable, "immunities": immune
        } }),
        &rule(),
    )
}

fn part(kind: Option<&str>, rolled: i32) -> DamagePart {
    DamagePart {
        damage_type: kind.map(str::to_string),
        rolled,
    }
}

fn one(parts: Vec<AdjustedPart>) -> AdjustedPart {
    assert_eq!(parts.len(), 1, "{parts:?}");
    parts.into_iter().next().expect("one part")
}

#[test]
fn immunity_takes_nothing_and_says_why() {
    let adjusted = one(adjust(
        &[part(Some("flame"), 12)],
        &sheet(&[], &[], &["flame"]),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!((adjusted.rolled, adjusted.applied), (12, 0));
    assert_eq!(adjusted.reasons, vec!["immune:flame".to_string()]);
}

#[test]
fn resistance_halves_rounding_down() {
    let adjusted = one(adjust(
        &[part(Some("cutting"), 7)],
        &sheet(&["cutting"], &[], &[]),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!((adjusted.rolled, adjusted.applied), (7, 3));
    assert_eq!(adjusted.reasons, vec!["resistant:cutting".to_string()]);
}

#[test]
fn vulnerability_doubles() {
    let adjusted = one(adjust(
        &[part(Some("flame"), 7)],
        &sheet(&[], &["flame"], &[]),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!(adjusted.applied, 14);
    assert_eq!(adjusted.reasons, vec!["vulnerable:flame".to_string()]);
}

#[test]
fn resistance_and_vulnerability_together_halve_then_double() {
    let adjusted = one(adjust(
        &[part(Some("flame"), 7)],
        &sheet(&["flame"], &["flame"], &[]),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!(adjusted.applied, 6);
    assert_eq!(
        adjusted.reasons,
        vec![
            "resistant:flame".to_string(),
            "vulnerable:flame".to_string()
        ]
    );
}

#[test]
fn half_on_a_success_comes_before_resistance() {
    let adjusted = one(adjust(
        &[part(Some("flame"), 9)],
        &sheet(&["flame"], &[], &[]),
        &holding(&[]),
        &rule(),
        true,
    ));
    assert_eq!((adjusted.rolled, adjusted.applied), (9, 2));
    assert_eq!(
        adjusted.reasons,
        vec!["half_on_success".to_string(), "resistant:flame".to_string()]
    );
}

#[test]
fn two_parts_are_adjusted_separately() {
    let adjusted = adjust(
        &[part(Some("cutting"), 7), part(Some("flame"), 5)],
        &sheet(&["flame"], &[], &[]),
        &holding(&[]),
        &rule(),
        false,
    );
    assert_eq!(adjusted.len(), 2);
    assert_eq!((adjusted[0].applied, adjusted[1].applied), (7, 2));
    assert!(adjusted[0].reasons.is_empty());
    assert_eq!(total(&adjusted), 9);
}

#[test]
fn a_condition_resisting_everything_halves_every_part() {
    let adjusted = adjust(
        &[part(Some("cutting"), 7), part(None, 5)],
        &sheet(&[], &[], &[]),
        &holding(&["stone"]),
        &rule(),
        false,
    );
    assert_eq!((adjusted[0].applied, adjusted[1].applied), (3, 2));
    assert_eq!(adjusted[0].reasons, vec!["resistant_all:stone".to_string()]);
}

#[test]
fn a_condition_immune_to_a_type_takes_none_of_it() {
    let adjusted = one(adjust(
        &[part(Some("frost"), 8)],
        &sheet(&[], &[], &[]),
        &holding(&["warded"]),
        &rule(),
        false,
    ));
    assert_eq!(adjusted.applied, 0);
    assert_eq!(adjusted.reasons, vec!["immune:frost".to_string()]);
}

#[test]
fn untyped_damage_is_not_adjusted_and_says_so() {
    let adjusted = one(adjust(
        &[part(None, 7)],
        &sheet(&["flame"], &["flame"], &["flame"]),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!(adjusted.applied, 7);
    assert_eq!(adjusted.reasons, vec!["untyped".to_string()]);
}

#[test]
fn a_sheet_with_no_traits_changes_nothing() {
    let adjusted = one(adjust(
        &[part(Some("flame"), 7)],
        &Traits::from_sheet(&json!({}), &rule()),
        &holding(&[]),
        &rule(),
        false,
    ));
    assert_eq!(adjusted.applied, 7);
    assert!(adjusted.reasons.is_empty());
}

#[test]
fn traits_are_read_case_and_space_blind() {
    let traits = Traits::from_sheet(
        &json!({ "trait_data": { "resistances": [" Flame "], "immunities": "Frost" } }),
        &rule(),
    );
    assert_eq!(traits.resistances, vec!["flame".to_string()]);
    assert_eq!(traits.immunities, vec!["frost".to_string()]);
    assert!(traits.any());
}

#[test]
fn rounding_up_is_honoured_when_declared() {
    let mut up = rule();
    up.rounding = crate::manifest::Rounding::Up;
    let adjusted = one(adjust(
        &[part(Some("cutting"), 7)],
        &sheet(&["cutting"], &[], &[]),
        &holding(&[]),
        &up,
        false,
    ));
    assert_eq!(adjusted.applied, 4);
}
