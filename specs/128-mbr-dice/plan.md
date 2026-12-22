# Implementation Plan: Dice From the Shared Crate, in ThunderForge's Dialect

**Branch**: `128-mbr-dice` | **Date**: 2026-12-22 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/128-mbr-dice/spec.md`

## Summary

Swap ThunderForge's own dice engine for `mbr-dice` v0.6.1 read in
`ParseOptions::THUNDERFORGE`. `crates/thunderforge-dice` keeps its name but
becomes a thin wrapper: it re-exports the shared crate's data types, offers
only dialect-pinned entry points (`DiceFormula::parse` and friends are not
re-exported as callable defaults), maps the shared crate's errors back to
ThunderForge's own error type and wording, and builds the browser package
with the dialect fixed in Rust. A clippy `disallowed-methods` rule and a
dependency test keep every call site on the dialect. Before the old engine
is deleted, a recorder captures its results for a corpus of formulas and
seeds; the wrapper must reproduce them.

## Technical Context

**Language/Version**: Rust 2024 (workspace toolchain), TypeScript 5 (web, demo, landing, packages)

**Primary Dependencies**: `mbr-dice` (git tag v0.6.1, `github.com/mbround18/mbround18-shared`); `rand_core` 0.10; `wasm-bindgen` for the browser build

**Storage**: PostgreSQL `world_roll_records.detail` (RollResolution JSON) and stored formulas; read unchanged, no migration

**Testing**: `cargo test` via `make test-rust STACK=checkout`; vitest (web, dice-throw); Playwright slices `pnpm e2e:combat`, `pnpm e2e:rules`, `genie-manifestation-roll.spec.ts`

**Target Platform**: Linux server; wasm32 (engine, combat, browser dice)

**Project Type**: Web service + wasm engine + web apps (existing monorepo)

**Performance Goals**: Parity with today; parsing stays bounded by the same limits

**Constraints**: Same dice for the same seed; same refusal wording; no data migration; never the default dialect

**Scale/Scope**: ~32 Rust files across server, combat, canvas-core, engine and the dnd5e pack; the browser dice package's 4 JS consumers; GraphQL die outcome gains 3 additive fields/values

## Constitution Check

- **I. ECS owns simulation, React owns chrome**: unchanged; the readout and
  throw stay in canvas-core and the engine.
- **III. Server authoritative**: rolls stay on the server; the browser dice
  remain previews/demo only.
- **IV. Real ADRs before divergent implementation**: replacing an established
  dependency with a shared crate. Owner approved (2026-12-22); the plan and
  research here record the decision. No new ADR beyond this spec: the shared
  crate policy (CLAUDE.md "Shared crates first") already governs it.
- **V. Verify before claiming done**: each task runs its test red first, log
  kept (`s128-*` in the scratchpad), then green.
- **VI. Every feature is proven by its own slice**: no new slice. The existing
  `combat` slice owns `crates/thunderforge-dice/**` and `dice-roll.spec.ts`
  (`pnpm e2e:combat`). Neighbours crossing the seam: `pnpm e2e:rules` (saves
  and conditions roll through the dice) and the Genie slice's
  `genie-manifestation-roll.spec.ts` (exploding dice). No standalone half.
  Not cross-cutting except the additive GraphQL fields, which the schema
  contract check covers.
- **VIII. Assistants and the app do the same things**: the MCP `rollDice`
  tool goes through the same resolver; nothing to add.

Gate: passes. No violations.

## Project Structure

### Documentation (this feature)

```text
specs/128-mbr-dice/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── wrapper-api.md
│   └── graphql-die-outcome.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
Cargo.toml                                  # workspace dep mbr-dice (tag v0.6.1)
clippy.toml                                 # disallowed-methods: default-dialect entry points
crates/thunderforge-dice/
├── Cargo.toml                              # mbr-dice, no own engine
├── fixtures/old-engine.json                # recorded by the old engine at 4cfbf6f0
└── src/
    ├── lib.rs                              # re-exports + pinned entry points
    ├── error.rs                            # ThunderForge FormulaError, mapped from mbr-dice
    ├── wasm.rs                             # browser façade, dialect fixed
    ├── limits_tests.rs                     # the tests on main, unchanged in what they assert
    ├── parity_tests.rs                     # corpus vs old-engine fixture
    ├── stored_tests.rs                     # synthetic stored-record shapes
    └── dialect_guard_tests.rs              # only this crate depends on mbr-dice
crates/thunderforge-server/src/graphql/{mutations_roll,queries/roll,types_dice,mutations_reroll}.rs
crates/thunderforge-server/src/discord/post_sources.rs   # markdown escape of user text
crates/thunderforge-combat/src/{attack,critical,dice,wasm}.rs
crates/thunderforge-canvas-core/src/dice_throw/{mod,readout}.rs
crates/thunderforge-engine/src/plugins/dice/probe.rs, src/payloads.rs
packs/systems/dnd5e/server/src/roll_facets.rs
apps/thunderforge/schema.graphql            # additive die outcome fields
apps/web/src/types/roll.ts, components/world/PlayDock/RollEntry.tsx (+ tests)
packages/dice-throw/src/index.ts, apps/demo/src/backend/handlers/dice.ts (types only)
```

**Structure Decision**: keep the crate name `thunderforge-dice` for the
wrapper so 32 Rust files, the Dockerfile, the Makefile, `scripts/shared.mjs`
and the `@thunderforge/dice` package keep their names; the engine inside it
is removed (FR-009).

**Slice**: extends the existing `combat` slice; `scripts/e2e/slices.json`
already lists `crates/thunderforge-dice/**`. No `package.json` script change.

## Complexity Tracking

None.
