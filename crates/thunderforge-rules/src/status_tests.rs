//! Spec 126 T056: an entry's status is derived from its data alone (R12,
//! FR-031, FR-032), and coverage sums statuses per kind and ranks what is
//! missing.

use serde_json::{Value, json};

use super::*;
use crate::block::{MissingKind, RulesBlock};
use crate::manifest::ConditionEffects;

fn manifest() -> Value {
    json!({
        "checks": [ { "id": "saveMight", "label": "Might Save", "group": "saves", "formula": "1d20" } ],
        "conditions": [ { "id": "held", "label": "Held", "marker": { "glyph": "dot", "color": "info" } } ],
        "damageTypes": [ { "id": "fire", "label": "Fire" } ],
        "combat": {
            "saves": { "checks": { "might": "saveMight" }, "dcFrom": "spell_data.spell_save_dc" }
        }
    })
}

fn block(value: Value) -> RulesBlock {
    serde_json::from_value(value).expect("a rules block")
}

fn save() -> Value {
    json!({ "ability": "might", "dc": { "fixed": 12 },
            "onFail": { "damage": "none", "conditions": ["held"] },
            "onSuccess": { "damage": "none" } })
}

#[test]
fn every_part_expressed_and_nothing_guessed_runs() {
    let rules = block(json!({
        "save": save(),
        "parts": [
            { "text": "must make a Might saving throw", "expressedBy": "save" },
            { "text": "or be held", "expressedBy": "condition:held" }
        ]
    }));
    let status = of(Some(&rules), true, &manifest(), None);
    assert_eq!(status.status, StatusKind::Runs);
    assert!(status.unexpressed.is_empty());
    assert!(!status.marked_by_gm);
}

#[test]
fn a_guessed_part_is_partly_and_named() {
    let rules = block(json!({
        "save": save(),
        "parts": [
            { "text": "must make a Might saving throw", "expressedBy": "save" },
            { "text": "or be held fast", "expressedBy": "condition:held", "guessed": true }
        ]
    }));
    let status = of(Some(&rules), true, &manifest(), None);
    assert_eq!(status.status, StatusKind::Partly);
    assert_eq!(status.unexpressed.len(), 1);
    assert_eq!(status.unexpressed[0].text, "or be held fast");
}

#[test]
fn an_unexpressed_part_is_partly_with_its_missing_kind() {
    let rules = block(json!({
        "save": save(),
        "parts": [
            { "text": "must make a Might saving throw", "expressedBy": "save" },
            { "text": "the ground becomes difficult terrain", "missingKind": "difficult_terrain" }
        ]
    }));
    let status = of(Some(&rules), true, &manifest(), None);
    assert_eq!(status.status, StatusKind::Partly);
    assert_eq!(
        status.unexpressed[0].missing_kind,
        Some(MissingKind::DifficultTerrain)
    );
}

#[test]
fn text_without_parts_never_runs() {
    assert_eq!(of(None, true, &manifest(), None).status, StatusKind::Ruling);
    let rules = block(json!({ "save": save() }));
    assert_eq!(
        of(Some(&rules), true, &manifest(), None).status,
        StatusKind::Partly,
        "something expressed, the text unread"
    );
    // A block written by hand with no text to read runs.
    assert_eq!(
        of(Some(&rules), false, &manifest(), None).status,
        StatusKind::Runs
    );
    // Nothing at all needs a ruling.
    assert_eq!(
        of(None, false, &manifest(), None).status,
        StatusKind::Ruling
    );
}

#[test]
fn a_reference_the_manifest_does_not_declare_needs_a_ruling() {
    let rules = block(json!({
        "save": { "ability": "luck", "dc": { "fixed": 12 },
                  "onFail": { "damage": "none" }, "onSuccess": { "damage": "none" } },
        "parts": [ { "text": "a Luck saving throw", "expressedBy": "save" } ]
    }));
    let status = of(Some(&rules), true, &manifest(), None);
    assert_eq!(status.status, StatusKind::Ruling);
    assert!(
        status.unexpressed.iter().any(|u| u.text.contains("luck")),
        "{status:?}"
    );
}

#[test]
fn a_gm_mark_is_ruling_and_never_raises() {
    let rules = block(json!({
        "save": save(),
        "parts": [ { "text": "must make a Might saving throw", "expressedBy": "save" } ]
    }));
    let marked = of(Some(&rules), true, &manifest(), Some("the table rules it"));
    assert_eq!(marked.status, StatusKind::Ruling);
    assert!(marked.marked_by_gm);
    let unmarked_ruling = of(None, true, &manifest(), Some("noted"));
    assert_eq!(unmarked_ruling.status, StatusKind::Ruling);
}

#[test]
fn a_condition_with_ruling_items_is_partly() {
    let effects: ConditionEffects = serde_json::from_value(json!({
        "rolls": [ { "on": "rolls_by", "kinds": ["to_hit"], "apply": "disadvantage" } ],
        "ruling": [ { "id": "sight", "text": "fails checks needing sight" } ]
    }))
    .expect("effects");
    let status = of_condition(Some(&effects), None);
    assert_eq!(status.status, StatusKind::Partly);
    assert_eq!(status.unexpressed[0].text, "fails checks needing sight");
    assert_eq!(of_condition(None, None).status, StatusKind::Ruling);
    assert!(of_condition(Some(&effects), Some("ours")).marked_by_gm);
}

#[test]
fn coverage_sums_per_kind_counts_marks_apart_and_ranks_what_is_missing() {
    let area = |t: &str| Unexpressed {
        text: t.to_string(),
        missing_kind: Some(MissingKind::Area),
    };
    let terrain = Unexpressed {
        text: "difficult terrain".to_string(),
        missing_kind: Some(MissingKind::DifficultTerrain),
    };
    let status = |s, unexpressed: Vec<Unexpressed>, marked| RulesStatus {
        status: s,
        unexpressed,
        marked_by_gm: marked,
    };
    let entries = vec![
        ("spell".to_string(), status(StatusKind::Runs, vec![], false)),
        (
            "spell".to_string(),
            status(StatusKind::Partly, vec![area("a sphere")], false),
        ),
        (
            "spell".to_string(),
            status(StatusKind::Partly, vec![area("a cone"), terrain], false),
        ),
        (
            "spell".to_string(),
            status(StatusKind::Ruling, vec![], true),
        ),
        (
            "condition".to_string(),
            status(StatusKind::Runs, vec![], false),
        ),
    ];
    let c = coverage(&entries);
    let spell = c.kinds.iter().find(|k| k.kind == "spell").expect("spells");
    assert_eq!(
        (
            spell.runs,
            spell.partly,
            spell.ruling,
            spell.marked_by_gm,
            spell.total
        ),
        (1, 2, 1, 1, 4)
    );
    assert_eq!(
        c.kinds
            .iter()
            .find(|k| k.kind == "condition")
            .map(|k| k.total),
        Some(1)
    );
    assert_eq!(c.missing[0].missing_kind, MissingKind::Area);
    assert_eq!(c.missing[0].entries, 2);
    assert_eq!(c.missing[1].missing_kind, MissingKind::DifficultTerrain);
    assert_eq!(c.missing[1].entries, 1);
}
