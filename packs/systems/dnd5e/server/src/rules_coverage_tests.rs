//! Spec 126 T070 (R15, contracts/coverage-json.md): how much of what this
//! pack ships the engine runs, measured over its conditions and the SRD
//! 5.2.1 content it ships, held against the committed baseline
//! `rules-coverage.json`. A drop fails; a rise never does. The baseline is
//! raised only by `node scripts/rules-coverage-metrics.mjs --write`, in its
//! own commit.
//!
//! The test writes what it measured to `RULES_COVERAGE_OUT` when that is
//! set: the script reads it to write the baseline and the published
//! numbers (`marketing/rules-coverage.json`).

use crate::srd_content::{creatures, spells, SrdCreature, SRD_PDF_SHA256};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use thunderforge_rules::block::RulesBlock;
use thunderforge_rules::conditions::conditions_from_manifest;
use thunderforge_rules::status::{of, of_condition, StatusKind};

const ABILITIES: [&str; 6] = [
    "strength",
    "dexterity",
    "constitution",
    "intelligence",
    "wisdom",
    "charisma",
];

fn manifest() -> Value {
    serde_json::from_str(include_str!("../../system.json")).expect("system.json parses")
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Whether a spell's text calls for a saving throw: someone makes one, or
/// must succeed on one, with a named ability. A spell that only grants
/// Advantage on saving throws calls for none.
pub(crate) fn calls_for_save(text: &str) -> bool {
    let text = text.to_lowercase();
    ABILITIES.iter().any(|ability| {
        let wanted = format!("{ability} saving throw");
        text.match_indices(&wanted).any(|(at, _)| {
            let before = &text[..at];
            let after = &text[at + wanted.len()..];
            [
                "make a ",
                "makes a ",
                "make an ",
                "makes an ",
                "succeed on a ",
                "succeeds on a ",
                "fails a ",
                "fail a ",
                "makes another ",
                "make another ",
            ]
            .iter()
            .any(|lead| before.ends_with(lead))
                || after.starts_with(':')
        })
    })
}

/// A creature prints a trait line when the reader found one: read into
/// the trait fields, or kept as words it could not read.
fn has_traits(c: &SrdCreature) -> bool {
    !(c.resistances.is_empty()
        && c.vulnerabilities.is_empty()
        && c.immunities.is_empty()
        && c.condition_immunities.is_empty()
        && c.unread_traits.is_empty())
}

fn word(status: StatusKind) -> &'static str {
    match status {
        StatusKind::Runs => "runs",
        StatusKind::Partly => "partly",
        StatusKind::Ruling => "ruling",
    }
}

fn rank(status: &str) -> u8 {
    match status {
        "runs" => 2,
        "partly" => 1,
        _ => 0,
    }
}

#[derive(Default)]
struct Share {
    total: u32,
    runs: u32,
    partly: u32,
    ruling: u32,
}

impl Share {
    fn count(&mut self, status: &str) {
        self.total += 1;
        match status {
            "runs" => self.runs += 1,
            "partly" => self.partly += 1,
            _ => self.ruling += 1,
        }
    }
    fn json(&self) -> Value {
        json!({ "total": self.total, "runs": self.runs, "partly": self.partly, "ruling": self.ruling })
    }
}

fn status_of(rules: Option<&Value>, has_text: bool, manifest: &Value) -> &'static str {
    let block: Option<RulesBlock> = rules.and_then(|r| serde_json::from_value(r.clone()).ok());
    word(of(block.as_ref(), has_text, manifest, None).status)
}

/// Everything measured, in the baseline's shape.
pub(crate) fn measure() -> Value {
    let manifest = manifest();
    let mut entries = BTreeMap::new();
    let mut condition = Share::default();
    let mut spell = Share::default();
    let mut with_save = Share::default();
    let mut monster = Share::default();

    for c in conditions_from_manifest(&manifest) {
        let status = word(of_condition(c.effects.as_ref(), None).status);
        condition.count(status);
        entries.insert(format!("condition:{}", c.id), status);
    }
    for s in spells().entries {
        let status = status_of(s.rules.as_ref(), !s.text.is_empty(), &manifest);
        spell.count(status);
        if calls_for_save(&s.text) {
            with_save.count(status);
        }
        entries.insert(format!("spell:{}", slug(&s.name)), status);
    }
    let (mut traits_total, mut traits_applied) = (0u32, 0u32);
    for c in creatures().entries {
        let status = status_of(c.rules.as_ref(), !c.text.is_empty(), &manifest);
        monster.count(status);
        entries.insert(format!("creature:{}", slug(&c.name)), status);
        if has_traits(&c) {
            traits_total += 1;
            if c.unread_traits.is_empty() {
                traits_applied += 1;
            }
        }
    }
    json!({
        "generatedBy": "node scripts/rules-coverage-metrics.mjs --write",
        "srd": { "source": "System Reference Document 5.2.1", "sha256": SRD_PDF_SHA256 },
        "entries": entries,
        "shares": {
            "condition": condition.json(),
            "spell": spell.json(),
            "spell_with_save": with_save.json(),
            "monster_ability": monster.json(),
            "creature_traits": { "total": traits_total, "applied": traits_applied },
        }
    })
}

