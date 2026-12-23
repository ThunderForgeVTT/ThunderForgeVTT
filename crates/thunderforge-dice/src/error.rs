//! Every way a formula can fail to parse or resolve, in ThunderForge's words.
//!
//! The shared crate reports its three limits (too long, too deep, a die too
//! large) as parse errors in its own wording. Players have always read
//! ThunderForge's, so they are mapped back here and nothing a user sees
//! changes (spec 128 FR-005). `limits_tests.rs` fails if the shared crate
//! ever rewords one.

use std::fmt;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FormulaError {
    /// Malformed syntax: unbalanced grouping, unknown modifier, a
    /// malformed comparison condition, or any other parse-time failure.
    ParseError { message: String, position: usize },
    /// An arithmetic sub-expression divides by zero.
    DivisionByZero,
    /// A math function (or the final result) produced NaN/infinity.
    NonFiniteResult,
    /// A formula references a placeholder with no supplied binding — never
    /// silently treated as zero.
    MissingPlaceholder(String),
    /// More dice would be rolled than [`crate::MAX_TOTAL_DICE`].
    DiceCountExceeded,
    /// One die rerolled or exploded more than [`crate::MAX_ITERATIONS_PER_DIE`]
    /// times.
    IterationCapExceeded,
    /// A replay's recorded dice do not line up with the formula it was asked
    /// to replay them through.
    ReplayMismatch(String),
    /// The formula is longer than [`crate::MAX_FORMULA_LEN`] characters.
    FormulaTooLong,
    /// The formula nests deeper than [`crate::MAX_FORMULA_DEPTH`] levels.
    NestedTooDeeply,
    /// A die has more than [`crate::MAX_DIE_SIDES`] sides.
    DieTooLarge,
}

impl From<mbr_dice::FormulaError> for FormulaError {
    fn from(error: mbr_dice::FormulaError) -> Self {
        use mbr_dice::FormulaError as Shared;
        match error {
            Shared::ParseError { message, position } => {
                limit(&message).unwrap_or(FormulaError::ParseError { message, position })
            }
            Shared::DivisionByZero => FormulaError::DivisionByZero,
            Shared::NonFiniteResult => FormulaError::NonFiniteResult,
            Shared::MissingPlaceholder(name) => FormulaError::MissingPlaceholder(name),
            Shared::DiceCountExceeded => FormulaError::DiceCountExceeded,
            Shared::IterationCapExceeded => FormulaError::IterationCapExceeded,
            Shared::ReplayMismatch(why) => FormulaError::ReplayMismatch(why),
            // A refusal added by a later release reads in its own words.
            other => FormulaError::ParseError {
                message: other.to_string(),
                position: 0,
            },
        }
    }
}

/// Which of ThunderForge's limits a shared-crate parse error is, by its
/// fixed wording in the ThunderForge dialect.
fn limit(message: &str) -> Option<FormulaError> {
    let too_long = format!(
        "a formula may be at most {} characters long",
        crate::MAX_FORMULA_LEN
    );
    let too_deep = format!(
        "a formula may be at most {} levels deep",
        crate::MAX_FORMULA_DEPTH
    );
    let too_large = format!("die size must be between 1 and {}", crate::MAX_DIE_SIDES);
    if message == too_long {
        Some(FormulaError::FormulaTooLong)
    } else if message.starts_with(&too_deep) {
        Some(FormulaError::NestedTooDeeply)
    } else if message == too_large {
        Some(FormulaError::DieTooLarge)
    } else {
        None
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormulaError::ParseError { message, position } => {
                write!(f, "formula parse error at position {position}: {message}")
            }
            FormulaError::DivisionByZero => write!(f, "division by zero"),
            FormulaError::NonFiniteResult => write!(f, "result is not a finite number"),
            FormulaError::MissingPlaceholder(name) => {
                write!(f, "missing value for placeholder \"{name}\"")
            }
            FormulaError::DiceCountExceeded => {
                write!(f, "formula would roll more dice than the allowed bound")
            }
            FormulaError::IterationCapExceeded => {
                write!(
                    f,
                    "a die's reroll/explosion chain exceeded the allowed bound"
                )
            }
            FormulaError::ReplayMismatch(why) => {
                write!(f, "the recorded dice do not fit the formula: {why}")
            }
            FormulaError::FormulaTooLong => write!(
                f,
                "formula is longer than {} characters",
                crate::MAX_FORMULA_LEN
            ),
            FormulaError::NestedTooDeeply => write!(
                f,
                "formula is nested too deeply (more than {} levels)",
                crate::MAX_FORMULA_DEPTH
            ),
            FormulaError::DieTooLarge => write!(
                f,
                "a die may not have more than {} sides",
                crate::MAX_DIE_SIDES
            ),
        }
    }
}

impl std::error::Error for FormulaError {}
