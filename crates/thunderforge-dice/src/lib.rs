//! ThunderForge's dice: the shared crate `mbr-dice`, read in its ThunderForge
//! dialect (spec 128).
//!
//! `mbr-dice` reads a formula in its own notation unless told otherwise, and
//! in that notation some ThunderForge formulas roll differently (`6d6xcs>=5`)
//! or not at all (`1d20 + dc`). Every function here that reads formula text
//! reads it with [`ParseOptions::THUNDERFORGE`], so a formula means what it
//! always has and the same seed rolls the same dice. Nothing else in the
//! workspace depends on `mbr-dice` (`dialect_guard_tests.rs`), and clippy
//! refuses its default-dialect entry points (`clippy.toml`).
//!
//! The dice still own no entropy: [`resolve`] takes the caller's `Rng`, and
//! only the server's `rollDice` makes a roll that counts.

mod error;
#[cfg(feature = "wasm")]
mod wasm;

pub use error::FormulaError;
use mbr_dice::ParseOptions;
pub use mbr_dice::{
    AddModifier, Addend, AddendKind, Breakdown, ChainStep, DieOutcome, DieSides,
    MAX_ITERATIONS_PER_DIE, MAX_TOTAL_DICE, PlaceholderBindings, Recorded, ReplayEdit,
    ResolutionKind, RollResolution, TermEdit, TermView, lowest_die,
};
use rand_core::Rng;

/// How ThunderForge reads every formula: its dialect and its limits.
const OPTIONS: ParseOptions = ParseOptions::THUNDERFORGE;

/// The longest formula read, in characters.
pub const MAX_FORMULA_LEN: usize = OPTIONS.limits.max_len;

/// The deepest a formula's tree may be, counting each operator of a chain
/// such as `1 + 1 + 1`.
pub const MAX_FORMULA_DEPTH: usize = OPTIONS.limits.max_depth;

/// The most sides a die may have. Larger is refused, never wrapped.
pub const MAX_DIE_SIDES: u32 = OPTIONS.limits.max_sides;

/// Refuses a formula over [`MAX_FORMULA_LEN`] characters without reading
/// past that many. A server entry point calls it before doing any work for
/// the caller; [`DiceFormula::parse`] checks it too.
pub fn check_formula_length(source: &str) -> Result<(), FormulaError> {
    match source.chars().nth(MAX_FORMULA_LEN) {
        Some(_) => Err(FormulaError::FormulaTooLong),
        None => Ok(()),
    }
}

/// A parsed, valid formula, read in the ThunderForge dialect. The only way
/// to get one is [`DiceFormula::parse`].
#[derive(Debug, Clone, PartialEq)]
pub struct DiceFormula(mbr_dice::DiceFormula);

impl DiceFormula {
    #[allow(clippy::disallowed_methods)] // the one pinned call
    pub fn parse(source: &str) -> Result<Self, FormulaError> {
        mbr_dice::DiceFormula::parse_with(source, OPTIONS)
            .map(DiceFormula)
            .map_err(FormulaError::from)
    }

    pub fn source(&self) -> &str {
        self.0.source()
    }
}

/// Rolls `formula`, with `bindings` for its placeholders and `rng` as the only
/// source of randomness.
pub fn resolve<R: Rng>(
    formula: &DiceFormula,
    bindings: &PlaceholderBindings,
    rng: &mut R,
) -> Result<RollResolution, FormulaError> {
    mbr_dice::resolve(&formula.0, bindings, rng).map_err(FormulaError::from)
}

/// Explains a resolved roll as arithmetic a player can follow, or `None`
/// when the formula is not a plain sum or a single success count.
#[allow(clippy::disallowed_methods)] // the one pinned call
pub fn breakdown(
    formula: &str,
    resolution: &RollResolution,
    bindings: &PlaceholderBindings,
) -> Option<Breakdown> {
    mbr_dice::breakdown_with(formula, resolution, bindings, OPTIONS)
}

/// Rolls a stored roll again through `reshaped` (or its own formula), keeping
/// its dice, and applying `edit`.
#[allow(clippy::disallowed_methods)] // the one pinned call
pub fn replay<R: Rng>(
    original: Recorded<'_>,
    reshaped: Option<&str>,
    edit: ReplayEdit,
    rng: &mut R,
) -> Result<RollResolution, FormulaError> {
    mbr_dice::replay_with(original, reshaped, edit, rng, OPTIONS).map_err(FormulaError::from)
}

/// Rewrites `formula`'s dice terms with `edit`. A formula no term of which is
/// edited comes back byte for byte.
#[allow(clippy::disallowed_methods)] // the one pinned call
pub fn rewrite_dice_terms(
    formula: &str,
    edit: impl FnMut(&TermView) -> Option<TermEdit>,
) -> Result<String, FormulaError> {
    mbr_dice::rewrite_dice_terms_with(formula, edit, OPTIONS).map_err(FormulaError::from)
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod limits_tests;

#[cfg(test)]
#[path = "parity_tests.rs"]
mod parity_tests;

#[cfg(test)]
#[path = "stored_tests.rs"]
mod stored_tests;

#[cfg(test)]
#[path = "dialect_guard_tests.rs"]
mod dialect_guard_tests;

// The old engine's own tests, kept: they now hold the shared crate's
// ThunderForge dialect to what the old engine did.
#[cfg(test)]
#[path = "breakdown_tests.rs"]
mod breakdown_tests;

#[cfg(test)]
#[path = "eval_steps_tests.rs"]
mod eval_steps_tests;

#[cfg(test)]
#[path = "replay_tests.rs"]
mod replay_tests;

#[cfg(test)]
#[path = "rewrite_tests.rs"]
mod rewrite_tests;
