//! contracts/pack-manifest.md V1–V9: one failing manifest per rule, each
//! error naming the offending id or path; a manifest with none of the new
//! fields validates.

use serde_json::{Value, json};

use super::validate_rules_content;

/// A small, valid manifest every case breaks one way.
fn base() -> Value {
    json!({
        "id": "plain",
        "checks": [
            { "id": "might", "label": "Might", "group": "abilities", "formula": "1d20" },
            { "id": "saveMight", "label": "Might Save", "group": "saves", "formula": "1d20" }
        ],
        "damageTypes": [ { "id": "fire", "label": "Fire" } ],
        "data_types": {
            "trait_data": { "properties": {
                "critical_range": { "type": "integer" },
                "resistances": { "type": "array" }
            } },
            "spell_data": { "properties": { "spell_save_dc": { "type": "integer" } } }
        },
        "conditions": [
            { "id": "dazed", "label": "Dazed", "marker": { "glyph": "dot", "color": "info" } },
            { "id": "down", "label": "Down", "marker": { "glyph": "bar", "color": "danger" } },
            { "id": "tired", "label": "Tired", "marker": { "glyph": "ring", "color": "warning" },
              "levels": { "max": 6 } }
        ],
        "combat": {}
    })
}

fn with_effects(id: &str, effects: Value) -> Value {
    let mut manifest = base();
    let conditions = manifest["conditions"].as_array_mut().expect("conditions");
    let condition = conditions
        .iter_mut()
        .find(|c| c["id"] == id)
        .expect("a condition of the base");
    condition["effects"] = effects;
    manifest
}

fn with_combat(key: &str, block: Value) -> Value {
    let mut manifest = base();
    manifest["combat"][key] = block;
    manifest
}

/// One error, naming every one of `needles`.
fn assert_refused(manifest: &Value, needles: &[&str]) {
    let errors = validate_rules_content(manifest);
    assert!(
        errors
            .iter()
            .any(|e| needles.iter().all(|needle| e.contains(needle))),
        "expected an error naming {needles:?}, got {errors:?}"
    );
}

#[test]
fn a_manifest_with_none_of_the_new_fields_validates() {
    assert_eq!(validate_rules_content(&base()), Vec::<String>::new());
    assert_eq!(
        validate_rules_content(&json!({ "id": "bare" })),
        Vec::<String>::new()
    );
}

#[test]
fn a_manifest_declaring_everything_well_validates() {
    let mut manifest = with_effects(
        "down",
        json!({
            "implies": ["dazed"],
            "restrict": ["actions", "reactions"],
            "speed": { "set": 0 },
            "rolls": [
                { "on": "rolls_against", "kinds": ["to_hit"], "apply": "advantage" },
                { "on": "rolls_against", "kinds": ["to_hit"], "when": { "withinFeet": 5 }, "apply": "crit_on_hit" },
                { "on": "rolls_by", "kinds": ["check"], "checkGroups": ["saves"], "checks": ["saveMight"], "apply": "auto_fail" }
            ],
            "damage": { "resistAll": true, "immuneTypes": ["fire"], "immuneConditions": ["dazed"] },
            "ruling": [ { "id": "drops", "text": "Drops whatever it holds." } ]
        }),
    );
    manifest["conditions"][2]["effects"] = json!({
        "rolls": [ { "on": "rolls_by", "kinds": ["to_hit", "check"], "apply": "penalty", "perLevel": 2 } ],
        "speed": { "minusPerLevel": 5 }
    });
    manifest["combat"] = json!({
        "critical": { "natural": [20], "rangeFrom": "trait_data.critical_range", "damage": "roll_dice_twice" },
        "advantage": "cancel",
        "saves": { "checks": { "might": "saveMight" }, "dcFrom": "spell_data.spell_save_dc",
                   "concentration": { "ability": "might", "dc": { "base": 10, "halfDamage": true, "max": 30 } } },
        "damageTraits": { "resistances": "trait_data.resistances", "vulnerabilities": "trait_data.resistances",
                          "immunities": "trait_data.resistances", "conditionImmunities": "trait_data.resistances",
                          "rounding": "down", "order": ["half_on_success", "resistance", "vulnerability"] }
    });
    manifest["rulesPhrases"] = json!([
        { "id": "save", "kind": "spell", "template": "the target must succeed on a {ability} saving throw",
          "yields": { "save": { "ability": "might", "dc": { "from": "caster" },
                                "onFail": { "damage": "full", "conditions": [] },
                                "onSuccess": { "damage": "none", "conditions": [] } } } }
    ]);
    assert_eq!(validate_rules_content(&manifest), Vec::<String>::new());
}

#[test]
fn an_unknown_key_in_effects_is_refused() {
    let manifest = with_effects("dazed", json!({ "bogus": true }));
    assert_refused(&manifest, &["dazed", "bogus"]);
}

#[test]
fn v1_a_roll_effect_names_only_declared_checks_and_groups() {
    let group = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_by", "kinds": ["check"], "checkGroups": ["luck"], "apply": "disadvantage" } ] }),
    );
    assert_refused(&group, &["dazed", "luck"]);
    let check = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_by", "kinds": ["check"], "checks": ["saveLuck"], "apply": "disadvantage" } ] }),
    );
    assert_refused(&check, &["dazed", "saveLuck"]);
}

