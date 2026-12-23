---

description: "Task list for spec 128: dice from mbr-dice, ThunderForge dialect pinned"
---

# Tasks: Dice From the Shared Crate, in ThunderForge's Dialect

**Input**: Design documents from `/specs/128-mbr-dice/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/

**Tests**: requested. Tests come first; each is run red and its log kept as
`s128-red-<task>.log` in the scratchpad, then green as `s128-green-<task>.log`.
Heavy runs go through the shared lock and watchdog (quickstart.md).

## Phase 1: Setup

- [X] T001 Add `mbr-dice = { git = "https://github.com/mbround18/mbround18-shared", tag = "v0.6.1" }` (done in `crates/thunderforge-dice/Cargo.toml`, the one crate allowed to name it, as the repo's other shared crates are wired) and fetch it (`cargo fetch`), so the lockfile pins the tag's commit
- [X] T002 Recorder: add a temporary test `crates/thunderforge-dice/src/record_tests.rs` to the OLD engine that rolls a corpus (every formula literal in packs, system rules, dice/combat/server tests, plus refusal and limit cases, plus `6d6cs3cs5` and a zero pool) with seeds 1..8 through the old `parse`/`resolve`/`breakdown`, and writes `crates/thunderforge-dice/fixtures/old-engine.json` (`{formula, bindings, seed, ok:{resolution, breakdown}|err}`); run it once, commit the fixture, then delete the recorder

## Phase 2: Foundational (the wrapper; blocks every story)

- [X] T003 [P] Test: `crates/thunderforge-dice/src/parity_tests.rs` replays `fixtures/old-engine.json` through the wrapper and compares structurally (totals by value, so -0 == 0; the `6d6cs3cs5` breakdown marking as the accepted difference); red: run it once with the wrapper deliberately pinned to the default dialect and log the mismatches it finds, then pin THUNDERFORGE
- [X] T004 [P] Test: keep `crates/thunderforge-dice/src/limits_tests.rs` as on main in what it asserts (1,001 chars, depth 33, `4294967297d6`, `1d10001`, small stack), adapting only imports (the wrapper keeps `check_formula_length`; only mbr-dice dropped it)
- [X] T005 [P] Test: `crates/thunderforge-dice/src/dialect_guard_tests.rs` fails when any workspace Cargo.toml other than `crates/thunderforge-dice/Cargo.toml` names `mbr-dice`, and when a formula that differs between dialects (`6d6xcs>=5`, `1d20 + dc`, `4d6x5.5`) does not read the ThunderForge way through the wrapper
- [X] T006 Replace the engine in `crates/thunderforge-dice` with the wrapper per contracts/wrapper-api.md: delete ast/parser/eval/breakdown/replay/rewrite and their tests' engine internals; `src/lib.rs` re-exports + `DiceFormula` newtype + pinned `resolve`/`breakdown`/`replay`/`rewrite_dice_terms`/`check_formula_length`; `src/error.rs` maps `mbr_dice::FormulaError` to ours (limit messages back to `FormulaTooLong`/`NestedTooDeeply`/`DieTooLarge`); `src/wasm.rs` calls the pinned functions; Cargo.toml depends on `mbr-dice` (workspace), drops its own engine deps
- [X] T007 Add `disallowed-methods` for every `mbr_dice` formula-reading entry point to clippy.toml, with `#[allow(clippy::disallowed_methods)]` only at the wrapper's pinned calls; prove red by a scratch call outside the wrapper (`s128-red-T007.log`), then remove it
- [X] T008 Run T003–T005 green with `cargo test -p thunderforge-dice` and `--features wasm` façade tests

## Phase 3: User Story 1 - every roll reads and rolls as it did (P1)

**Goal**: all call sites compile against the wrapper and behave as before.
**Independent test**: server roll/combat/save/reroll tests and the dnd5e pack tests pass unchanged.

- [X] T009 [US1] Server (compiled unchanged: every call already went through the wrapper; only test literals gained `label`): adapt `crates/thunderforge-server/src/graphql/{mutations_roll,queries/roll,mutations_reroll,mutations_roll_check}.rs` and `src/combat/*` to the wrapper (non-Copy `DieSides`, new `label` fields in test literals: `roll_bindings_tests.rs`, `mutations_roll_check_tests.rs`, `attack_reroll_tests.rs`)
- [X] T010 [P] [US1] Combat: `crates/thunderforge-combat/src/{attack,critical,dice,wasm}.rs` (non-Copy `DieSides`, `rewrite_dice_terms` signature)
- [X] T011 [P] [US1] Pack: `packs/systems/dnd5e/server/src/roll_facets.rs` `rewrite_dice_terms` through the wrapper
- [X] T012 [P] [US1] Canvas-core `crates/thunderforge-canvas-core/src/dice_throw/{mod,readout}.rs` and engine `crates/thunderforge-engine/src/{payloads.rs,plugins/dice/probe.rs}`: handle `DieSides::Faces` (nearest solid by face count) and `Penetrate`/`Implode` steps (animate as explosions); test in `dice_throw/expand_tests.rs` that a `d{0,0,1,1,2,3}` die and a `1d6xp` chain expand and draw without panicking
- [X] T013 [US1] Run green: `make test-rust STACK=checkout` for roll, combat, save, reroll, `mutations_roll_limits`; `cargo test -p thunderforge-combat`, `-p thunderforge-system-dnd5e`, `-p thunderforge-canvas-core dice_throw`

