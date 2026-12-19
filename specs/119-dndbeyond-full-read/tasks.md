---

description: "Task list for spec 119, the whole D&D Beyond sheet read in"
---

# Tasks: The Whole D&D Beyond Sheet, Read In

**Input**: Design documents from `/specs/119-dndbeyond-full-read/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/reading-v2.md, contracts/graphql.md, contracts/character-data-source.md, quickstart.md

**Tests**: TDD was asked for. In each story the tests come first, against the
generated fixture `wizard11-cleric1.pdf` (an invented character on the pilot's
layout), and must fail before the code that passes them. The owner's PDF is
never a committed fixture; it is checked locally only (T082).

**Heavy runs**: no cargo build, test, clippy or e2e until the owner says
"heavy ok"; then one at a time under the watchdog (quickstart.md).

**Organization**: by user story, in priority order. Reader paths are under
`packs/systems/dnd5e/sheet/`, server paths under `crates/thunderforge-server/`,
web paths under `apps/web/`.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Add `packs/systems/dnd5e/sheet/src/text.rs` (declared in `src/lib.rs`) with empty, documented signatures: `collapse_spaces`, `ends_a_sentence`, `casting_time_words`, `split_save_hit`, so the tests below compile and fail on behaviour, not on missing names

---

## Phase 2: Foundational (blocking every story)

- [x] T002 Extend the neutral reading in `crates/thunderforge-sheet-import/src/character.rs` per data-model.md: `Identity.advancement: Field<String>`, `ContentLink.choice: Option<String>`, `SaveModifier { mode, amount, ability, condition }`, `Proficiencies.save_modifiers: Field<Vec<SaveModifier>>`; all `#[serde(default)]`, still `deny_unknown_fields`
- [x] T003 Extend the fixture generator `packs/systems/dnd5e/sheet/tests/fixtures/gen.rs` so a `Character` can print a blank current hit point box and more than 26 equipment rows (whatever the pilot layout needs that the generator cannot print yet), then write `wizard11_cleric1()` in `packs/systems/dnd5e/sheet/tests/fixtures/wizard11.rs` (characters.rs is at the file-length limit): invented names and our own words, with every shape in contracts/reading-v2.md (two class sections with a subclass choice and a `| Choice •` line, the four use-line forms and a non-numeric count, a level-prefixed feature, a sentence split across two features columns, ritual and concentration spells, `CON 17 / +9`, `WIS 12`, `+4`, `--`, every casting time code, "O" in every prepared cell, two identical rows, a row of 10 at a total weight, two rows of one name with different weights, a double-spaced name, an attuned row that is also an equipment row, "(Milestone)", a saving throw modifier sentence, a personality box ending mid-sentence); add it to `all()`
- [x] T004 Pin the new fixture in `packs/systems/dnd5e/sheet/tests/fixtures.rs` and write `packs/systems/dnd5e/sheet/tests/fixtures/wizard11-cleric1.pdf` (`THUNDERFORGE_WRITE_FIXTURES=1 cargo test -p thunderforge-system-dnd5e-sheet --test fixtures`, heavy)
- [x] T005 Bump `VERSION` to `"2"` in `packs/systems/dnd5e/sheet/src/lib.rs`, and update any test that pins the reader version (`grep -rn '"ddb-pdf"' packs crates apps/web/src`)

**Checkpoint**: the fixture exists and reads as today; every story's tests can be written against it.

---

## Phase 3: User Story 1 - Features arrive with their choices, uses and sources (P1) 🎯 MVP

**Goal**: subclass and feature choices, every use-line form, level prefixes, joined columns, collapsed names, sources pinned. Covers FR-001 to FR-007, FR-050.

**Independent Test**: `cargo test -p thunderforge-system-dnd5e-sheet --test read wizard11` passes; spec 048's fixtures still pass.

### Tests (write first, must fail)

