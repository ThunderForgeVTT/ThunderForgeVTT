# Tasks: One Rule, Each Character's Own Numbers (spec 122)

**Input**: spec.md, plan.md, research.md, data-model.md, contracts/graphql.md

Tests first: each test task's guard is run against today's code and seen
failing before its implementation task.

## Phase 1: Setup

- [ ] T001 Worktree ready: fast-forwarded to main, `pnpm install --frozen-lockfile`, `dist/{engine,pdf,combat,dice}` linked to the main checkout's `dist/`

## Phase 2: Foundational (blocks every story)

- [ ] T002 Invented fixture pair in `packs/systems/dnd5e/sheet/tests/fixtures/party.rs` (`barbarian_12`, `barbarian_12_twin`): our own words, measured shapes (research R10); register in `characters::all()`; generate `barbarian12.pdf`, `barbarian12-twin.pdf`; pin sha256s in `tests/fixtures.rs`
- [ ] T003 Neutral model: `ContentLink.details`, `ContentLink.attack` (skipped when absent) in `crates/thunderforge-sheet-import/src/character.rs`; `ContentChange.identity` in `src/plan.rs`
- [ ] T004 [P] Planner tests in `crates/thunderforge-sheet-import/tests/plan/` : a change's `identity` is what it is hashed by; a refine hook's rename re-resolves; merged rows join choices with "; " and details with a blank line (see them fail)
- [ ] T005 Planner: hash `identity` when present, re-resolve on a changed hash or normalised name, `merge_link` joins (makes T004 pass)

## Phase 3: User Story 3 — the reading (P2, but the fixture's reading feeds US1/US2)

- [ ] T006 [P] [US3] Reader tests in `packs/systems/dnd5e/sheet/tests/read_party.rs`: elided save modifier read with its condition and the note restored (FR-001, FR-002); "against" form (FR-003); kind-first defences with unknown types kept in the note (FR-030, FR-031); generic species traits qualified (FR-040); Weapon Mastery choices joined, choice texts and activations on `link.details`, feat description empty (FR-060 to FR-062); Rage read with no uses; reader version "3" (FR-070). See them fail.
- [ ] T007 [US3] `fields.rs`: save modifiers (elided and "against" forms), note text, defences both orders
- [ ] T008 [US3] `content.rs`: choices, choice details, species trait names; `lib.rs` VERSION "3"; adjust spec 119 tests whose expectations this spec changes (only those)

## Phase 4: User Story 1 — each character rolls its own attacks (P1)

- [ ] T009 [P] [US1] Refine tests (`packs/systems/dnd5e/server/src/sheet_import_tests.rs` or a sibling): an attack row's numbers are on the host's or its own link (`link.attack`); a spell's save DC and attack bonus and every attack's numbers are out of `identity`; two readings differing only in numbers hash the same. See them fail.
- [ ] T010 [US1] Refine: `link.attack` in `attacks()`; a spell that prints a save DC or attack bonus carries them on `link.attack` even with no attack row (FR-012); `identity` for attacks and spells in `packs/systems/dnd5e/server/src/sheet_import.rs`
- [ ] T011 [US1] Migration `crates/thunderforge-server/migrations/202612221220000000_actor_link_numbers.{up,down}.sql`
- [ ] T012 [P] [US1] Server tests `crates/thunderforge-server/src/graphql/mutations_sheet_import_party_tests.rs`: two characters in one world import the twin fixtures; Unarmed Strike resolves to one piece; after adoption, each actor's attack parts roll its own numbers; a link holding no numbers (as before this spec) is corrected by a re-import, with no new link and no new staged attack; spec 119 T092/T093 tests still pass. See them fail.
- [ ] T013 [US1] Apply writes `attack` (abilities and inventory) and `details`; snapshot and rollback keep them (`apply.rs`, `snapshot.rs`, `rollback.rs`)
- [ ] T014 [US1] Attack flow: `parts_of_pg` takes the attacker's actor and uses its link's effects (the link's ATTACK_ROLL and DAMAGE replace the entry's only when the link has an ATTACK_ROLL; other effects stay the entry's) (`combat/weapon.rs`, callers in `attack_pg.rs`, `lair.rs`, `attack_reroll.rs`, `staged_content/guard_tests.rs`)
- [ ] T015 [US1] GraphQL: `ActorAbilityEntry.details`, `.attackEffects`, `LinkAttackEffect`; `SheetContentLink.details`, `.attack`; regenerate `apps/thunderforge/schema.graphql`; `node scripts/check-graphql-contract.mjs --schema`
- [ ] T016 [P] [US1] Web test `apps/web/src/components/world/PlayDock/__tests__/characterRolls.test.ts`: a link's attack effects replace the ability's attack and damage rolls (see it fail)
- [ ] T017 [US1] Web: `types/actorAbility.ts`, `api/actorAbilities.ts`, `characterRolls.ts`; `ActorAbilitiesPanel.tsx` shows the choice and the character's own text

## Phase 5: User Story 2 — one rule is one world entry (P1)

- [ ] T018 [P] [US2] Refine tests: a feature's description with digits is compared with them masked and kept on `link.details`; without digits, unchanged identity and no details. Server test (in T012's file): the twin's *Unarmored Defense* resolves to the first's staged piece, not DIFFERS; each link keeps its own text. See them fail.
- [ ] T019 [US2] Refine: identity masking and `link.details` for numbered text (`sheet_import.rs`)
- [ ] T020 [US2] Review row: the content row's detail line says the character's own text and attack are kept (`apps/web/src/pages/world/actor/import/rows.ts` + test, `api/sheetImport.ts`)

## Phase 6: User Story 4 — Rage (P3)

- [ ] T021 [P] [US4] Refine test: a Barbarian 12 reading with Rage and no uses plans 5 uses, long rest, uncertain with the level in the reason; a printed use is kept (see it fail)
- [ ] T022 [US4] Refine: Rage uses (`sheet_import.rs`)

## Phase 7: Polish

- [ ] T023 `make sqlx-prepare`; `make lint-host`; `make lint-wasm`; wasm check of the reader
- [ ] T024 [US1] e2e `apps/web/e2e/sheet-import-party.spec.ts` (joins slice `sheet-import` by prefix): two characters brought in from the twin fixtures, the Game Master adopts Unarmed Strike, each attacks with it, and each attack's to-hit roll is its own sheet's formula
- [ ] T024a Proof, slice `sheet-import` (constitution VI), one file at a time on one shard after the browser reader is rebuilt into `dist/sheet-dnd5e`: own `sheet-import-party`, `sheet-import-attack`, `sheet-import-full-read`, `sheet-import-reimport`, `sheet-import-review`, `sheet-import-adopt`, `sheet-import-rollback`; neighbours `combat-attack`, `rolls-sheet-tab` (play dock rolls); `dndbeyond-import-assistant`, `dndbeyond-import-resync`. Results recorded here
- [ ] T025 Docs: `docs/guides/dndbeyond-import.md` (what a character keeps as its own; re-import to correct)
- [ ] T026 Local only: the four owner sheets re-read with `measure_corpus`; counts against SC-001 to SC-004 recorded here, no text
- [ ] T027 `pnpm verify`; results recorded here

## Dependencies

T002–T005 first. US3 (T006–T008) before US1/US2's server tests, which read the
fixtures through the new reader. T009–T010 before T012's planning half;
T011 before T013; T013–T014 before T012 passes. T018–T019 after T010 (same
function). T021–T022 independent after T003.
