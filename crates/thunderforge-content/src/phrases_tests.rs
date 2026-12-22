//! Spec 126 T057: reading saves and traits from rule text by declared
//! phrases (R17).
//!
//! The sentences below are quoted from the System Reference Document 5.2.1
//! ("SRD 5.2.1") by Wizards of the Coast LLC, available at
//! https://www.dndbeyond.com/srd and licensed under the Creative Commons
//! Attribution 4.0 International License
//! (https://creativecommons.org/licenses/by/4.0/legalcode). Each carries the
//! page it is printed on. The manifest below is a test fixture in the shape a
//! pack declares; it names no system, as shared code must not.

use serde_json::{Value, json};

use super::phrases::*;
use thunderforge_rules::manifest::PhraseKind;

fn manifest() -> Value {
    json!({
        "conditions": [
            { "id": "paralyzed", "label": "Paralyzed" },
            { "id": "prone", "label": "Prone" },
            { "id": "restrained", "label": "Restrained" },
            { "id": "stunned", "label": "Stunned" },
            { "id": "poisoned", "label": "Poisoned" },
            { "id": "exhaustion", "label": "Exhaustion" },
            { "id": "charmed", "label": "Charmed" }
        ],
        "damageTypes": [
            { "id": "fire", "label": "Fire" },
            { "id": "poison", "label": "Poison" },
            { "id": "thunder", "label": "Thunder" },
            { "id": "bludgeoning", "label": "Bludgeoning" },
            { "id": "piercing", "label": "Piercing" },
            { "id": "slashing", "label": "Slashing" },
            { "id": "necrotic", "label": "Necrotic" }
        ],
        "combat": {
            "saves": {
                "checks": { "constitution": "saveConstitution", "dexterity": "saveDexterity", "wisdom": "saveWisdom" },
                "dcFrom": "caster.dc"
            }
        },
        "rulesPhrases": [
            { "id": "save-takes-half", "kind": "spell",
              "template": "{area} makes a {ability} saving throw, taking {dice} {damageType} damage on a failed save or half as much damage on a successful one",
              "yields": { "save": { "ability": "{ability}", "dc": { "from": "caster" },
                                    "onFail": { "damage": "full" }, "onSuccess": { "damage": "half" } } } },
            { "id": "save-plain", "kind": "spell",
              "template": "the target must make a {ability} saving throw",
              "yields": { "save": { "ability": "{ability}", "dc": { "from": "caster" } } } },
            { "id": "save-or-condition", "kind": "spell",
              "template": "{area} must succeed on a {ability} saving throw or have the {condition} condition {area}",
              "yields": { "save": { "ability": "{ability}", "dc": { "from": "caster" },
                                    "onFail": { "conditions": ["{condition}"] } } } },
            { "id": "fail-condition", "kind": "spell",
              "template": "on a failed save, the target has the {condition} condition {area}",
              "yields": { "save": { "onFail": { "conditions": ["{condition}"] } } } },
            { "id": "repeat-end", "kind": "spell",
              "template": "at the end of each of its turns, the target repeats the save, ending the spell on itself on a success",
              "yields": { "repeat": { "at": "end_of_turn", "ends": "condition" } } },
            { "id": "concentration-minutes", "kind": "spell",
              "template": "concentration, up to {n} minute",
              "yields": { "concentration": true, "duration": { "minutes": "{n}" } } },
            { "id": "difficult-terrain", "kind": "spell",
              "template": "{area} difficult terrain{area}",
              "yields": { "missingKind": "difficult_terrain" } }
        ]
    })
}

/// Fireball, SRD 5.2.1 p. 132.
const FIREBALL: &str = "A bright streak flashes from you to a point you choose within range and then blossoms with a low roar into a fiery explosion. Each creature in a 20-foot-radius Sphere centered on that point makes a Dexterity saving throw, taking 8d6 Fire damage on a failed save or half as much damage on a successful one. Flammable objects in the area that aren’t being worn or carried start burning.";

/// Hold Person, SRD 5.2.1 p. 141.
const HOLD_PERSON: &str = "Choose a Humanoid that you can see within range. The target must succeed on a Wisdom saving throw or have the Paralyzed condition for the duration. At the end of each of its turns, the target repeats the save, ending the spell on itself on a success.";
const HOLD_PERSON_DURATION: &str = "Concentration, up to 1 minute";

/// Stunning Strike, SRD 5.2.1 p. 52.
const STUNNING_STRIKE: &str = "The target must make a Constitution saving throw. On a failed save, the target has the Stunned condition until the start of your next turn.";

