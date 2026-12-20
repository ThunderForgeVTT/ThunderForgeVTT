# Tasks: One Rule, Each Character's Own Numbers (spec 122)

**Input**: spec.md, plan.md, research.md, data-model.md, contracts/graphql.md

Tests first: each test task's guard is run against today's code and seen
failing before its implementation task.

## Phase 1: Setup

- [X] T001 Worktree ready: fast-forwarded to main, `pnpm install --frozen-lockfile`, `dist/{engine,pdf,combat,dice}` linked to the main checkout's `dist/`

## Phase 2: Foundational (blocks every story)

- [X] T002 Invented fixture pair in `packs/systems/dnd5e/sheet/tests/fixtures/party.rs` (`barbarian_12`, `barbarian_12_twin`): our own words, measured shapes (research R10); register in `characters::all()`; generate `barbarian12.pdf`, `barbarian12-twin.pdf`; pin sha256s in `tests/fixtures.rs`
- [X] T003 Neutral model: `ContentLink.details`, `ContentLink.attack` (skipped when absent) in `crates/thunderforge-sheet-import/src/character.rs`; `ContentChange.identity` in `src/plan.rs`
- [X] T004 [P] Planner tests in `crates/thunderforge-sheet-import/tests/plan/` : a change's `identity` is what it is hashed by; a refine hook's rename re-resolves; merged rows join choices with "; " and details with a blank line (see them fail)
- [X] T005 Planner: hash `identity` when present, re-resolve on a changed hash or normalised name, `merge_link` joins (makes T004 pass)

## Phase 3: User Story 3 — the reading (P2, but the fixture's reading feeds US1/US2)

- [X] T006 [P] [US3] Reader tests in `packs/systems/dnd5e/sheet/tests/read_party.rs`: elided save modifier read with its condition and the note restored (FR-001, FR-002); "against" form (FR-003); kind-first defences with unknown types kept in the note (FR-030, FR-031); generic species traits qualified (FR-040); Weapon Mastery choices joined, choice texts and activations on `link.details`, feat description empty (FR-060 to FR-062); Rage read with no uses; reader version "3" (FR-070). See them fail.
- [X] T007 [US3] `fields.rs`: save modifiers (elided and "against" forms), note text, defences both orders
- [X] T008 [US3] `content.rs`: choices, choice details, species trait names; `lib.rs` VERSION "3"; adjust spec 119 tests whose expectations this spec changes (only those)

## Phase 4: User Story 1 — each character rolls its own attacks (P1)

- [X] T009 [P] [US1] Refine tests (`packs/systems/dnd5e/server/src/sheet_import_tests.rs` or a sibling): an attack row's numbers are on the host's or its own link (`link.attack`); a spell's save DC and attack bonus and every attack's numbers are out of `identity`; two readings differing only in numbers hash the same. See them fail.
- [X] T010 [US1] Refine: `link.attack` in `attacks()`; a spell that prints a save DC or attack bonus carries them on `link.attack` even with no attack row (FR-012); `identity` for attacks and spells in `packs/systems/dnd5e/server/src/sheet_import.rs`
- [X] T011 [US1] Migration `crates/thunderforge-server/migrations/202612221220000000_actor_link_numbers.{up,down}.sql`
- [X] T012 [P] [US1] Server tests `crates/thunderforge-server/src/graphql/mutations_sheet_import_party_tests.rs`: two characters in one world import the twin fixtures; Unarmed Strike resolves to one piece; after adoption, each actor's attack parts roll its own numbers; a link holding no numbers (as before this spec) is corrected by a re-import, with no new link and no new staged attack; spec 119 T092/T093 tests still pass. See them fail.
- [X] T013 [US1] Apply writes `attack` (abilities and inventory) and `details`; snapshot and rollback keep them (`apply.rs`, `snapshot.rs`, `rollback.rs`)
- [X] T014 [US1] Attack flow: `parts_of_pg` takes the attacker's actor and uses its link's effects (the link's ATTACK_ROLL and DAMAGE replace the entry's only when the link has an ATTACK_ROLL; other effects stay the entry's) (`combat/weapon.rs`, callers in `attack_pg.rs`, `lair.rs`, `attack_reroll.rs`, `staged_content/guard_tests.rs`)
- [X] T015 [US1] GraphQL: `ActorAbilityEntry.details`, `.attackEffects`, `LinkAttackEffect`; `SheetContentLink.details`, `.attack`; regenerate `apps/thunderforge/schema.graphql`; `node scripts/check-graphql-contract.mjs --schema`
- [X] T016 [P] [US1] Web test `apps/web/src/components/world/PlayDock/__tests__/characterRolls.test.ts`: a link's attack effects replace the ability's attack and damage rolls (see it fail)
- [X] T017 [US1] Web: `types/actorAbility.ts`, `api/actorAbilities.ts`, `characterRolls.ts`; `ActorAbilitiesPanel.tsx` shows the choice and the character's own text

## Phase 5: User Story 2 — one rule is one world entry (P1)

- [X] T018 [P] [US2] Refine tests: a feature's description with digits is compared with them masked and kept on `link.details`; without digits, unchanged identity and no details. Server test (in T012's file): the twin's *Unarmored Defense* resolves to the first's staged piece, not DIFFERS; each link keeps its own text. See them fail.
- [X] T019 [US2] Refine: identity masking and `link.details` for numbered text (`sheet_import.rs`)
- [X] T020 [US2] Review row: the content row's detail line says the character's own text and attack are kept (`apps/web/src/pages/world/actor/import/rows.ts` + test, `api/sheetImport.ts`)

