//! Spec 014 (FR-010, FR-011, FR-012): every way a formula can fail to
//! parse or resolve. A `FormulaError` is returned instead of ever
//! guessing, defaulting, truncating, or silently mis-evaluating.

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
    /// A formula references a placeholder with no supplied binding
    /// (FR-010) — never silently treated as zero.
    MissingPlaceholder(String),
    /// The FR-012 bound on total dice rolled in one resolution would be
    /// exceeded.
    DiceCountExceeded,
    /// The FR-012 bound on reroll/explosion iterations for a single die
    /// would be exceeded.
    IterationCapExceeded,
    /// Spec 084: a replay's recorded dice do not line up with the formula
    /// it was asked to replay them through.
    ReplayMismatch(String),
    /// The formula is longer than [`crate::MAX_FORMULA_LEN`] characters.
    /// Checked before the formula is read at all.
    FormulaTooLong,
    /// The formula nests deeper than [`crate::MAX_FORMULA_DEPTH`] levels
    /// (parentheses, unary minus, functions, pools, dice counts and sizes,
    /// and each operator of a chain like `1+1+1`).
    NestedTooDeeply,
    /// A die has more than [`crate::MAX_DIE_SIDES`] sides.
    DieTooLarge,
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