/// Web, SRD 5.2.1 p. 177 (its first sentences).
const WEB: &str = "You conjure a mass of sticky webbing at a point within range. The webs are Difficult Terrain, and the area within them is Lightly Obscured.";

fn read_spell(texts: &[&str]) -> Value {
    read_rules(PhraseKind::Spell, texts, &manifest()).expect("something read")
}

#[test]
fn a_save_for_half_sentence_yields_its_fragment() {
    let rules = read_spell(&[FIREBALL]);
    assert_eq!(rules["save"]["ability"], "dexterity");
    assert_eq!(rules["save"]["dc"], json!({ "from": "caster" }));
    assert_eq!(rules["save"]["onFail"]["damage"], "full");
    assert_eq!(rules["save"]["onSuccess"]["damage"], "half");
    let parts = rules["parts"].as_array().expect("parts");
    assert_eq!(parts.len(), 3, "one part per sentence: {parts:?}");
    assert_eq!(parts[1]["expressedBy"], "save");
    assert!(parts[0].get("expressedBy").is_none());
    assert_eq!(parts[0]["missingKind"], "other");
    // What it yields reads as a rules block and validates.
    let block: thunderforge_rules::block::RulesBlock =
        serde_json::from_value(rules).expect("a rules block");
    block.validate(&manifest()).expect("valid");
}