## Phase 6: User Story 4 — Rage (P3)

- [X] T021 [P] [US4] Refine test: a Barbarian 12 reading with Rage and no uses plans 5 uses, long rest, uncertain with the level in the reason; a printed use is kept (see it fail)
- [X] T022 [US4] Refine: Rage uses (`sheet_import.rs`)

## Phase 7: Polish

- [X] T023 `make sqlx-prepare`; `make lint-host`; `make lint-wasm`; wasm check of the reader
- [X] T024 [US1] e2e `apps/web/e2e/sheet-import-party.spec.ts` (joins slice `sheet-import` by prefix): two characters brought in from the twin fixtures, the Game Master adopts Unarmed Strike, each attacks with it, and each attack's to-hit roll is its own sheet's formula. As built: the GM adopts Unarmed Strike and Unarmored Defense; each character's `actorAbilities` carries its own attack effects and text, and its sheet's abilities list shows them. The attack's own roll is proven server-side (`mutations_sheet_import_party_tests.rs`, `parts_of_pg` per actor) rather than through `makeAttack` here
- [X] T024a Proof, slice `sheet-import` (constitution VI), one file at a time on one shard after the browser reader is rebuilt into `dist/sheet-dnd5e`: own `sheet-import-party`, `sheet-import-attack`, `sheet-import-full-read`, `sheet-import-reimport`, `sheet-import-review`, `sheet-import-adopt`, `sheet-import-rollback`; neighbours `combat-attack`, `rolls-sheet-tab` (play dock rolls); `dndbeyond-import-assistant`, `dndbeyond-import-resync`. Results recorded here
- [X] T025 Docs: `docs/guides/dndbeyond-import.md` (what a character keeps as its own; re-import to correct)
- [X] T026 Local only: the four owner sheets re-read with `measure_corpus`; counts against SC-001 to SC-004 recorded here, no text
- [X] T027 `pnpm verify`; results recorded here

## Dependencies

T002–T005 first. US3 (T006–T008) before US1/US2's server tests, which read the
fixtures through the new reader. T009–T010 before T012's planning half;
T011 before T013; T013–T014 before T012 passes. T018–T019 after T010 (same
function). T021–T022 independent after T003.

## Results (2026-12-19)

- Guards seen failing before the change:
  - planner `tests/plan/identity.rs`: 3 of 4 failed (the fourth checks that a
    plan without the new fields serialises as before).
  - reader `tests/read_party.rs`: 5 of 6 failed (the sixth, that Rage is read
    with no uses, already held).
  - refine `sheet_import_party_tests.rs`: 5 of 5 failed against `main`'s
    refine.
  - web `characterRolls` (own attack) and `rows` (own attack and text): both
    failed.
- Green:
  - `cargo test -p thunderforge-sheet-import`: all pass, 41 plan tests.
  - `-p thunderforge-system-dnd5e-sheet`: all pass.
  - `-p thunderforge-system-dnd5e --lib`: 141 pass.
  - server, filtered `sheet_import staged_content combat::weapon
    combat::attack actor_abilities dndbeyond`: 157 pass. Rerun with
    `party sheet_import` after the fold test was added: 67 pass.
  - vitest `characterRolls` 10, `rows` 20.
- T023: `make sqlx-prepare` (19 queries new, 13 removed), `make lint-host`
  and `make lint-wasm` pass. The reader was rebuilt to wasm into
  `dist/sheet-dnd5e`, and `check-graphql-contract --schema` matches.
- T024a: run one file at a time on one shard; all pass:
  - sheet-import-party 1/1
  - sheet-import-attack 1/1
  - sheet-import-full-read 1/1, after its Dagger detail expectation was
    updated for FR-022 (first run failed only on that line)
  - sheet-import-reimport 1/1
  - sheet-import-review 1/1
  - sheet-import-adopt 2/2
  - sheet-import-rollback 1/1
  - combat-attack 1/1
  - rolls-sheet-tab 1/1
  - dndbeyond-import-assistant 1/1
  - dndbeyond-import-resync 1/1
- T027: `pnpm verify` passes all 22 checks.
- T026 (local only; counts and rule names, no sheet text; three of the four
  owner sheets were on hand, Birdie's was not):
  - Save modifiers read: 1 per sheet. Before, the two shortened lines read 0.
  - Defences:
    - one sheet reads a poison resistance; its two immunities, which are
      not damage types or conditions, stay in its notes;
    - another sheet's "Critical Hits" immunity stays in its notes.
  - Bare generic species traits: 0.
  - Rage: 4 and 5 uses on the two Barbarians.
  - Pieces on more than one sheet: 32.
    - Hashed as before spec 122, 5 would stage as differing.
    - Now 2 do: the feat Tough (2014 and 2024 text, really two rules) and
      the feature Ability Score Improvement (printed differently per class).
