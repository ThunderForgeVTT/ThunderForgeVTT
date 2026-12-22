//! Spec 126 T037: a save's DC, its modifier, what conditions and standing
//! modifiers do to it, its outcome, and concentration's DC. The system here
//! is a test one shaped like 5e's declarations, so the crate names none.

use serde_json::json;

use super::*;
use crate::block::{DamageOutcome, DcFrom, DcRule, Outcome, SaveDecl};
use crate::conditions::{EffectiveConditions, HeldRow, conditions_from_manifest, effective};
use crate::manifest::{CombatSaves, ConcentrationDc};

fn saves() -> CombatSaves {
    serde_json::from_value(json!({
        "checks": { "might": "saveMight", "grace": "saveGrace", "wits": "saveWits" },
        "dcFrom": "spell_data.spell_save_dc",
        "modifiersFrom": "proficiency_data.saving_throw_modifiers",
        "concentration": { "ability": "might", "dc": { "base": 10, "halfDamage": true, "max": 30 } }
    }))
    .expect("saves")
}

fn holding(ids: &[&str]) -> EffectiveConditions {
    let declared = conditions_from_manifest(&json!({
        "conditions": [
            { "id": "frozen", "effects": { "rolls": [
                { "on": "rolls_by", "kinds": ["check"], "checks": ["saveMight", "saveGrace"], "apply": "auto_fail" }
            ] } },
            { "id": "bound", "effects": { "rolls": [
                { "on": "rolls_by", "kinds": ["check"], "checks": ["saveGrace"], "apply": "disadvantage" }
            ] } },
            { "id": "stone", "effects": { "damage": { "immuneConditions": ["sick"] } } },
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

#[test]
fn a_fixed_dc_is_itself_and_a_casters_dc_is_read_from_the_declared_field() {
    let s = saves();
    assert_eq!(dc(&DcRule::Fixed { fixed: 15 }, &s, None), Some(15));
    let caster = json!({ "spell_data": { "spell_save_dc": 13 } });
    assert_eq!(
        dc(
            &DcRule::From {
                from: DcFrom::Caster
            },
            &s,
            Some(&caster)
        ),
        Some(13)
    );
    assert_eq!(
        dc(
            &DcRule::From {
                from: DcFrom::Caster
            },
            &s,
            Some(&json!({}))
        ),
        None,
        "a caster without the field has no DC to read"
    );
    assert_eq!(
        dc(
            &DcRule::From {
                from: DcFrom::Caster
            },
            &s,
            None
        ),
        None
    );
}

#[test]
fn the_modifier_is_the_declared_check_then_the_ability_modifier_then_asked_for() {
    let s = saves();
    assert_eq!(
        modifier_source(&s, "might", Some(5), Some(2)),
        ModifierSource::Check {
            check_id: "saveMight".into(),
            value: 5
        }
    );
    assert_eq!(
        modifier_source(&s, "might", None, Some(2)),
        ModifierSource::Ability(2)
    );
    assert_eq!(
        modifier_source(&s, "might", None, None),
        ModifierSource::NeedsModifier
    );
    assert_eq!(
        modifier_source(&s, "luck", Some(5), Some(2)),
        ModifierSource::Ability(2),
        "an ability the system declares no check for falls back"
    );
    assert_eq!(s.checks.get("grace").map(String::as_str), Some("saveGrace"));
}

#[test]
fn a_condition_fails_a_named_save_automatically() {
    let s = saves();
    let frozen = holding(&["frozen"]);
    let grace = condition_effects(&s, "grace", &frozen);
    assert!(grace.auto_fail);
    assert_eq!(grace.reasons[0].facet(), "condition:frozen:auto_fail");
    assert!(!condition_effects(&s, "wits", &frozen).auto_fail);
}

#[test]
fn a_condition_gives_disadvantage_on_a_named_save_with_its_reason() {
    let s = saves();
    let bound = condition_effects(&s, "grace", &holding(&["bound"]));
    assert!(bound.disadvantage);
    assert_eq!(bound.reasons[0].facet(), "condition:bound:disadvantage");
    assert!(!condition_effects(&s, "might", &holding(&["bound"])).disadvantage);
}

#[test]
fn standing_modifiers_without_condition_text_apply_and_with_it_only_remind() {
    let mods = json!([
        { "mode": "advantage", "ability": "grace", "condition": "" },
        { "mode": "bonus", "ability": "all", "amount": 1 },
        { "mode": "disadvantage", "ability": "wits", "condition": "" },
        { "mode": "advantage", "ability": "all", "condition": "against spells" }
    ]);
    let grace = standing_modifiers(Some(&mods), "grace");
    assert!(grace.advantage);
    assert!(!grace.disadvantage);
    assert_eq!(grace.bonus, 1);
    assert_eq!(
        grace.reasons,
        vec![
            "standing:advantage".to_string(),
            "standing:bonus:1".to_string()
        ]
    );
    assert_eq!(
        grace.reminders,
        vec!["advantage against spells".to_string()]
    );
    let wits = standing_modifiers(Some(&mods), "wits");
    assert!(wits.disadvantage);
    assert_eq!(standing_modifiers(None, "grace"), Standing::default());
    assert_eq!(
        standing_modifiers(Some(&json!("junk")), "grace"),
        Standing::default()
    );
}

#[test]
fn meeting_the_dc_succeeds_and_an_automatic_failure_fails_whatever_the_total() {
    assert_eq!(judge_save(15, 15, false), SaveResult::Success);
    assert_eq!(judge_save(14, 15, false), SaveResult::Failure);
    assert_eq!(judge_save(30, 15, true), SaveResult::Failure);
}

fn decl() -> SaveDecl {
    SaveDecl {
        ability: "wits".into(),
        dc: DcRule::Fixed { fixed: 15 },
        on_fail: Outcome {
            damage: DamageOutcome::Full,
            conditions: vec!["frozen".into(), "sick".into()],
            ruling: None,
        },
        on_success: Outcome {
            damage: DamageOutcome::Half,
            conditions: vec![],
            ruling: Some("it knows it was targeted".into()),
        },
    }
}

#[test]
fn the_outcome_is_the_declared_one_for_the_result() {
    let fail = outcome(&decl(), SaveResult::Failure, &[]);
    assert_eq!(fail.damage, DamageOutcome::Full);
    assert_eq!(
        fail.conditions,
        vec!["frozen".to_string(), "sick".to_string()]
    );
    assert!(fail.reasons.is_empty());
    let success = outcome(&decl(), SaveResult::Success, &[]);
    assert_eq!(success.damage, DamageOutcome::Half);
    assert!(success.conditions.is_empty());
    assert_eq!(success.ruling.as_deref(), Some("it knows it was targeted"));
}

#[test]
fn a_condition_the_target_is_immune_to_is_dropped_with_its_reason() {
    let fail = outcome(&decl(), SaveResult::Failure, &["sick".to_string()]);
    assert_eq!(fail.conditions, vec!["frozen".to_string()]);
    assert_eq!(fail.reasons, vec!["immune_condition:sick".to_string()]);
}

#[test]
fn immunities_come_from_the_creatures_field_and_its_conditions() {
    let field = json!(["frozen"]);
    let mut immune = condition_immunities(Some(&field), &holding(&["stone"]));
    immune.sort();
    assert_eq!(immune, vec!["frozen".to_string(), "sick".to_string()]);
    assert!(condition_immunities(None, &holding(&[])).is_empty());
}

#[test]
fn concentrations_dc_is_half_the_damage_never_below_the_base_nor_above_the_max() {
    let rule = ConcentrationDc {
        base: 10,
        half_damage: true,
        max: Some(30),
    };
    assert_eq!(concentration_dc(&rule, 7), 10);
    assert_eq!(concentration_dc(&rule, 22), 11);
    assert_eq!(concentration_dc(&rule, 23), 11, "half rounds down");
    assert_eq!(concentration_dc(&rule, 100), 30);
    let flat = ConcentrationDc {
        base: 12,
        half_damage: false,
        max: None,
    };
    assert_eq!(concentration_dc(&flat, 100), 12);
}
