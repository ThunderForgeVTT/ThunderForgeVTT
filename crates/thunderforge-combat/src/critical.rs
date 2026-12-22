//! Critical hits as a declared rule (spec 126 R2, owner decision O1).
//!
//! A system declares the natural faces that crit (`combat.critical.natural`,
//! 5e's 20); a creature or an ability may widen the range down to a lower
//! face (`from`), and a condition may make any hit critical (`crit_on_hit`).
//! A system that declares no critical has none. How critical damage is
//! computed is the world's choice: the damage dice twice (modifiers once) or
//! the whole rolled total doubled.

use thunderforge_dice::{DieSides, RollResolution, TermEdit, rewrite_dice_terms};

use crate::records::{OUTCOME_CRITICAL, OUTCOME_HIT};
pub use thunderforge_rules::manifest::CriticalDamage;

/// Who widened a critical range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WideningSource {
    Actor,
    Ability,
    Item,
}

impl WideningSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Actor => "actor",
            Self::Ability => "ability",
            Self::Item => "item",
        }
    }
}

/// A widened range: the lowest natural face that crits, and whose it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widening {
    pub from: u8,
    pub source: WideningSource,
}

/// What a system and an attacker say crits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriticalRange {
    /// The system's declared natural faces.
    pub natural: Vec<u8>,
    /// The widest widening that applies, if any.
    pub widening: Option<Widening>,
}

/// The widest of several widenings (the lowest `from`); a widening never
/// narrows, so the caller adds the system's faces on top.
pub fn widest(candidates: &[Option<Widening>]) -> Option<Widening> {
    candidates
        .iter()
        .flatten()
        .copied()
        .reduce(|a, b| if b.from < a.from { b } else { a })
}

/// The natural face of an attack's die: the first kept numeric die of the
/// to-hit roll.
pub fn natural_face(resolution: &RollResolution) -> Option<i64> {
    resolution
        .dice
        .iter()
        .find(|die| die.kept && matches!(die.sides, DieSides::Numeric(_)))
        .map(|die| die.final_value)
}

/// An attack's outcome with criticals: [`crate::attack::judge`]'s, made
/// `critical` by a declared natural face (which hits whatever the defence),
/// by a face inside the widened range on a hit, or by a condition on a hit.
/// The reasons say which: `critical:natural:<face>`,
/// `critical:range:<from>:<actor|ability|item>`, `condition:<id>:crit_on_hit`.
/// With no `range` (the system declares no criticals) nothing is critical.
pub fn judge_critical(
    has_target: bool,
    defence: Option<i32>,
    total: f64,
    face: Option<i64>,
    range: Option<&CriticalRange>,
    crit_on_hit: Option<&str>,
) -> (&'static str, Vec<String>) {
    let base = crate::attack::judge(has_target, defence, total);
    let Some(range) = range else {
        return (base, Vec::new());
    };
    if !has_target {
        return (base, Vec::new());
    }
    if let Some(face) = face
        && range.natural.iter().any(|n| i64::from(*n) == face)
    {
        return (OUTCOME_CRITICAL, vec![format!("critical:natural:{face}")]);
    }
    if base != OUTCOME_HIT {
        return (base, Vec::new());
    }
    if let (Some(face), Some(widening)) = (face, range.widening)
        && face >= i64::from(widening.from)
    {
        return (
            OUTCOME_CRITICAL,
            vec![format!(
                "critical:range:{}:{}",
                widening.from,
                widening.source.as_str()
            )],
        );
    }
    if let Some(condition) = crit_on_hit {
        return (
            OUTCOME_CRITICAL,
            vec![format!("condition:{condition}:crit_on_hit")],
        );
    }
    (base, Vec::new())
}

/// The damage formula a critical rolls in `mode`: with `roll_dice_twice`,
/// every dice term's count doubled and modifiers left alone (`2d6+3` →
/// `4d6+3`); with `double_total`, the formula as it is (its total doubles).
/// A dice count written as anything but a number (`@level d6`) cannot be
/// doubled here: the error says so and the caller doubles the total instead.
pub fn critical_damage_formula(formula: &str, mode: CriticalDamage) -> Result<String, String> {
    match mode {
        CriticalDamage::DoubleTotal => Ok(formula.to_string()),
        CriticalDamage::RollDiceTwice => {
            let mut unwritten = false;
            let doubled = rewrite_dice_terms(formula, |term| match term.count {
                Some(count) => Some(TermEdit {
                    count: Some(count.saturating_mul(2)),
                    add: Vec::new(),
                }),
                None => {
                    unwritten = true;
                    None
                }
            })
            .map_err(|e| e.to_string())?;
            if unwritten {
                return Err(format!("{formula}: a dice count is not a number"));
            }
            Ok(doubled)
        }
    }
}

/// A critical's damage total in `mode`.
pub fn critical_total(mode: CriticalDamage, rolled: f64) -> f64 {
    match mode {
        CriticalDamage::RollDiceTwice => rolled,
        CriticalDamage::DoubleTotal => rolled * 2.0,
    }
}

/// The facet a critical damage roll records: `critical_damage:<mode>`.
pub fn critical_damage_facet(mode: CriticalDamage) -> String {
    format!("critical_damage:{}", mode.as_str())
}

#[cfg(test)]
#[path = "critical_tests.rs"]
mod tests;