- [x] T010 [P] [US1] In `packs/systems/dnd5e/sheet/tests/read_full.rs`, add `wizard11_subclass_and_choices`: Wizard's subclass is the choice text, the Cleric's *Divine Order* has `link.choice` "Protector" and no activation, a "<Class> Subclass" feature with no choice line leaves the subclass unread (fighter_5 unchanged)
- [x] T011 [P] [US1] In `tests/read_full.rs`, add `wizard11_use_lines`: the four forms of contracts/reading-v2.md give uses, recharge and activation; the non-numeric count keeps activation text and no uses
- [x] T012 [P] [US1] In `tests/read_full.rs`, add `wizard11_names_sources_and_columns`: "8: Ability Score Improvement" reads without its prefix, a double-spaced name is collapsed, a sentence split across columns is one paragraph, and every feature, feat and species trait keeps `fields.source`
- [x] T013 [P] [US1] In `src/text.rs` unit tests: `collapse_spaces`, `ends_a_sentence` (`. ! ? … " ” ' ’ ) ]`)

### Implementation

- [x] T014 [US1] Implement `collapse_spaces` and `ends_a_sentence` in `packs/systems/dnd5e/sheet/src/text.rs`
- [x] T015 [US1] Rewrite the `|` line handling in `packs/systems/dnd5e/sheet/src/content.rs` (`usage`): optional `Label :` prefix, use count, activation words, otherwise a choice (trailing "•" dropped); a label other than the feature's name prefixes the activation (research R3)
- [x] T016 [US1] In `content.rs` `features`: strip a `<n>: ` name prefix, collapse spaces in names, join a column that ends mid-sentence to the next column's first line with a space
- [x] T017 [US1] In `packs/systems/dnd5e/sheet/src/lib.rs` (after `read_content`), set each class's `subclass` from the choice of the "<Class> Subclass" feature granted by that class, with the choice line's source
- [x] T018 [US1] Map `ContentLink.choice` through the server: migration `crates/thunderforge-server/migrations/202612211000000000_actor_ability_choice.{up,down}.sql` (`choice varchar(200)` on `world_actor_abilities`), write it in `src/sheet_import/apply.rs` `write_ability_link`, keep it in `src/sheet_import/snapshot.rs` `AbilityLink` and restore it in `src/sheet_import/rollback.rs`, expose `choice` on the actor ability type in `src/graphql/mutations_actor_abilities.rs`
- [x] T019 [US1] In `crates/thunderforge-server/src/graphql/mutations_sheet_import_full_read_tests.rs`: a feature with a choice is linked with it, and a rollback restores the previous choice (heavy, after `make sqlx-prepare`)

**Checkpoint**: US1's reader tests pass; spec 048's `read.rs` tests pass unchanged.

---

## Phase 4: User Story 2 - Spells say what they are, and nothing they do not (P1)

**Goal**: ritual, concentration, split save/attack, worded casting time, honest prepared. Covers FR-010 to FR-015.

**Independent Test**: `cargo test -p thunderforge-system-dnd5e-sheet --test read wizard11_spells` and `cleric_prepared` pass.

### Tests (write first, must fail)

- [x] T020 [P] [US2] In `tests/read_full.rs`, add `wizard11_spells`: "[R]" names become clean names with `fields.ritual`, concentration durations set `fields.concentration`, `CON 17 / +9` splits, every casting time code reads in words, and with "O" in every cell no spell has `link.prepared`; `cleric_prepared_marks_domain_spells_and_slots_to_four` (P/O mixed) still reads "O" as `Some(false)`
- [x] T021 [P] [US2] In `src/text.rs` unit tests: `casting_time_words` and `split_save_hit` per contracts/reading-v2.md
- [x] T022 [P] [US2] In `crates/thunderforge-server/src/graphql/mutations_sheet_import_full_read_tests.rs`: on a re-import, a spell planned with `prepared: None` keeps the link's prepared value (heavy)

### Implementation

- [x] T023 [US2] Implement `casting_time_words` and `split_save_hit` in `src/text.rs`
- [x] T024 [US2] In `content.rs` `spells`: strip "[R]" into `ritual`, set `concentration`, write `casting_time` in words, add `save_ability`/`save_dc`/`attack_bonus` beside `save_hit`, and apply the sheet-level prepared rule (any "P" on the sheet → "O" is false; none → "O" is unsaid)
- [x] T025 [US2] In `crates/thunderforge-server/src/sheet_import/apply.rs` `write_ability_link` update: `prepared = COALESCE($5, prepared)`; run `make sqlx-prepare` (heavy)

---

## Phase 5: User Story 3 - The inventory matches the sheet (P1)

**Goal**: one entry per item, summed quantities, per-item weight, attunement, equipped kept. Covers FR-020 to FR-024.

**Independent Test**: `cargo test -p thunderforge-system-dnd5e-sheet --test read wizard11_items` and `-p thunderforge-sheet-import merge` pass.