#[test]
fn a_condition_save_its_repeat_and_concentration_read() {
    let rules = read_spell(&[HOLD_PERSON_DURATION, HOLD_PERSON]);
    assert_eq!(rules["save"]["ability"], "wisdom");
    assert_eq!(rules["save"]["onFail"]["conditions"], json!(["paralyzed"]));
    assert_eq!(rules["save"]["onSuccess"]["damage"], "none");
    assert_eq!(
        rules["repeat"],
        json!({ "at": "end_of_turn", "ends": "condition" })
    );
    assert_eq!(rules["concentration"], true);
    assert_eq!(rules["duration"], json!({ "minutes": 1 }));
    let refs: Vec<&str> = rules["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|p| p["expressedBy"].as_str())
        .collect();
    assert_eq!(refs, ["concentration", "condition:paralyzed", "repeat"]);
}

#[test]
fn two_sentences_build_one_save() {
    let rules = read_spell(&[STUNNING_STRIKE]);
    assert_eq!(rules["save"]["ability"], "constitution");
    assert_eq!(rules["save"]["onFail"]["conditions"], json!(["stunned"]));
}

#[test]
fn a_partial_match_never_matches() {
    // The save sentence with words after it the template does not have.
    let rules = read_spell(&[
        "The target must make a Constitution saving throw against your spell save DC.",
    ]);
    assert!(rules.get("save").is_none(), "{rules}");
    assert_eq!(rules["parts"][0]["missingKind"], "other");
    // A word outside the vocabulary does not fill a slot.
    let rules = read_spell(&["The target must make a Luck saving throw."]);
    assert!(rules.get("save").is_none(), "{rules}");
}

#[test]
fn an_unexpressed_sentence_carries_its_missing_kind() {
    let rules = read_spell(&[WEB]);
    let parts = rules["parts"].as_array().expect("parts");
    assert_eq!(parts[1]["missingKind"], "difficult_terrain");
    assert!(parts[1].get("expressedBy").is_none());
}

#[test]
fn a_phrase_of_another_kind_is_not_used() {
    assert!(
        read_rules(PhraseKind::Creature, &[FIREBALL], &manifest())
            .and_then(|r| r.get("save").cloned())
            .is_none()
    );
}

#[test]
fn creature_trait_lines_split_by_vocabulary() {
    // Ankheg-like immunity line, SRD 5.2.1 p. 307; a resistance line p. 274;
    // a vulnerability line p. 260.
    let immune = read_traits("Poison; Exhaustion, Poisoned", &manifest());
    assert_eq!(immune.damage_types, ["poison"]);
    assert_eq!(immune.conditions, ["exhaustion", "poisoned"]);
    assert!(immune.unknown.is_empty());
    let resist = read_traits("Bludgeoning, Piercing, Slashing", &manifest());
    assert_eq!(resist.damage_types, ["bludgeoning", "piercing", "slashing"]);
    let vulnerable = read_traits("Fire", &manifest());
    assert_eq!(vulnerable.damage_types, ["fire"]);
    let and = read_traits("Fire, Poison, and Thunder", &manifest());
    assert_eq!(and.damage_types, ["fire", "poison", "thunder"]);
}

#[test]
fn an_unknown_trait_word_is_named() {
    let traits = read_traits("Fire; Charmed, Bewildered", &manifest());
    assert_eq!(traits.damage_types, ["fire"]);
    assert_eq!(traits.conditions, ["charmed"]);
    assert_eq!(traits.unknown, ["Bewildered"]);
}

#[test]
fn sentences_split_on_full_stops_only() {
    assert_eq!(
        sentences("One creature (see “Monsters”) moves. It ends 10 ft. away."),
        [
            "One creature (see “Monsters”) moves.",
            "It ends 10 ft. away."
        ]
    );
}

fn imported(kind: &str, fields: &[(&str, &str)], text: Option<&str>) -> crate::Entry {
    crate::Entry {
        kind: kind.into(),
        name: "An entry".into(),
        name_state: crate::NameState::Clear,
        page: 141,
        values: fields
            .iter()
            .map(|(k, v)| (k.to_string(), crate::ReadValue::Clear(v.to_string())))
            .collect(),
        text: text.map(str::to_string),
        suspect: false,
        extras: None,
    }
}

/// Spec 126 T063: an imported entry is read by the phrases of its kind. A
/// field joins the reading only when a phrase reads it (Hold Person's
/// duration); a field no phrase reads (its range) is a label, not an
/// unread rule.
#[test]
fn an_imported_entry_reads_its_text_and_the_fields_a_phrase_reads() {
    let entry = imported(
        "spell",
        &[("duration", HOLD_PERSON_DURATION), ("range", "60 feet")],
        Some(HOLD_PERSON),
    );
    let rules = rules_of_entry(&entry, &manifest()).expect("read");
    assert_eq!(rules["concentration"], json!(true));
    assert_eq!(rules["save"]["ability"], json!("wisdom"));
    let texts: Vec<&str> = rules["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|p| p["text"].as_str())
        .collect();
    assert!(texts.contains(&HOLD_PERSON_DURATION), "{texts:?}");
    assert!(!texts.contains(&"60 feet"), "{texts:?}");
}

#[test]
fn an_entry_of_a_kind_with_no_phrases_or_no_text_carries_no_rules() {
    assert_eq!(
        rules_of_entry(&imported("magicItem", &[], Some(FIREBALL)), &manifest()),
        None
    );
    assert_eq!(
        rules_of_entry(
            &imported("spell", &[("range", "60 feet")], None),
            &manifest()
        ),
        None
    );
}

/// Spec 126 T063: the status a Game Master sees at review, judged as the
/// server judges a stored entry (FR-035).
#[test]
fn an_imported_entry_has_a_status_at_review() {
    use thunderforge_rules::status::StatusKind;
    let hold = imported(
        "spell",
        &[("duration", HOLD_PERSON_DURATION)],
        Some(HOLD_PERSON),
    );
    let status = status_of_entry(&hold, &manifest());
    assert_eq!(status.status, StatusKind::Partly);
    assert!(
        status
            .unexpressed
            .iter()
            .any(|u| u.text.starts_with("Choose a Humanoid")),
        "{status:?}"
    );
    let item = imported("magicItem", &[], Some("This bag has an interior space."));
    assert_eq!(
        status_of_entry(&item, &manifest()).status,
        StatusKind::Ruling
    );
}

/// Spec 126 T085: an imported creature's trait lines count toward its
/// status. Read words run; prose no vocabulary holds is left to people and
/// named. Vampire Familiar, p. 335: "Immunities ... Charmed (except from its
/// vampire master)".
#[test]
fn an_imported_creature_with_unreadable_trait_prose_runs_partly_naming_it() {
    use thunderforge_rules::status::StatusKind;
    let mut manifest = manifest();
    manifest["combat"]["damageTraits"] = json!({
        "resistances": "trait_data.resistances",
        "vulnerabilities": "trait_data.vulnerabilities",
        "immunities": "trait_data.immunities",
        "conditionImmunities": "trait_data.condition_immunities"
    });
    let read = imported(
        "creature",
        &[("immunities", "Poison; Exhaustion, Poisoned")],
        None,
    );
    assert_eq!(status_of_entry(&read, &manifest).status, StatusKind::Runs);

    let familiar = imported(
        "creature",
        &[(
            "immunities",
            "Poison; Charmed (except from its vampire master)",
        )],
        None,
    );
    let status = status_of_entry(&familiar, &manifest);
    assert_eq!(status.status, StatusKind::Partly, "{status:?}");
    assert!(
        status
            .unexpressed
            .iter()
            .any(|u| u.text.contains("except from its vampire master")),
        "{status:?}"
    );
}