fn ratio(top: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        top as f64 / total as f64
    }
}

/// What dropped between `baseline` and `now`: entries missing or lower,
/// and shares lower.
pub(crate) fn drops(baseline: &Value, now: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let empty = Map::new();
    let now_entries = now["entries"].as_object().unwrap_or(&empty);
    for (id, was) in baseline["entries"].as_object().unwrap_or(&empty) {
        let was = was.as_str().unwrap_or("ruling");
        match now_entries.get(id).and_then(Value::as_str) {
            None => out.push(format!("{id} is no longer shipped (was {was})")),
            Some(is) if rank(is) < rank(was) => out.push(format!("{id}: {was} -> {is}")),
            Some(_) => {}
        }
    }
    for (kind, was) in baseline["shares"].as_object().unwrap_or(&empty) {
        let is = &now["shares"][kind];
        let n = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0);
        let pairs: Vec<(&str, f64, f64)> = if kind == "creature_traits" {
            vec![(
                "applied",
                ratio(n(was, "applied"), n(was, "total")),
                ratio(n(is, "applied"), n(is, "total")),
            )]
        } else {
            vec![
                (
                    "runs",
                    ratio(n(was, "runs"), n(was, "total")),
                    ratio(n(is, "runs"), n(is, "total")),
                ),
                (
                    "runs + partly",
                    ratio(n(was, "runs") + n(was, "partly"), n(was, "total")),
                    ratio(n(is, "runs") + n(is, "partly"), n(is, "total")),
                ),
            ]
        };
        for (what, before, after) in pairs {
            if after + 1e-9 < before {
                out.push(format!("{kind} {what} share {before:.4} -> {after:.4}"));
            }
        }
    }
    out
}

#[test]
fn a_spell_that_calls_for_a_save_is_told_from_one_that_grants_advantage() {
    assert!(calls_for_save(
        "Each creature in a 20-foot-radius Sphere makes a Dexterity saving throw"
    ));
    assert!(calls_for_save(
        "The target must succeed on a Wisdom saving throw or"
    ));
    assert!(calls_for_save(
        "Constitution Saving Throw: DC equals your spell save DC"
    ));
    assert!(!calls_for_save(
        "The target has Advantage on Wisdom saving throws."
    ));
}

#[test]
fn a_drop_is_named_and_a_rise_is_not() {
    let was = json!({
        "entries": { "spell:a": "partly", "spell:b": "runs" },
        "shares": { "spell": { "total": 2, "runs": 1, "partly": 1, "ruling": 0 } }
    });
    let rose = json!({
        "entries": { "spell:a": "runs", "spell:b": "runs", "spell:c": "ruling" },
        "shares": { "spell": { "total": 3, "runs": 2, "partly": 0, "ruling": 1 } }
    });
    // runs 1/2 -> 2/3 rises; runs + partly 2/2 -> 2/3 drops.
    assert_eq!(
        drops(&was, &rose),
        ["spell runs + partly share 1.0000 -> 0.6667"]
    );
    let fell = json!({
        "entries": { "spell:a": "ruling" },
        "shares": { "spell": { "total": 1, "runs": 0, "partly": 0, "ruling": 1 } }
    });
    let found = drops(&was, &fell);
    assert!(
        found.contains(&"spell:a: partly -> ruling".to_string()),
        "{found:?}"
    );
    assert!(
        found.contains(&"spell:b is no longer shipped (was runs)".to_string()),
        "{found:?}"
    );
}

#[test]
fn coverage_never_drops_below_the_baseline() {
    let now = measure();
    if let Ok(out) = std::env::var("RULES_COVERAGE_OUT") {
        std::fs::write(&out, serde_json::to_string_pretty(&now).expect("json"))
            .expect("RULES_COVERAGE_OUT is writable");
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../rules-coverage.json");
    let baseline: Value = serde_json::from_str(
        &std::fs::read_to_string(path)
            .expect("rules-coverage.json: write the first baseline with `node scripts/rules-coverage-metrics.mjs --write`"),
    )
    .expect("rules-coverage.json parses");
    assert_eq!(
        baseline["srd"]["sha256"], SRD_PDF_SHA256,
        "the baseline measured another PDF"
    );
    let dropped = drops(&baseline, &now);
    assert!(
        dropped.is_empty(),
        "coverage dropped:\n{}",
        dropped.join("\n")
    );
}
