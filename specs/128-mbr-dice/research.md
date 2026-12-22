# Research: Spec 128

## R1. Wrapper or direct dependency

- **Decision**: keep `crates/thunderforge-dice` as a thin wrapper over
  `mbr-dice`. It re-exports the data types (`RollResolution`, `DieOutcome`,
  `DieSides`, `ChainStep`, `ResolutionKind`, `Breakdown`, `Addend`,
  `AddendKind`, `TermEdit`, `TermView`, `AddModifier`, `Recorded`,
  `ReplayEdit`, `PlaceholderBindings`, `lowest_die`, `MAX_TOTAL_DICE`,
  `MAX_ITERATIONS_PER_DIE`) and wraps every function that reads formula
  text: `DiceFormula::parse`, `resolve`, `breakdown`, `replay`,
  `rewrite_dice_terms`, `check_formula_length`.
- **Rationale**: one place pins the dialect; call sites keep their imports;
  the wrapper is also where error wording is kept and the browser build lives
  (the guide asks consumers to make a small cdylib crate anyway).
- **Alternatives**: depending on `mbr-dice` in every crate (32 files must
  each remember `_with(THUNDERFORGE)`; one slip is silent); renaming the
  wrapper (churn in Dockerfile, Makefile, build scripts and JS package names
  for no behavioural gain).

## R2. `DiceFormula` type

- **Decision**: the wrapper defines its own `DiceFormula` newtype around
  `mbr_dice::DiceFormula`, with `parse` (pinned) and `source`. `resolve`
  takes the wrapper type.
- **Rationale**: re-exporting `mbr_dice::DiceFormula` would expose its
  default-dialect `parse` to every caller under our own path.

## R3. Error wording

- **Decision**: the wrapper keeps ThunderForge's `FormulaError` enum (same
  ten variants, same `Display`) and converts from `mbr_dice::FormulaError`.
  The three limit refusals arrive as `ParseError` with fixed messages ("a
  formula may be at most 1000 characters long", "a formula may be at most 32
  levels deep, …", "die size must be between 1 and 10000"); they map back to
  `FormulaTooLong`, `NestedTooDeeply` and `DieTooLarge`. Any future variant
  (`non_exhaustive`) maps to `ParseError` with its own text, position 0.
- **Rationale**: FR-005; nothing users read changes; the server's limit
  tests stay as they are.
- **Risk**: matching on the shared crate's message text. The limit tests
  fail loudly if a later release rewords them. Sent upstream as a gap (a
  structured limit kind).

## R4. Keeping call sites on the dialect

- **Decision**: (a) `clippy.toml` `disallowed-methods` lists
  `mbr_dice::DiceFormula::parse`, `mbr_dice::breakdown`, `mbr_dice::replay`,
  `mbr_dice::rewrite_dice_terms` and the `mbr_dice::wasm` exports, with the
  wrapper's replacement as the reason; the wrapper allows the lint only where
  it must call through. (b) A test walks every workspace `Cargo.toml` and
  fails if any crate but the wrapper names `mbr-dice`.
- **Rationale**: (a) runs in `make lint` (host and wasm); (b) is a cheap,
  deterministic backstop if a lint path stops resolving.
- **Alternatives**: a grep script (weaker than name resolution).

## R5. Browser package

- **Decision**: the wrapper's `wasm` feature keeps its own façade
  (`validateFormula`, `roll`, `replayRoll`, `lowestDie`, same JS signatures)
  calling the pinned functions, with ThunderForge's xoshiro128** seed
  generator. The shared crate's `wasm` feature is not enabled.
- **Rationale**: JS callers (demo, landing, engine sandbox, dice-throw) need
  no change and cannot forget `"thunderforge"`; enabling the shared crate's
  exports too would collide on the same export names; the seed generator
  stays ours so a page's seed rolls the same dice.
- **Gap upstream**: a way to build the shared crate's browser exports with
  the dialect fixed, so consumers need not keep a façade.

## R6. Parity proof

- **Decision**: before the engine is removed, a recorder test in the old
  crate (at `4cfbf6f0`) writes `fixtures/old-engine.json`: for each formula
  in a corpus (every formula string in our tests, packs and system rules,
  plus limit and refusal cases) and seeds 1..8, either the resolution JSON
  and the breakdown, or the refusal text. The new wrapper's parity test
  replays the same corpus and seeds and compares structurally (f64 totals by
  value, so -0 equals 0).
- **Rationale**: FR-004 without trusting either side's claims.

## R7. New notation on our surfaces

- **Decision**: GraphQL die outcome gains `FACES` (with `faces`),
  `PENETRATE` and `IMPLODE` steps, and `label`. The board's throw shows a
  listed-faces die on the solid nearest its face count; penetrate and
  implode steps animate as explosions do. TS types widen to match.
- **Rationale**: FR-008; the dialect accepts this notation, so it can reach
  every surface.

## R8. Escaping labels

- **Web**: React text nodes escape; a test renders a roll log entry with
  markup in the formula and the label and asserts no element is created.
- **Discord**: posts gain a markdown escape for user text (formula, roll
  label, speaker); our own `~~` for dropped dice is added after escaping.
  Mentions already cannot ping (`AllowedMentions::default()`).
- **Readout**: placeholder substitution skips text inside `[...]`; the
  existing ASCII filter applies to labels.

## R9. Accepted differences

- `flip`: not a placeholder anywhere in this repository (searched packs,
  crates, apps, packages, content). No owner decision.
- Modifier numbers over 4,294,967,295: refused; no stored formula has one.
- Repeated `cs`/`cf` breakdown: marks by the first; no pack writes one.
- Pool total -0 → 0: compares equal; `Display` paths already print 0.
