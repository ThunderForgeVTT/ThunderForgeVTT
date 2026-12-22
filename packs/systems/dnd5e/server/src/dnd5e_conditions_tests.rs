//! Spec 126 T018 (FR-006, SC-001's data half): the 5e pack's fifteen
//! conditions declare exactly the effects of contracts/pack-manifest.md's
//! table, and the status R12 computes from them is the table's.
//!
//! The rule texts behind the table are SRD 5.2.1's "Rules Glossary"
//! (CC-BY-4.0; attribution in the pack's `legal`). `ruling` items are
//! compared by id here; their texts are quoted from the SRD in the manifest.

use serde_json::{json, Value};
use thunderforge_rules::conditions::conditions_from_manifest;
use thunderforge_rules::status::{condition_status, StatusKind};

fn manifest() -> Value {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../system.json"))
        .expect("this pack's system.json");
    serde_json::from_str(&text).expect("system.json parses")
}

const SAVES_STR_DEX: [&str; 2] = ["saveStrength", "saveDexterity"];

/// The table: effects without ruling texts, the ruling ids, the status.
fn table() -> Vec<(&'static str, Value, Vec<&'static str>, StatusKind)> {
    let against =
        |apply: &str| json!({ "on": "rolls_against", "kinds": ["to_hit"], "apply": apply });
    let by = |apply: &str| json!({ "on": "rolls_by", "kinds": ["to_hit"], "apply": apply });
    let str_dex_fail = json!({ "on": "rolls_by", "kinds": ["check"], "checks": SAVES_STR_DEX, "apply": "auto_fail" });
    let within5 = |apply: &str| json!({ "on": "rolls_against", "kinds": ["to_hit"], "when": { "withinFeet": 5 }, "apply": apply });
    vec![
        (
            "blinded",
            json!({ "rolls": [against("advantage"), by("disadvantage")] }),
            vec!["sight-checks"],
            StatusKind::Partly,
        ),
        (
            "charmed",
            json!({}),
            vec!["cant-harm-charmer", "social-advantage"],
            StatusKind::Ruling,
        ),
        (
            "deafened",
            json!({}),
            vec!["hearing-checks"],
            StatusKind::Ruling,
        ),
        (
            "exhaustion",
            json!({
                "rolls": [ { "on": "rolls_by", "kinds": ["to_hit", "check"], "apply": "penalty", "perLevel": 2 } ],
                "speed": { "minusPerLevel": 5 }
            }),
            vec!["death-at-six", "long-rest"],
            StatusKind::Partly,
        ),
        (
            "frightened",
            json!({ "rolls": [
                { "on": "rolls_by", "kinds": ["to_hit"], "when": { "sourceInSight": true }, "apply": "disadvantage" },
                { "on": "rolls_by", "kinds": ["check"], "checkGroups": ["abilities", "skills"],
                  "when": { "sourceInSight": true }, "apply": "disadvantage" }
            ] }),
            vec!["cant-approach"],
            StatusKind::Partly,
        ),
        (
            "grappled",
            json!({ "speed": { "set": 0 } }),
            vec!["attacks-affected", "movable"],
            StatusKind::Partly,
        ),
        (
            "incapacitated",
            json!({ "restrict": ["actions", "bonus_actions", "reactions", "speech", "concentration"] }),
            vec!["surprised"],
            StatusKind::Partly,
        ),
        (
            "invisible",
            json!({ "rolls": [against("disadvantage"), by("advantage")] }),
            vec!["seen", "surprise", "concealed"],
            StatusKind::Partly,
        ),
        (
            "paralyzed",
            json!({
                "rolls": [str_dex_fail.clone(), against("advantage"), within5("crit_on_hit")],
                "speed": { "set": 0 },
                "implies": ["incapacitated"]
            }),
            vec![],
            StatusKind::Runs,
        ),
        (
            "petrified",
            json!({
                "rolls": [against("advantage"), str_dex_fail.clone()],
                "speed": { "set": 0 },
                "implies": ["incapacitated"],
                "damage": { "resistAll": true, "immuneConditions": ["poisoned"] }
            }),
            vec!["inanimate"],
            StatusKind::Partly,
        ),
        (
            "poisoned",
            json!({ "rolls": [
                by("disadvantage"),
                { "on": "rolls_by", "kinds": ["check"], "checkGroups": ["abilities", "skills"], "apply": "disadvantage" }
            ] }),
            vec![],
            StatusKind::Runs,
        ),
        (
            "prone",
            json!({
                "rolls": [
                    by("disadvantage"),
                    within5("advantage"),
                    { "on": "rolls_against", "kinds": ["to_hit"], "when": { "beyondFeet": 5 }, "apply": "disadvantage" }
                ],
                "speed": { "standUpCost": "half" }
            }),
            vec!["crawl"],
            StatusKind::Partly,
        ),
        (
            "restrained",
            json!({
                "rolls": [
                    against("advantage"),
                    by("disadvantage"),
                    { "on": "rolls_by", "kinds": ["check"], "checks": ["saveDexterity"], "apply": "disadvantage" }
                ],
                "speed": { "set": 0 }
            }),
            vec![],
            StatusKind::Runs,
        ),
        (
            "stunned",
            json!({
                "rolls": [str_dex_fail.clone(), against("advantage")],
                "implies": ["incapacitated"]
            }),
            vec![],
            StatusKind::Runs,
        ),
        (
            "unconscious",
            json!({
                "rolls": [against("advantage"), str_dex_fail, within5("crit_on_hit")],
                "speed": { "set": 0 },
                "implies": ["incapacitated", "prone"]
            }),
            vec!["drops-held", "unaware"],
            StatusKind::Partly,
        ),
    ]
}

#[test]
fn the_fifteen_conditions_declare_the_table_s_effects_and_statuses() {
    let manifest = manifest();
    let declared = conditions_from_manifest(&manifest);
    let table = table();
    assert_eq!(declared.len(), 15, "5e declares fifteen conditions");
    for (id, effects, rulings, status) in table {
        let condition = declared
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} is declared"));
        let actual = condition.effects.clone().unwrap_or_default();
        let ruling_ids: Vec<&str> = actual.ruling.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ruling_ids, rulings, "{id}: its ruling reminders");
        assert!(
            actual.ruling.iter().all(|r| !r.text.trim().is_empty()),
            "{id}: every reminder has its rule text"
        );
        let mut without_rulings = actual.clone();
        without_rulings.ruling.clear();
        assert_eq!(
            serde_json::to_value(&without_rulings).expect("serialises"),
            effects,
            "{id}: its effects"
        );
        assert_eq!(
            condition_status(condition.effects.as_ref()),
            status,
            "{id}: its status"
        );
    }
}

#[test]
fn exhaustion_has_six_levels() {
    let declared = conditions_from_manifest(&manifest());
    let exhaustion = declared
        .iter()
        .find(|c| c.id == "exhaustion")
        .expect("declared");
    assert_eq!(exhaustion.levels.map(|l| l.max), Some(6));
}

#[test]
fn the_manifest_s_criticals_advantage_and_critical_range_field_are_declared() {
    let manifest = manifest();
    assert_eq!(
        manifest["combat"]["critical"],
        json!({ "natural": [20], "rangeFrom": "trait_data.critical_range", "damage": "roll_dice_twice" })
    );
    assert_eq!(manifest["combat"]["advantage"], json!("cancel"));
    let traits = &manifest["data_types"]["trait_data"]["properties"];
    assert_eq!(traits["critical_range"]["type"], json!("integer"));
    assert_eq!(traits["critical_range_source"]["type"], json!("string"));
}
