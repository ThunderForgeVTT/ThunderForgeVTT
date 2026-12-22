//! Spec 126 T009: an entry's `rules` block reads as data-model.md says and is
//! checked against its system's manifest.

use serde_json::{Value, json};

use super::*;

fn manifest() -> Value {
    json!({
        "checks": [ { "id": "saveMight", "label": "Might Save", "group": "saves", "formula": "1d20" } ],
        "conditions": [ { "id": "held", "label": "Held", "marker": { "glyph": "dot", "color": "info" } } ],
        "damageTypes": [ { "id": "fire", "label": "Fire" } ],
        "combat": {
            "critical": { "natural": [20], "damage": "roll_dice_twice" },
            "saves": { "checks": { "might": "saveMight" }, "dcFrom": "spell_data.spell_save_dc" }
        }
    })
}

fn block(value: Value) -> RulesBlock {
    serde_json::from_value(value).expect("a rules block")
}

fn hold() -> Value {
    json!({
        "save": {
            "ability": "might",
            "dc": { "from": "caster" },
            "onFail": { "damage": "none", "conditions": ["held"] },
            "onSuccess": { "damage": "none", "conditions": [] }
        },
        "repeat": { "at": "end_of_turn", "ends": "condition" },
        "concentration": true,
        "duration": { "minutes": 1 },
        "parts": [
            { "text": "The target must succeed on a Might saving throw.", "expressedBy": "save" },
            { "text": "It is held.", "expressedBy": "condition:held" },
            { "text": "It slides 10 feet.", "missingKind": "forced_movement" }
        ],
        "critical": { "from": 19, "source": "Keen Edge" }
    })
}

#[test]
fn a_full_block_reads_and_validates() {
    let rules = block(hold());
    let save = rules.save.as_ref().expect("a save");
    assert_eq!(save.ability, "might");
    assert_eq!(
        save.dc,
        DcRule::From {
            from: DcFrom::Caster
        }
    );
    assert_eq!(save.on_fail.conditions, vec!["held".to_string()]);
    assert_eq!(rules.duration, Some(Duration::Minutes { minutes: 1 }));
    assert!(rules.concentration);
    assert_eq!(
        rules.parts[2].missing_kind,
        Some(MissingKind::ForcedMovement)
    );
    assert_eq!(rules.critical.as_ref().map(|c| c.from), Some(19));
    assert_eq!(rules.validate(&manifest()), Ok(()));
}

#[test]
fn a_fixed_dc_and_turn_bound_duration_read() {
    let rules = block(json!({
        "save": { "ability": "might", "dc": { "fixed": 15 },
                  "onFail": { "damage": "full", "conditions": [] },
                  "onSuccess": { "damage": "half", "conditions": [] } },
        "duration": { "until": "end_of_next_turn" }
    }));
    assert_eq!(
        rules.save.as_ref().map(|s| s.dc),
        Some(DcRule::Fixed { fixed: 15 })
    );
    assert_eq!(
        rules.duration,
        Some(Duration::Until {
            until: TurnBoundary::EndOfNextTurn
        })
    );
    assert_eq!(rules.validate(&manifest()), Ok(()));
}

#[test]
fn an_unknown_key_is_refused() {
    assert!(serde_json::from_value::<RulesBlock>(json!({ "bogus": 1 })).is_err());
    assert!(
        serde_json::from_value::<RulesBlock>(json!({ "critical": { "from": 19, "why": "x" } }))
            .is_err()
    );
}

fn refused(rules: &RulesBlock, needle: &str) {
    let errors = rules.validate(&manifest()).expect_err("refused");
    assert!(
        errors.iter().any(|e| e.contains(needle)),
        "expected an error naming {needle:?}, got {errors:?}"
    );
}

#[test]
fn a_save_names_a_declared_ability() {
    let mut value = hold();
    value["save"]["ability"] = json!("luck");
    refused(&block(value), "luck");
}

#[test]
fn outcomes_and_parts_name_declared_conditions() {
    let mut value = hold();
    value["save"]["onFail"]["conditions"] = json!(["asleep"]);
    refused(&block(value), "asleep");
    let mut value = hold();
    value["parts"][1]["expressedBy"] = json!("condition:asleep");
    refused(&block(value), "asleep");
    let mut value = hold();
    value["parts"][0]["expressedBy"] = json!("telepathy");
    refused(&block(value), "telepathy");
}

#[test]
fn a_repeat_needs_a_save() {
    let mut value = hold();
    value.as_object_mut().expect("object").remove("save");
    value["parts"] = json!([]);
    refused(&block(value), "repeat");
}

#[test]
fn a_critical_widening_lies_on_the_die_and_needs_criticals() {
    let mut value = hold();
    value["critical"] = json!({ "from": 21 });
    refused(&block(value), "21");
    let mut value = hold();
    value["critical"] = json!({ "from": 0 });
    refused(&block(value), "critical");

    let no_criticals = json!({ "combat": {} });
    let rules = block(json!({ "critical": { "from": 19 } }));
    let errors = rules.validate(&no_criticals).expect_err("refused");
    assert!(errors.iter().any(|e| e.contains("critical")), "{errors:?}");
}
