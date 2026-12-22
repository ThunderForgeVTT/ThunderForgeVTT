# Contract: `thunderforge-dice` (wrapper)

Every function that reads formula text reads it in
`mbr_dice::ParseOptions::THUNDERFORGE`. There is no way to reach the default
dialect through this crate.

```rust
pub struct DiceFormula;                     // newtype over mbr_dice::DiceFormula
impl DiceFormula {
    pub fn parse(source: &str) -> Result<Self, FormulaError>;
    pub fn source(&self) -> &str;
}
pub fn check_formula_length(source: &str) -> Result<(), FormulaError>;
pub fn resolve<R: rand_core::Rng + ?Sized>(f: &DiceFormula, b: &PlaceholderBindings, rng: &mut R)
    -> Result<RollResolution, FormulaError>;
pub fn breakdown(formula: &str, r: &RollResolution, b: &PlaceholderBindings) -> Option<Breakdown>;
pub fn replay<R>(recorded: Recorded<'_>, reshaped: Option<&str>, edit: ReplayEdit, rng: &mut R)
    -> Result<RollResolution, FormulaError>;
pub fn rewrite_dice_terms(formula: &str, edit: impl FnMut(&TermView) -> TermEdit)
    -> Result<String, FormulaError>;
pub const MAX_FORMULA_LEN: usize = 1_000;   // characters
pub const MAX_FORMULA_DEPTH: usize = 32;
pub const MAX_DIE_SIDES: u32 = 10_000;
pub enum FormulaError { ParseError{message, position}, DivisionByZero, NonFiniteResult,
    MissingPlaceholder(String), DiceCountExceeded, IterationCapExceeded,
    ReplayMismatch(String), FormulaTooLong, NestedTooDeeply, DieTooLarge }
// Display: word for word as before.
```

Re-exported unchanged from `mbr-dice`: `RollResolution`, `DieOutcome`,
`DieSides`, `ChainStep`, `ResolutionKind`, `Breakdown`, `Addend`,
`AddendKind`, `TermEdit`, `TermView`, `AddModifier`, `Recorded`, `ReplayEdit`,
`PlaceholderBindings`, `lowest_die`, `MAX_TOTAL_DICE`,
`MAX_ITERATIONS_PER_DIE`. Exact signatures follow the shared crate's where
they take no formula text.

## Browser (`--features wasm`, package `@thunderforge/dice`)

Unchanged JS signatures: `validateFormula(formula)`, `roll(formula,
bindings, seed)`, `replayRoll(formula, bindings, detail, reshaped,
rerollDie, seed)`, `lowestDie(detail, sides)`. The dialect is fixed inside.

## Lint

`clippy.toml` `disallowed-methods`: `mbr_dice::DiceFormula::parse`,
`mbr_dice::DiceFormula::parse_with`, `mbr_dice::breakdown`,
`mbr_dice::breakdown_with`, `mbr_dice::replay`, `mbr_dice::replay_with`,
`mbr_dice::rewrite_dice_terms`, `mbr_dice::rewrite_dice_terms_with`. The
wrapper alone allows them, at the one call each makes, with
`ParseOptions::THUNDERFORGE`.