## Phase 4: User Story 2 - stored rolls keep loading and showing (P1)

**Goal**: every stored shape loads, shows and replays unchanged.
**Independent test**: synthetic fixtures through each reader.

- [X] T014 [P] [US2] Test: `crates/thunderforge-dice/src/stored_tests.rs` loads synthetic RollResolution JSON for each shape in data-model.md (no steps, steps, Fate, Coin, dropped, success count, -0 total) and checks `natural_value`, `breakdown`, re-serialisation adds no `label`, and replay keeps the dice
- [X] T015 [P] [US2] Test: server `crates/thunderforge-server/src/graphql/types_dice_tests.rs` converts the same shapes to `GraphQLDieOutcome` with the values they had, and a `FACES`/`PENETRATE`/`IMPLODE`/label roll to the new fields (red: fields missing)
- [X] T016 [US2] Add `FACES`+`faces`, `PENETRATE`, `IMPLODE`, `label` to `crates/thunderforge-server/src/graphql/types_dice.rs` per contracts/graphql-die-outcome.md; regenerate `apps/thunderforge/schema.graphql`; widen `apps/web/src/types/roll.ts`, `apps/web/src/api/roll.ts` selection, `apps/web/src/engine/bevy/diceThrow.ts`, `packages/dice-throw/src/index.ts`, `apps/demo/src/backend/handlers/dice.ts`, `packages/encounter/src/referee.ts` types
- [X] T017 [US2] Run T014–T015 green

## Phase 5: User Story 3 - labels are shown, never run (P2)

**Goal**: labels are literal text on every surface.
**Independent test**: one escaping test per surface.

- [X] T018 [P] [US3] Test (web): `apps/web/src/components/world/PlayDock/__tests__/RollEntry.test.tsx` renders a roll whose formula and roll label hold `<img src=x onerror=…>` and asserts the literal text and no `img` element
- [X] T019 [P] [US3] Test (Discord): `crates/thunderforge-server/src/discord/post_tests.rs` posts a roll whose formula label and roll label hold `**x** _y_ ~~z~~ ||s|| \`c\` <@&1>` and asserts each is backslash-escaped while dropped dice keep `~~n~~`
- [X] T020 [P] [US3] Test (readout): `crates/thunderforge-canvas-core/src/dice_throw/readout_tests.rs` shows `1d20[STR check] + STR` with STR bound: the label keeps `STR`, non-ASCII label text reads `?`
- [X] T021 [US3] Implement the Discord markdown escape in `crates/thunderforge-server/src/discord/post_sources.rs` and the label-aware `substitute` in `readout.rs`; web needs no code if T018 is green on arrival (record that). Recorded: the label half of T018 was green on arrival (React escapes text); its red was the penetrate half, which struck a penetrated die's last face
- [X] T022 [US3] Run T018–T020 green

## Phase 6: User Story 4 - no call site can use the wrong dialect (P2)

- [X] T023 [US4] Prove the guards: run `make lint` with a scratch default-dialect call (red log), and the dependency test with a scratch `mbr-dice` dependency in another crate (red log); remove both; green logs

## Phase 7: Polish & gate

- [X] T024 Retire leftovers (checked, nothing to change: the dice and combat hashes already read Cargo.lock, which pins mbr-dice, and the crate's src; the fixtures do not reach the wasm; the Makefile lint line, the Dockerfile cook list and the system_rules comment name the wrapper crate, which keeps its name; no guide names the old engine): update `scripts/shared.mjs` dice hash inputs (fixtures dir), Makefile lint-wasm line, Dockerfile cook list if needed; update the dice crate README/docs mention (`docs/guides` if any names the old engine); `crates/thunderforge-canvas-core/src/system_rules.rs` comment
- [X] T025 Rebuild the engine dev wasm (`node scripts/build.mjs --only-wasm`) and the browser dice package
- [ ] T026 Rebase onto current local main; resolve; re-run the wrapper and server dice tests
- [ ] T027 Gate: `make lint`, `make ci`; e2e one worker with THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1: `dice-roll.spec.ts`, `pnpm e2e:combat`, `pnpm e2e:rules`, `genie-manifestation-roll.spec.ts`; stacks down without `-v`
- [ ] T028 Write the mbr-dice gap request (structured limit kind; dialect-pinned browser build) for the owner to forward

## Dependencies

T001 → T002 → T003–T005 → T006 → T007–T008 → US1 (T009–T013) → US2, US3, US4 (independent of each other) → Polish.
US2's GraphQL fields (T016) precede the web label test only in that T018 may use them.

## Parallel examples

- T003, T004, T005 (different files).
- T010, T011, T012 after T009 starts (different crates).
- T018, T019, T020.

## Implementation strategy

MVP is Phase 2 + US1: the swap with parity proved. US2–US4 harden it; the
gate proves it end to end.