#[test]
fn v2_implied_conditions_exist_and_form_no_cycle() {
    let unknown = with_effects("dazed", json!({ "implies": ["asleep"] }));
    assert_refused(&unknown, &["dazed", "asleep"]);

    let mut cycle = with_effects("dazed", json!({ "implies": ["down"] }));
    cycle["conditions"][1]["effects"] = json!({ "implies": ["dazed"] });
    assert_refused(&cycle, &["cycle", "dazed", "down"]);
}

#[test]
fn v3_damage_traits_name_declared_types_and_conditions() {
    let types = with_effects("dazed", json!({ "damage": { "immuneTypes": ["cold"] } }));
    assert_refused(&types, &["dazed", "cold"]);
    let conditions = with_effects(
        "dazed",
        json!({ "damage": { "immuneConditions": ["asleep"] } }),
    );
    assert_refused(&conditions, &["dazed", "asleep"]);
}

#[test]
fn v4_crit_on_hit_is_only_for_attacks_against() {
    let by = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_by", "kinds": ["to_hit"], "apply": "crit_on_hit" } ] }),
    );
    assert_refused(&by, &["dazed", "crit_on_hit"]);
    let check = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_against", "kinds": ["check"], "apply": "crit_on_hit" } ] }),
    );
    assert_refused(&check, &["dazed", "crit_on_hit"]);
}

#[test]
fn v5_a_penalty_has_a_value_and_per_level_needs_levels() {
    let bare = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_by", "kinds": ["check"], "apply": "penalty" } ] }),
    );
    assert_refused(&bare, &["dazed", "penalty"]);
    let per_level = with_effects(
        "dazed",
        json!({ "rolls": [ { "on": "rolls_by", "kinds": ["check"], "apply": "penalty", "perLevel": 2 } ] }),
    );
    assert_refused(&per_level, &["dazed", "perLevel"]);
    let speed = with_effects("dazed", json!({ "speed": { "minusPerLevel": 5 } }));
    assert_refused(&speed, &["dazed", "minusPerLevel"]);
}

#[test]
fn v6_saves_and_damage_traits_point_at_declared_things() {
    let check = with_combat(
        "saves",
        json!({ "checks": { "might": "saveLuck" }, "dcFrom": "spell_data.spell_save_dc" }),
    );
    assert_refused(&check, &["saveLuck"]);
    let dc = with_combat(
        "saves",
        json!({ "checks": { "might": "saveMight" }, "dcFrom": "spell_data.save_difficulty" }),
    );
    assert_refused(&dc, &["spell_data.save_difficulty"]);
    let traits = with_combat(
        "damageTraits",
        json!({ "resistances": "trait_data.resist", "vulnerabilities": "trait_data.resistances",
                "immunities": "trait_data.resistances", "conditionImmunities": "trait_data.resistances",
                "rounding": "down", "order": [] }),
    );
    assert_refused(&traits, &["trait_data.resist"]);
}

#[test]
fn v7_rules_phrases_are_unique_with_a_word_and_known_slots() {
    let phrase = |id: &str, template: &str| json!({ "id": id, "kind": "spell", "template": template, "yields": {} });
    let mut duplicate = base();
    duplicate["rulesPhrases"] = json!([
        phrase("one", "a {ability} saving throw"),
        phrase("two", "a {ability} saving throw")
    ]);
    assert_refused(&duplicate, &["two"]);

    let mut no_word = base();
    no_word["rulesPhrases"] = json!([phrase("bare", "{ability} {dc}")]);
    assert_refused(&no_word, &["bare"]);

    let mut slot = base();
    slot["rulesPhrases"] = json!([phrase("odd", "a {weather} saving throw")]);
    assert_refused(&slot, &["odd", "weather"]);
}

#[test]
fn v8_ruling_ids_are_unique_per_condition() {
    let manifest = with_effects(
        "dazed",
        json!({ "ruling": [ { "id": "a", "text": "One." }, { "id": "a", "text": "Two." } ] }),
    );
    assert_refused(&manifest, &["dazed", "\"a\""]);
}

#[test]
fn v9_criticals_lie_on_the_die_and_their_field_exists() {
    let face = with_combat(
        "critical",
        json!({ "natural": [0], "damage": "roll_dice_twice" }),
    );
    assert_refused(&face, &["critical", "0"]);
    let none = with_combat(
        "critical",
        json!({ "natural": [], "damage": "roll_dice_twice" }),
    );
    assert_refused(&none, &["critical", "natural"]);
    let field = with_combat(
        "critical",
        json!({ "natural": [20], "rangeFrom": "trait_data.crit", "damage": "roll_dice_twice" }),
    );
    assert_refused(&field, &["trait_data.crit"]);
    let mode = with_combat("critical", json!({ "natural": [20], "damage": "triple" }));
    assert_refused(&mode, &["critical", "triple"]);
}
