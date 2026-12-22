//! Spec 128 T002: records what this engine does with the corpus, so the
//! engine that replaces it can be held to it. Run once, then removed.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::*;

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

#[test]
#[ignore = "spec 128 T002: run once to record the old engine"]
fn record_the_old_engine() {
    let corpus = include_str!("../fixtures/corpus.txt");
    let bindings = bindings();
    let mut out = Vec::new();
    for formula in corpus.lines().filter(|l| !l.is_empty()) {
        let parsed = DiceFormula::parse(formula);
        let mut entry = json!({
            "formula": formula,
            "valid": parsed.is_ok(),
            "rewrite": rewrite_json(formula),
        });
        let mut rolls = Vec::new();
        for seed in 1..=4u64 {
            let rolled = parsed
                .clone()
                .and_then(|f| resolve(&f, &bindings, &mut SplitMix(seed)));
            rolls.push(match rolled {
                Err(e) => json!({ "seed": seed, "err": e.to_string() }),
                Ok(r) => {
                    let lowest = r.dice.iter().position(|_| true).and_then(|_| {
                        r.dice
                            .iter()
                            .enumerate()
                            .min_by_key(|(i, d)| (d.final_value, *i))
                            .map(|(i, _)| i)
                    });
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
                    json!({
                        "seed": seed,
                        "resolution": r,
                        "breakdown": breakdown_json(breakdown(formula, &r, &bindings)),
                        "replay": replayed,
                    })
                }
            });
        }
        entry["rolls"] = Value::Array(rolls);
        out.push(entry);
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/old-engine.json");
    std::fs::write(path, serde_json::to_string(&out).unwrap()).unwrap();
}
