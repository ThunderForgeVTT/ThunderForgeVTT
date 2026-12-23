//! Spec 128 FR-004: the shared crate, read in the ThunderForge dialect, rolls
//! what the old engine rolled.
//!
//! `fixtures/old-engine.json` was written by the old engine at `4cfbf6f0`
//! (commit "Dice: record the old engine's rolls…"), from `fixtures/corpus.txt`:
//! every formula in our tests, packs and system rules, four seeds each. For
//! each, the same validity, refusal wording, dice, result, breakdown, rewrites
//! and replay must come back here.
//!
//! Accepted differences (the shared team's list, spec 128 Context):
//! - a zero total may be `0` where it was `-0`: totals compare by value;
//! - `6d6cs3cs5`: the breakdown marks dice by the first condition, not the
//!   last (both engines always counted by the first);
//! - a formula that does not parse is refused at the same place with the
//!   shared crate's description of what is wrong (`SYNTAX_DETAIL`); the
//!   limit refusals keep ThunderForge's words exactly (`limits_tests.rs`);
//! - a modifier number over 4,294,967,295 is refused (`NEWLY_REFUSED`);
//! - `flip` is a coin, not a placeholder (`NEWER_NOTATION`).

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::*;

/// SplitMix64, as the recorder used it.
pub(crate) struct SplitMix(pub u64);

impl rand_core::TryRng for SplitMix {
    type Error = std::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok((self.try_next_u64()? >> 32) as u32)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Ok(z ^ (z >> 31))
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        for chunk in dest.chunks_mut(8) {
            let b = self.try_next_u64()?.to_le_bytes();
            chunk.copy_from_slice(&b[..chunk.len()]);
        }
        Ok(())
    }
}

fn bindings() -> PlaceholderBindings {
    [
        ("MODIFIER", 3.0),
        ("MODIFIERS", 1.0),
        ("STAT", 2.0),
        ("STR", 1.0),
        ("X", 4.0),
        ("MOD", 2.0),
        ("MODX", 1.0),
        ("SPIRIT", 2.0),
        ("CUNNING", 3.0),
        ("POOL", 5.0),
        ("SKILL", 2.0),
        ("PROF", 2.0),
        ("modifier", 3.0),
        ("x", 4.0),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect::<HashMap<_, _>>()
}

/// Breakdowns marked by the first of a repeated counting condition.
const FIRST_CONDITION_MARKS: &[&str] = &["6d6cs3cs5"];

/// Refused by both, in other words: compared as "refused by the parser".
const SYNTAX_DETAIL: &[&str] = &["1d20 + DEX", "1d6xq", "1d6xyz", "d{sides}"];

/// Read by the old engine, refused by the shared crate.
const NEWLY_REFUSED: &[&str] = &["1d6x4294967296"];

/// Newer notation the old engine did not have.
const NEWER_NOTATION: &[&str] = &["flip"];

/// `value` with each refusal's text cut to "refused by the parser" when it
/// is one.
fn parse_refusals(value: &Value) -> Value {
    match value {
        Value::String(s) if s.starts_with("formula parse error at position ") => {
            Value::String("refused by the parser".into())
        }
        Value::Array(a) => Value::Array(a.iter().map(parse_refusals).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), parse_refusals(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn breakdown_json(b: Option<Breakdown>) -> Value {
    match b {
        None => Value::Null,
        Some(Breakdown::Successes(marks)) => json!({ "successes": marks }),
        Some(Breakdown::Sum(addends)) => json!({ "sum": addends.iter().map(|a| match &a.kind {
            AddendKind::Die { index, value } => json!({"neg": a.negative, "die": index, "value": value}),
            AddendKind::Constant { value, placeholder } => json!({"neg": a.negative, "constant": value, "placeholder": placeholder}),
        }).collect::<Vec<_>>() }),
    }
}

fn rewrite_json(formula: &str) -> Value {
    let advantage = rewrite_dice_terms(formula, |t| {
        (t.sides == Some(20) && !t.keeps).then(|| TermEdit {
            count: t.count.map(|c| c + 1),
            add: vec![AddModifier::KeepHighest(1)],
        })
    });
    let lucky = rewrite_dice_terms(formula, |t| {
        (t.sides == Some(20)).then(|| TermEdit {
            count: None,
            add: vec![AddModifier::RerollOnceEq(1), AddModifier::Min(2)],
        })
    });
    let r = |x: Result<String, FormulaError>| match x {
        Ok(s) => json!({ "ok": s }),
        Err(e) => json!({ "err": e.to_string() }),
    };
    json!({ "advantage": r(advantage), "lucky": r(lucky) })
}

/// A value with every number read as f64, so `-0.0` equals `0.0` and `3`
/// equals `3.0`.
fn by_value(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().map(|f| if f == 0.0 { 0.0 } else { f })),
        Value::Array(a) => Value::Array(a.iter().map(by_value).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), by_value(v))).collect())
        }
        other => other.clone(),
    }
}

