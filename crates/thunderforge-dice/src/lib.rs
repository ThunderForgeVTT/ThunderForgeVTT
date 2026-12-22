//! Spec 014: a standalone, zero-Bevy/zero-wasm-bindgen dice-formula
//! grammar and RNG-agnostic evaluator, importable natively (`crates/thunderforge-server`)
//! and under `wasm32-unknown-unknown` (`crates/thunderforge-engine`) with no
//! target-specific code inside the crate itself (research.md §3). The
//! evaluator's `resolve()` takes an injected `RngCore` and never reaches
//! for its own entropy — the caller that supplies a real,
//! OS-entropy-backed RNG (only `crates/thunderforge-server`'s `rollDice` mutation) is
//! the sole source of an authoritative roll (FR-001).

mod ast;
pub mod breakdown;
mod error;
mod eval;
mod parser;
mod replay;
mod rewrite;
#[cfg(feature = "wasm")]
mod wasm;

pub use breakdown::{Addend, AddendKind, Breakdown, breakdown};
pub use error::FormulaError;
pub use eval::{MAX_ITERATIONS_PER_DIE, MAX_TOTAL_DICE, PlaceholderBindings, resolve};
pub use replay::{Recorded, ReplayEdit, lowest_die, replay};
pub use rewrite::{AddModifier, TermEdit, TermView, rewrite_dice_terms};

/// The longest formula read, in characters. The longest formula any pack,
/// sheet or spec writes is under 60; this leaves room for long hand-typed
/// damage strings while keeping a caller's text from costing anything.
pub const MAX_FORMULA_LEN: usize = 1_000;

/// The deepest a formula's tree may be. Every walk of the tree (parsing,
/// evaluating, rewriting, dropping it) recurses this deep, so the bound is
/// what keeps them on the stack. Real formulas are under 10 deep; a chain of
/// sums such as `1d20 + STR + PROF + 2` is one level per operator.
pub const MAX_FORMULA_DEPTH: usize = 32;

/// The most sides a die may have. Percentile and d1000 tables fit; a die
/// size past this is refused, never wrapped or clamped.
pub const MAX_DIE_SIDES: u32 = 10_000;

/// Refuses a formula over [`MAX_FORMULA_LEN`] characters without reading
/// past that many. `DiceFormula::parse` calls it first; a server entry point
/// calls it before doing any work for the caller.
pub fn check_formula_length(source: &str) -> Result<(), FormulaError> {
    match source.chars().nth(MAX_FORMULA_LEN) {
        Some(_) => Err(FormulaError::FormulaTooLong),
        None => Ok(()),
    }
}

/// A parsed, validated formula. The only way to obtain one is
/// `DiceFormula::parse` — an unparseable string never produces a value
/// (FR-011).
#[derive(Debug, Clone, PartialEq)]
pub struct DiceFormula {
    pub(crate) source: String,
    pub(crate) ast: ast::Expr,
}

impl DiceFormula {
    pub fn parse(source: &str) -> Result<Self, FormulaError> {
        let ast = parser::parse(source)?;
        Ok(DiceFormula {
            source: source.to_string(),
            ast,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }
}

/// What kind of die a `DieOutcome` came from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DieSides {
    Numeric(u32),
    Fate,
    Coin,
}

/// Why a value in a die's chain after the first was rolled (spec 083
/// FR-002). A reroll replaces the value before it; an explosion adds to it.
/// A min/max clamp is not a step: a die was clamped exactly when its
/// `final_value` differs from [`DieOutcome::natural_value`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChainStep {
    Reroll,
    Explode,
}

/// One individual die's full history within a resolution (FR-013) — the
/// unit the presentation/animation layer renders.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DieOutcome {
    pub sides: DieSides,
    /// Every value this die produced, in order — index 0 is the
    /// original roll, subsequent entries are rerolls/explosions of
    /// *this* die.
    pub rolls: Vec<i64>,
    /// Why each value after the first was rolled: `steps[i]` explains
    /// `rolls[i + 1]`. Empty on a resolution stored before spec 083, which
    /// reads every extra value as a reroll.
    #[serde(default)]
    pub steps: Vec<ChainStep>,
    /// Whether this die's final value contributed to the aggregated
    /// result (`false` for a die dropped by a keep/drop modifier —
    /// dropped dice are represented, never hidden).
    pub kept: bool,
    /// The die's value: [`DieOutcome::natural_value`] (explosions added),
    /// then any min/max clamp. A die stored before explosions added shows
    /// its last roll here, and is displayed as stored.
    pub final_value: i64,
}

impl DieOutcome {
    /// The value the die's own chain came to, before any min/max clamp: a
    /// reroll replaces the value so far, an explosion adds to it. A chain
    /// stored before spec 083 has no steps, and reads as rerolls.
    pub fn natural_value(&self) -> i64 {
        let Some((&first, rest)) = self.rolls.split_first() else {
            return self.final_value;
        };
        rest.iter()
            .enumerate()
            .fold(first, |value, (i, &roll)| match self.steps.get(i) {
                Some(ChainStep::Explode) => value.saturating_add(roll),
                _ => roll,
            })
    }
}

/// A summed total (most formulas) or a success/failure count
/// (dice-pool-style formulas) — the shape is decided by the formula's
/// own notation, never a caller's expectation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ResolutionKind {
    Total(f64),
    SuccessCount(i64),
}

/// The result of one `resolve()` call.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RollResolution {
    /// The original formula source that was resolved (audit clarity).
    /// Placeholder names are not rewritten into this string — the
    /// substituted values are recorded separately by the caller
    /// (`world_roll_records.bindings`, data-model.md).
    pub formula: String,
    /// Every individual die actually rolled, including every
    /// reroll/explosion (FR-013).
    pub dice: Vec<DieOutcome>,
    pub kind: ResolutionKind,
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod limits_tests;

#[cfg(test)]
#[path = "record_tests.rs"]
mod record_tests;