### Tests (write first, must fail)

- [x] T030 [P] [US3] In `tests/read_full.rs`, add `wizard11_items`: two identical rows are one item of quantity 2; the row of 10 weighs 1.0 each; "--" is no weight; two rows of one name with different weights are one item with an uncertain name naming both weights; the attuned row is the same entry, attuned; `equipped` is `None`; update `fighter_5`'s equipment expectations for per-item weight (Crossbow Bolts 20 at 1.5 lb. → 0.075, Rations 10 at 20 lb. → 2.0)
- [x] T031 [P] [US3] In `crates/thunderforge-sheet-import/src/plan.rs` tests (or its `_tests.rs`): two `item` contents of one name plan as one change with quantities added; two spells keep today's merge
- [x] T032 [P] [US3] In `crates/thunderforge-server/src/graphql/mutations_sheet_import_full_read_tests.rs`: on a re-import, an item planned with `equipped: None` keeps the inventory's equipped value (heavy)

### Implementation

- [x] T033 [US3] In `content.rs` `equipment`: collapse names, merge rows by normalised name with summed quantity, divide row weight by quantity (three decimals), and mark disagreeing weights uncertain
- [x] T034 [US3] In `crates/thunderforge-sheet-import/src/plan.rs` `merge_link`: add item quantities; take `kind` into account (pass it in)
- [x] T035 [US3] In `crates/thunderforge-server/src/sheet_import/apply.rs` `write_item_link` update: `equipped = COALESCE($new, equipped)` with `link.equipped` passed as `Option<bool>`; run `make sqlx-prepare` (heavy)

---

## Phase 6: User Story 4 - The character's state is recorded honestly (P2)

**Goal**: milestone, full hit points on a first import, saving throw modifiers as data and on the sheet, cut-off text flagged. Covers FR-030 to FR-033, FR-040.

**Independent Test**: `cargo test -p thunderforge-system-dnd5e-sheet --test read wizard11_state`, `-p thunderforge-system-dnd5e --lib sheet_import`, and the 5e sheet's vitest pass.

### Tests (write first, must fail)