fn roll_json(formula: &str, parsed: &Result<DiceFormula, FormulaError>, seed: u64) -> Value {
    let bindings = bindings();
    let rolled = parsed
        .clone()
        .and_then(|f| resolve(&f, &bindings, &mut SplitMix(seed)));
    match rolled {
        Err(e) => json!({ "seed": seed, "err": e.to_string() }),
        Ok(r) => {
            let lowest = r
                .dice
                .iter()
                .enumerate()
                .min_by_key(|(i, d)| (d.final_value, *i))
                .map(|(i, _)| i);
            let replayed = lowest.map(|i| {
                match replay(
                    Recorded {
                        formula,
                        bindings: &bindings,
                        resolution: &r,
                    },
                    None,
                    ReplayEdit::RerollDie(i),
                    &mut SplitMix(seed + 100),
                ) {
                    Ok(again) => json!({ "ok": again }),
                    Err(e) => json!({ "err": e.to_string() }),
                }
            });
            let breakdown = if FIRST_CONDITION_MARKS.contains(&formula) {
                Value::String("accepted difference".into())
            } else {
                breakdown_json(breakdown(formula, &r, &bindings))
            };
            json!({
                "seed": seed,
                "resolution": r,
                "breakdown": breakdown,
                "replay": replayed,
            })
        }
    }
}

#[test]
fn the_shared_dice_roll_what_the_old_engine_rolled() {
    let recorded: Vec<Value> =
        serde_json::from_str(include_str!("../fixtures/old-engine.json")).unwrap();
    assert_eq!(
        recorded.len(),
        include_str!("../fixtures/corpus.txt").lines().count()
    );
    let mut mismatches = Vec::new();
    for entry in &recorded {
        let formula = entry["formula"].as_str().unwrap();
        let parsed = DiceFormula::parse(formula);
        if NEWLY_REFUSED.contains(&formula) {
            assert_eq!(entry["valid"], Value::Bool(true), "{formula}");
            assert!(parsed.is_err(), "{formula}");
            continue;
        }
        if NEWER_NOTATION.contains(&formula) {
            assert!(parsed.is_ok(), "{formula}");
            continue;
        }
        let syntax = SYNTAX_DETAIL.contains(&formula);
        let seen = |v: Value| if syntax { parse_refusals(&v) } else { v };
        if Value::Bool(parsed.is_ok()) != entry["valid"] {
            mismatches.push(format!("{formula}: valid {}", parsed.is_ok()));
            continue;
        }
        if seen(rewrite_json(formula)) != seen(entry["rewrite"].clone()) {
            mismatches.push(format!(
                "{formula}: rewrite {} != {}",
                rewrite_json(formula),
                entry["rewrite"]
            ));
        }
        for old in entry["rolls"].as_array().unwrap() {
            let seed = old["seed"].as_u64().unwrap();
            let mut old = old.clone();
            if FIRST_CONDITION_MARKS.contains(&formula) && old.get("breakdown").is_some() {
                old["breakdown"] = Value::String("accepted difference".into());
            }
            let new = roll_json(formula, &parsed, seed);
            if seen(by_value(&new)) != seen(by_value(&old)) {
                mismatches.push(format!("{formula} seed {seed}:\n  new {new}\n  old {old}"));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} differences from the old engine:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