- [x] T040 [P] [US4] In `tests/read_full.rs`, add `wizard11_state`: "(Milestone)" gives `advancement "milestone"` and an unread `xp`; a numeric XP sheet (fighter_5) gives `advancement "xp"`; current HP is unread; the saving throw sentence gives one modifier and stays in the notes; cleric_7's "Advantage on saves against poison" gives no modifier; the personality box is uncertain with FR-040's reason, and a box ending in "." is read
- [x] T041 [P] [US4] In `packs/systems/dnd5e/server/src/sheet_import_tests.rs`: a first import with max HP 75 and current unread plans current 75 as uncertain with the "Assumed full" reason; a re-import does not; save modifiers' abilities become the pack's names; `identity.advancement` lands in `trait_data.advancement`
- [x] T042 [P] [US4] In `apps/web/src/pages/world/actor/__tests__/dnd5eSaveModifiers.test.tsx` (where the 5e sheet's vitest lives): saving throw modifiers render as one plain line each under the saves ("Advantage on Constitution saves to maintain Concentration")

### Implementation

- [x] T043 [US4] In `packs/systems/dnd5e/sheet/src/fields.rs`: `advancement` and unread `xp` for milestone; parse `SaveModifiers` into `proficiencies.save_modifiers` (FR-032 forms) while keeping the note; flag FR-040's boxes with `ends_a_sentence`, and the last filled `FeaturesTraits` column through the last feature's description in `content.rs`
- [x] T044 [US4] In `packs/systems/dnd5e/system.json`: `trait_data.advancement` (enum `xp`, `milestone`, label "Levelling"), `proficiency_data.saving_throw_modifiers` (array of `{mode, ability, amount, condition}`), and `sheetImport.fields` entries `identity.advancement` → `trait_data.advancement`, `proficiencies.save_modifiers` → `proficiency_data.saving_throw_modifiers`; check the pack validators accept the new fields (`packs/systems/dnd5e/server/src/validators*.rs`)
- [x] T045 [US4] In `packs/systems/dnd5e/server/src/sheet_import.rs` `refine`: `current_hp` on a first import, and the save modifiers' ability renaming
- [x] T046 [US4] In `packs/systems/dnd5e/web/src/sheet/AbilitiesSection.tsx`: the modifiers line, in plain words, read-only

---

## Phase 7: User Story 6 - An assistant can read the plan it is asked to accept (P2)

**Goal**: `dndBeyondImportPlan`, content details in the plan, the review's detail line. Covers FR-051, FR-060 to FR-062.

**Independent Test**: server tests for the query, reach and leak; `dndbeyond-import-assistant.spec.ts` on one shard.

### Tests (write first, must fail)

- [x] T050 [P] [US6] In `crates/thunderforge-server/src/dndbeyond/graphql_tests.rs`: the plan of a ready job equals `sheetImportPreview` for its reading (same `planHash`), with and without corrections; another user's job is `NOT_FOUND`; a job not ready is `NOT_READY` (heavy)
- [x] T051 [P] [US6] In `crates/thunderforge-server/src/mcp/reach_tests.rs` (`dndBeyondImportPlan`'s `jobId` is a D&D Beyond job) and `src/dndbeyond/graphql_tests.rs` (a player's assistant reads only its own claimed character's plan; FR-061a is enforced there, not in `player_leak_tests.rs`) (heavy)
- [x] T052 [P] [US6] In `apps/web/src/pages/world/actor/import/__tests__/rows.test.tsx`: a content row's detail line ("×2, 1 lb. each", "2 / long rest · 1 Reaction", "Choice: Protector", "Ritual · Concentration")

### Implementation

- [x] T053 [US6] Add `SheetContentLink` and `link`/`fields` to `GraphQLSheetContentChange` in `crates/thunderforge-server/src/graphql/mutations_sheet_import.rs`
- [x] T054 [US6] Add `dnd_beyond_import_plan` to `DndBeyondQuery` in `crates/thunderforge-server/src/dndbeyond/graphql.rs`, tagged `characters:write`, through `sheet_import::preview` with the job's reading; change `dnd_beyond_import_review`'s and `DndBeyondImportReview`'s descriptions to name it
- [x] T055 [US6] Add `("dndBeyondImportPlan", "jobId", IdKind::DndBeyondJob)` to `crates/thunderforge-server/src/mcp/reach.rs`; set the tool count to 168 in `apps/thunderforge/src/mcp_mount.rs` and wherever `assistants-guard.spec.ts` counts; regenerate `apps/thunderforge/schema.graphql` (`node scripts/check-graphql-contract.mjs --schema --fix`)
- [x] T056 [US6] Fetch `link` and `fields` in `apps/web/src/api/sheetImport.ts`, add `contentDetails()` to `apps/web/src/pages/world/actor/import/rows.ts`, render it in `ContentRow.tsx`
- [x] T057 [US6] In `apps/web/e2e/dndbeyond-import-assistant.spec.ts`: the assistant reads the plan, accepts with its `planHash`, and another player's assistant is refused

---

## Phase 8: User Story 5 - Character data first, PDF fallback (P3) ⛔ OUT OF SCOPE

Owner decision, 2026-12-18: PDF reader only. These tasks are out of scope
unless D&D Beyond grants permission, and are kept as the record of the
design (research R1, R2; contracts/character-data-source.md). They are not
built, and nothing below is a pending task. FR-070 to FR-075 are out of scope with them.

- [-] T070 [US5] OUT OF SCOPE: declare `feature.dndbeyond_character_data` (off, its own Features card naming D&D Beyond's terms) in `crates/thunderforge-server/src/settings/{registry/declarations.rs,features.rs,feature_cards.rs}` and `apps/web/src/api/featureFlags.ts`
- [-] T071 [US5] OUT OF SCOPE: tests first in `crates/thunderforge-server/src/dndbeyond/fetch_tests.rs` for the second allow-listed URL shape (contracts/character-data-source.md), no credential sent, every failure kind
- [-] T072 [US5] OUT OF SCOPE: `ddb-json` reader (new crate module beside `ddb-pdf`), tested against invented JSON fixtures only
- [-] T073 [US5] OUT OF SCOPE: in `crates/thunderforge-server/src/dndbeyond/worker.rs`, try the data source, fall back to the PDF once, record the source and reason on the job; telemetry counter `dndbeyond.import.source` in `src/dndbeyond/telemetry.rs`
- [-] T074 [US5] OUT OF SCOPE: stand-in routes in `scripts/dndbeyond-stub.mjs`, `apps/web/e2e/dndbeyond-import-data-source.spec.ts`, and the review's source line

---

## Phase 9: Polish and proof

- [x] T080 Write `apps/web/e2e/sheet-import-full-read.spec.ts`: upload `wizard11-cleric1.pdf` onto a new character, check the review's subclass, choice, uses, ritual, quantities, milestone and the "Assumed full" and "may have cut this off" rows, accept, and check the 5e sheet's subclass, levelling and saving throw modifier line
- [x] T081 Update `docs/guides/bringing-a-character-in.md` and `docs/guides/dndbeyond-import.md` (what is read, what the PDF never says: prepared spells on most exports, equipped items, uncut text), and `specs/048-bringing-a-character-in/contracts/sheet-mapping-5e.md` for the two new fields
- [x] T082 Locally only: run `measure_corpus` on the owner's pilot PDF with reader v2, and compare it field by field with the v1 reading already in the scratchpad (`reading.json`): every difference must be one this spec makes on purpose (SC-002). Record in research.md, as counts and never as text, that SC-001 and SC-002 hold
- [x] T083 Checks: `cargo check --target wasm32-unknown-unknown -p thunderforge-system-dnd5e-sheet --features wasm`; `cargo clippy` on the touched crates (host and wasm, `make lint` targets); `tsc` and eslint for `apps/web` and `packs/systems/dnd5e/web`
  - Results, 2026-12-18: the wasm clippy of the sheet reader, `make lint-host` and `make lint-wasm` are clean; `apps/web` `tsc` (which type-checks the 5e pack's `src` through its `@thunderforge/host` alias) and `eslint` are clean. The pack's own `type-check` and `lint` scripts do not run on their own (no `@thunderforge/host` alias, no ESLint config) and `pnpm verify` does not use them; the pack files this spec changed lint clean under `apps/web`'s config, which reports only 2 unused variables at `ActorSheet.tsx:255`, from 2026-10.
- [x] T084 Proof, one file at a time: `sheet-import-full-read.spec.ts`, `sheet-import-review.spec.ts`, `sheet-import-reimport.spec.ts`, `sheet-import-rollback.spec.ts`, `dndbeyond-import-assistant.spec.ts`, `assistants-guard.spec.ts`; then `pnpm verify`. Record the results here. Slices touched: `sheet-import` (standalone half: `pnpm -F @thunderforge/dnd5e test:sheet-reader`), `dndbeyond-import`, `assistants`
  - Results, 2026-12-18, one file at a time (`e2e-parallel.mjs --shards=1`): `sheet-import-full-read` 1 passed (after one fix: every class row shares the `classes` path, so the test picks the subclass row by its label), `sheet-import-review` 1 passed, `sheet-import-reimport` 1 passed, `sheet-import-rollback` 1 passed, `dndbeyond-import-assistant` 1 passed, `assistants-guard` 1 passed. `pnpm verify`: all 22 checks passed. `pnpm -F @thunderforge/dnd5e test:sheet-reader`: 5 cargo and 13 Playwright tests passed.
  - Rust: `thunderforge-system-dnd5e-sheet` (39), `thunderforge-sheet-import` (50), `thunderforge-system-dnd5e --lib` (130), server `--lib` filtered to sheet_import, dndbeyond, mcp::reach, actor_abilities (111) and to mcp::, mcp_surface, sheet_import_preview (121), `thunderforge` bin `mcp_mount` (2, 168 tools): all passed. `make sqlx-prepare`, `check-graphql-contract.mjs --schema`, `make lint-host`, `make lint-wasm` and the wasm clippy of the sheet reader: clean.
  - Not run: the `dndbeyond-import` and `assistants` slices beyond the files above, the full e2e suite, and `make ci` (the coordinator runs it).

---

## Phase 10: Pilot follow-up

Three defects from the first real pilot (2026-12-19), each fixed test first.

- [x] T085 [US6] The assistant's plan shows each content row's `link`. The plan tool's default selection took leaves one level down only, so `content { kind name .. }` came back without `link` (two levels down) and an assistant could not show quantities, uses or choices before accepting. An opt-in field directive `@mcpExpand` (`crates/thunderforge-mcp/src/directive.rs`, beside `@mcpBody`) marks an object field that a one-level-down selection takes with its own leaves, and nothing deeper (`src/selection.rs`); it sits on `SheetContentChange.link` (`crates/thunderforge-server/src/graphql/mutations_sheet_import.rs`). The SDL gains only the directive; the tool count stays 168
  - Proof: `selection_tests.rs` `an_expanded_field_one_level_down_brings_its_leaves`, `an_expanded_field_is_judged_where_it_sits`, `without_the_directive_the_selection_is_unchanged`; `mcp_surface_tests.rs` `the_dnd_beyond_plan_answers_each_content_row_s_link` and `mcp_expand_changes_no_other_tool_s_selection` (with the directive stripped from the server's SDL, only `dndBeyondImportPlan` selects differently); `dndbeyond-import-assistant.spec.ts` checks every row carries `link` and one has a quantity above 1
- [x] T086 [US4] Spent hit dice are an assumption, as current hit points are (FR-031). The sheet records no spent hit dice, yet a first import planned `resource_data.hit_dice_used` and `hit_dice_pools[].used` as a firm read 0. Now a die the table does not hold is planned as none used, uncertain, with "Assumed none used: the sheet doesn't record spent hit dice." (`ASSUMED_NONE_USED` in `packs/systems/dnd5e/server/src/sheet_import.rs`); the folded `resource_data.hit_dice` string stays as sure as the sheet; a die the table holds keeps its used count (play state, as before)
  - Proof: `sheet_import_tests.rs` `a_first_import_assumes_no_hit_dice_used` and `a_reimport_assumes_nothing_about_used_hit_dice`; `sheet-import-full-read.spec.ts` checks the hit dice row is uncertain with that reason
- [x] T087 [US2] A ritual's casting time is the spell's own. D&D Beyond folds the ritual's ten minutes into some rituals' cells ("11m", "1A + 10m", "1h + 10m") and not others ("1A", "1m") on the same sheet, and the reader wrote them out as printed. `ritual_casting_time` (`packs/systems/dnd5e/sheet/src/text.rs`) drops a trailing "+ 10m" and takes ten from a minute count over ten, for `[R]` spells only (`content.rs`); the ritual stays `ritual: true`. The fixture's Find Familiar now prints the folded "1h + 10m" (beside Alarm "11m", Detect Magic "1A + 10m", Identify "1m"), and `wizard11-cleric1.pdf` is re-pinned. Checked locally on the pilot's sheet: all nine rituals read their plain casting times
  - Proof: `text.rs` `ritual_casting_times_drop_the_ritual_s_ten_minutes`; `read_full.rs` `wizard11_spells` (folded and plain rituals read as the spell's own time, the non-ritual "1h + 10m" as printed)
- [x] T088 Proof for T085 to T087, one step at a time under the watchdog
  - Results, 2026-12-19: `thunderforge-mcp` 58, `thunderforge-system-dnd5e-sheet` 40, `thunderforge-sheet-import` 50, `thunderforge-system-dnd5e --lib` 132, server `--lib` filtered to sheet_import, dndbeyond, mcp::, graphql::mcp_surface 208, `thunderforge` bin `mcp_mount` 2 (168 tools): all passed. `check-graphql-contract.mjs --schema` (after `--fix` added the directive to `apps/thunderforge/schema.graphql`), `make lint-host`, `make lint-wasm`, `apps/web` `tsc` and `eslint` on the two specs: clean. e2e, one file at a time on one shard: `sheet-import-full-read` 1 passed, `dndbeyond-import-assistant` 1 passed. `pnpm verify`: all 22 checks passed.
  - Not run: the rest of the `sheet-import`, `dndbeyond-import` and `assistants` slices, the full e2e suite, and `make ci` (the coordinator runs it).

## Phase 11: Pilot follow-up 2

Two more defects from the pilot (2026-12-19), each fixed test first.

- [x] T089 [US4] Imported proficiencies are lists of ids. The refine hook wrote `proficiency_data.skill_proficiencies` and `saving_throw_proficiencies` as objects of booleans, while the sheet editor, the stat blocks and the rules (`rules.rs` `is_proficient`) read lists of ids, and `declared_values.rs` skips objects: an imported Wizard 11 / Cleric 1 derived an Intelligence save of +5, not +9. `skills` and `saves` in `packs/systems/dnd5e/server/src/sheet_import.rs` now plan sorted lists of the ids held (expertise stays its own list); a mark the reader could not tell keeps what the actor holds, read from a list or from the object an earlier import wrote; the same ids the actor holds as a list, in any order, are identical rather than a change; an actor holding the object form is planned the list, shown as a change. The manifest schema (`system.json`) declares both fields as arrays of ids. `validate_proficiency_set` already took both shapes and still does, so stored objects keep validating. Decided: no leniency in `rules.rs` for the object form: the rules read `DeclaredValues`, and `declared_values.rs` drops objects before any rule sees them (its general rule stays), so reading the object would mean changing that rule; a re-import repairs an actor, which the owner will do
  - Proof (each written first and seen failing against the old hook): `sheet_import_tests.rs` `a_fighter_lands_on_every_target_in_the_table`, `expertise_is_its_own_list_and_half_proficiency_is_a_note`, `a_smudged_mark_is_uncertain_and_nothing_is_invented`, `a_smudged_mark_keeps_what_the_actor_holds_in_either_shape`, `a_reimport_over_the_object_form_plans_the_list`, `a_reimport_holding_the_same_ids_in_another_order_is_identical`, `an_imported_actor_derives_its_saves_and_skills_with_proficiency` (every printed save, skill and passive Perception of three fixtures equals the rules' number); server `mutations_sheet_import_full_read_tests.rs` `an_imported_character_derives_with_its_proficiencies` (through `declared_values_for_actor` on what an apply stored: INT save +9, Arcana +9, History +13); `sheet-import-full-read.spec.ts` (the sheet shows +9, +9, +13) and `sheet-import-player.spec.ts` (stored proficiencies are lists)
- [x] T090 [US6] Assistants read staged content. After an import every content link is to a staged piece (spec 048 FR-030a), so an assistant's `actorAbilities` and `actorInventory` read an imported character as empty. `actorStagedLinks` and `stagedContent` are now `world:read` tools (out of `NOT_EXPOSED` in `mcp_surface_tables.rs`); `stagedContent`'s `playerId` is `IdKind::AccountScoped` for that tool alone (`reach.rs`): it filters the queue of the world `worldId` reaches. A player's assistant reads what the player may: `actorStagedLinks` keeps `require_sees_actor` (a hidden NPC is refused), and `decide::list` keeps a Player to their own pieces. A Game Master's assistant connected as their character reads as that character's player: `decide::list` now treats a read inside `reading_as` as a Player's, and keeps only pieces linked to that character. Adopt, adopt-all, decline and revisit stay app-only. Tools: 168 → 170
  - Proof (each written first and seen failing): `player_leak_tests.rs` (a Game Master's piece staged onto the hidden goblin joins the secrets; `playerId` candidates added) `a_players_assistant_reads_nothing_hidden`, `a_game_masters_assistant_as_their_character_reads_as_a_player`, `a_game_masters_own_assistant_sees_them`, and `a_players_assistant_reads_what_the_player_brought`; `reach_tests.rs` `a_staged_content_player_id_reaches_no_world`; `mcp_surface_tests.rs` `every_root_field_is_a_tool_or_says_why_not_exactly_once`; `mcp_mount.rs` `the_merged_schema_makes_the_read_tools` (170, the two reads present, the four decisions absent)
- [x] T091 Proof for T089 and T090, one step at a time under the watchdog
  - Results, 2026-12-19: `thunderforge-system-dnd5e --lib` 136, `thunderforge-sheet-import` 50, `thunderforge-system-dnd5e-sheet` 40, server `--lib` filtered to sheet_import, dndbeyond, mcp::, graphql::mcp_surface, staged, declared_values 254, `thunderforge` bin `mcp_mount` 2 (170 tools): all passed. `make sqlx-prepare` (3 new queries, all in tests), `check-graphql-contract.mjs --schema` (after `--fix`), `make lint-host`, `make lint-wasm`, `apps/web` `tsc` and `eslint` on the two changed specs: clean. e2e, one file at a time on one shard: `sheet-import-full-read` 1, `sheet-import-review` 1, `sheet-import-reimport` 1, `dndbeyond-import-assistant` 1, `assistants-guard` 1, `sheet-import-adopt` 2, `sheet-import-unadopted` 3, `sheet-import-player` 1: all passed. `pnpm verify`: all 22 checks passed.
  - Not run: the rest of the `sheet-import`, `dndbeyond-import` and `assistants` slices, the full e2e suite, and `make ci` (the coordinator runs it).

## Phase 12: Pilot follow-up 3

One more defect from the pilot (2026-12-19): a re-import of a real D&D Beyond sheet dropped every attack-kind ability. Fixed test first.

- [x] T092 [US5] A re-import keeps an attack's link. An attack with nothing to ride on is retargeted by the refine hook to the `feature` vocabulary, so it is staged with kind `feature`, and `snapshot.rs` reads its link back as kind `feature`. The planner matched existing links by kind and normalised name only, so the same staged piece came back twice: the sheet's `attack` row (`STAGED_EXISTING(S)`, not linked) and the link as a `feature` row (`STAGED_EXISTING(S)`, removed). `write_links` upserted the attack's link, then the removal's `DELETE ... WHERE ability_id = S OR staged_id = S` deleted it. Now `match_links_by_piece` (`crates/thunderforge-sheet-import/src/plan.rs`, re-imports only, after the refine hook) takes a link leaving and a row on the sheet that resolve to the same piece (world, staged or differs-from id, items and abilities apart) as one: the row is `linked`, and no row is removed. Kind and name matching stays for the rest; a first import's plan, and its hash, are unchanged. Apply (`crates/thunderforge-server/src/sheet_import/apply.rs`), as defence in depth: what stays is written first, a removal never takes a piece this apply linked (`unlink_target`), and the existing link written over is the one pointing at the piece (or the piece it differs from) before one found by name (`existing_link`), so an item carried under another name is updated rather than joined by a second link. The review (`contentToReview`) shows the attack as unchanged and lists no removal
  - Proof (written first and seen failing against the old planner: two rows for the piece, `left: 2, right: 1`): `tests/plan/links.rs` `an_attack_linked_before_and_read_back_as_a_feature_stays_linked` (also pins that the plan hash is deterministic) and `an_item_carried_under_another_name_is_matched_by_the_item`; server `mutations_sheet_import_reimport_tests.rs` `a_reimport_keeps_an_attack_s_link` (`fighter-5.pdf` imported twice: one Unarmed Strike row, linked, nothing removed, ability links equal before and after; failed against the old code with the attack row and a removed feature row for the same staged id); `apply_tests.rs` `links::a_removal_skips_a_piece_the_plan_links`, `links::the_link_to_the_piece_is_written_over_before_one_of_the_name`. `sheet-import-reimport.spec.ts` is not extended: its fixtures (`fighter3-wizard2*.pdf`) have no attack without a host, so it cannot see this; the server test covers it
- [x] T093 Proof for T092, one step at a time under the watchdog
  - Results, 2026-12-19: `thunderforge-sheet-import` 52 (plan 37), `thunderforge-system-dnd5e --lib` 136, server `--lib` filtered to sheet_import, dndbeyond, staged 112: all passed. No query changed (`make sqlx-prepare` not needed). `make lint-host`, `make lint-wasm`, clippy on the sheet-import tests, `check-graphql-contract.mjs --schema`: clean. Sheet readers rebuilt from this tree. e2e, one file at a time on one shard: `sheet-import-reimport` 1, `sheet-import-rollback` 1, `sheet-import-full-read` 1, `dndbeyond-import-assistant` 1: all passed. `pnpm verify`: all 22 checks passed.
  - Not run: the rest of the `sheet-import` and `dndbeyond-import` slices, the full e2e suite, and `make ci` (the coordinator runs it). No web change, so no `apps/web` tsc or eslint.

---

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. T004 (writing the fixture) is a heavy run.
- US1, US2, US3, US4 touch different functions of the reader and can be
  written in parallel; they share `tests/read.rs`, so their tests land in one
  sitting. T018, T025 and T035 share `apply.rs` and one `make sqlx-prepare`.
- US6 needs T053 before T056; it does not depend on US1 to US4, but its
  review line shows their values.
- US5 is out of scope (owner, 2026-12-18) and blocks nothing.
- Phase 9 after the stories it proves.

## Parallel Example: the reader tests

```text
T010, T011, T012 (US1), T020 (US2), T030 (US3), T040 (US4) are written
together in tests/read.rs; T013 and T021 in src/text.rs.
```

## Implementation Strategy

1. Phases 1 and 2, then US1 (the subclass and per-rest features): MVP.
2. US2 and US3 (spells and inventory), then US4.
3. US6 (the assistant's plan tool and the review's detail line).
4. Proof (Phase 9). US5 is out of scope unless D&D Beyond grants permission.
