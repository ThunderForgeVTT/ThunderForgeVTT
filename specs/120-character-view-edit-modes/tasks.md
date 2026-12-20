# Tasks: Character View and Edit Modes

**Input**: Design documents from `specs/120-character-view-edit-modes/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md,
contracts/character-page-ui.md, quickstart.md

**Tests**: requested (spec SC-003, the owner's e2e standard): unit tests
first for the pure logic, Playwright for each story.

## Phase 1: Setup

- [X] T001 Add the `character-modes` slice (own `actor-modes-`, neighbours
  from plan.md, paths for the new files) to `scripts/e2e/slices.json`, and
  `e2e:character-modes` / `e2e:character-modes:integration` scripts to the
  root `package.json`

## Phase 2: Foundational (blocks all stories)

- [X] T002 [P] Write failing tests for `renderSheetMarkdown` (headings,
  emphasis, lists; `<script>`, `<img onerror>` and inline HTML escaped;
  `javascript:` and `data:` links dropped; http/https/mailto kept with
  `target="_blank" rel="noopener noreferrer"`; images become links; long
  words survive) in
  `apps/web/src/components/markdown/__tests__/sheetMarkdown.test.ts`
- [X] T003 Implement `renderSheetMarkdown` in
  `apps/web/src/components/markdown/sheetMarkdown.ts` (marked with HTML
  escaped, link/image filtering, DOMPurify when a DOM exists)
- [X] T004 Implement `SheetMarkdownBody` (the rendered block, lore Markdown
  styles, `[overflow-wrap:anywhere]`) in
  `apps/web/src/components/markdown/SheetMarkdownBody.tsx` and the lazy
  `SheetMarkdown` wrapper with a plain-text fallback in
  `apps/web/src/components/markdown/SheetMarkdown.tsx`
- [X] T005 Export `SheetMarkdown` as `Markdown` from
  `apps/web/src/host/index.ts`
- [X] T006 [P] Write failing tests for `characterPageOffers` in
  `apps/web/src/pages/world/actor/__tests__/characterPage.test.ts`, then
  implement it in `apps/web/src/pages/world/actor/characterPage.ts`
  (data-model.md)

## Phase 3: User Story 1 - the Game Master reads a character at a glance (P1)

**Goal**: an organised, read-first page; Markdown sheet text; no inputs on
the character's content in view mode; fits 360–2560 px.

**Independent test**: `actor-modes-gm.spec.ts` (view half) and
`actor-modes-widths.spec.ts`.

- [X] T007 [P] [US1] Write failing tests for `emptyRegions` in
  `apps/web/src/pages/world/actor/__tests__/dnd5eEmptyRegions.test.ts`, then
  implement it in `packs/systems/dnd5e/web/src/sheet/emptyRegions.ts`
- [X] T008 [US1] 5e sheet: blurbs only when editing; in view mode leave out
  empty regions and name them in `dnd5e-empty-regions`, in
  `packs/systems/dnd5e/web/src/ActorSheet.tsx`
- [X] T009 [P] [US1] 5e notes and long persona fields render through
  `Markdown` in view mode, in
  `packs/systems/dnd5e/web/src/sheet/NotesRegion.tsx` and
  `packs/systems/dnd5e/web/src/sheet/PersonaSection.tsx`
- [X] T010 [P] [US1] Move the Game Master's switches and their handlers into
  one panel (`actor-gm-panel`, existing block ids kept) in
  `apps/web/src/pages/world/actor/ActorGameMasterPanel.tsx`
- [X] T011 [P] [US1] Header: name (no eyebrow), meta line (kind, played by,
  system title), AI-assisted tag, mode control slot, actions, in
  `apps/web/src/pages/world/actor/CharacterHeader.tsx`
- [X] T012 [US1] Reorganise `apps/web/src/pages/world/actor/ActorDetailPage.tsx`:
  header; rail (imagery, about, history, Game Master panel); main column
  (sheet, checks, inventory beside abilities from `5xl`, NPC panel, rolls,
  lore beside log from `5xl`, linked-from)
- [X] T013 [US1] e2e: GM view mode (Markdown rendered, script inert, no
  inputs in the sheet, Game Master panel, empty regions named) in
  `apps/web/e2e/actor-modes-gm.spec.ts`
- [X] T014 [US1] e2e: widths 360/390/768/1280/1920/2560 in both modes for a 5e
  and a Roll for Shoes character, no sideways scroll, regions visible,
  screenshots when `SPEC120_SHOTS` is set, in
  `apps/web/e2e/actor-modes-widths.spec.ts`

## Phase 4: User Story 2 - edit mode is explicit and holds the upload (P1)

**Goal**: a View/Edit control; the Sheet panel with Upload sheet and the
D&D Beyond link in edit mode only.

**Independent test**: `actor-modes-gm.spec.ts` (edit half).

- [X] T015 [P] [US2] `ModeSwitch` (two buttons, `aria-pressed`, keeps
  `?from=players`) in `apps/web/src/pages/world/actor/ModeSwitch.tsx`
- [X] T016 [P] [US2] `BringInSheetButton` takes a `label`; `SheetSourcePanel`
  (gates on the import switch and the system reading sheets; Upload sheet;
  `DndBeyondActorLink`; what a re-upload does) in
  `apps/web/src/pages/world/actor/import/BringInSheetButton.tsx` and
  `apps/web/src/pages/world/actor/SheetSourcePanel.tsx`
- [X] T017 [US2] Wire the mode control into the header and the Sheet panel
  into the rail in edit mode; remove the view-mode upload and D&D Beyond
  controls, in `apps/web/src/pages/world/actor/ActorDetailPage.tsx`
- [X] T018 [US2] Move existing specs that click Upload or the D&D Beyond link
  on `/view` to `/edit`: `apps/web/e2e/sheet-import-player.spec.ts`,
  `sheet-import-flag.spec.ts`, `sheet-import-second-system.spec.ts`,
  `dndbeyond-import-resync.spec.ts`, `apps/web/playtest/bring-a-character.playtest.ts`
- [X] T019 [US2] e2e: GM edit mode (mode control states, reached and switched by keyboard, Sheet panel, Upload
  sheet opens the import; back to View removes them) in
  `apps/web/e2e/actor-modes-gm.spec.ts`

## Phase 5: User Story 3 - the player keeps their character up to date (P1)

**Goal**: the player's same two modes and upload; a notice after accepting.

**Independent test**: `actor-modes-player.spec.ts`.

- [X] T020 [P] [US3] Write failing tests for `summarizePlan` and
  `summaryText` in
  `apps/web/src/pages/world/actor/import/__tests__/importSummary.test.ts`,
  then implement them in `apps/web/src/pages/world/actor/import/importSummary.ts`
- [X] T021 [US3] On accept, pass the summary in router state, in
  `apps/web/src/pages/world/actor/import/SheetImportPage.tsx`
- [X] T022 [US3] `ImportNotice` (dismissible, clears the state) in
  `apps/web/src/pages/world/actor/ImportNotice.tsx`, mounted under the header
  in `ActorDetailPage.tsx`
- [X] T023 [US3] e2e: the holder goes Edit → Upload sheet → accept → view with
  the notice; staged pieces marked with no adopt control; another player sees
  no mode control, in `apps/web/e2e/actor-modes-player.spec.ts`

## Phase 6: User Story 4 - the review's summary (P2)

- [X] T024 [US4] `ImportSummary` line (`sheet-import-summary`) above the
  review's fields in `apps/web/src/pages/world/actor/import/ImportSummary.tsx`
  and `SheetImportPage.tsx`; asserted in `actor-modes-player.spec.ts`

## Phase 7: User Story 5 - every system keeps working (P2)

- [X] T025 [US5] Roll for Shoes description through `Markdown` in view mode
  (empty: quiet hint) in `packs/systems/roll_for_shoes/web/src/ActorSheet.tsx`;
  covered by `actor-modes-widths.spec.ts`

## Phase 8: User Story 6 - a character dies, and a new one takes their place (P1)

**Goal**: accepting a sheet that names a different, filled-in character asks
first; Replace overwrites everything and plays the passage; rollback brings
the old character back.

**Independent test**: `actor-modes-replace.spec.ts`.

- [X] T026 [P] [US6] Write failing tests for `replacementFor` (case and
  space normalisation; placeholder with no history and < 3 held values is
  not asked; re-import with another name is asked; hand-made character with
  ≥ 3 held values is asked; kept-name correction is not asked;
  `overwriteAll` lists every kept play value) in
  `apps/web/src/pages/world/actor/import/__tests__/replacement.test.ts`,
  then implement in `apps/web/src/pages/world/actor/import/replacement.ts`
- [X] T027 [P] [US6] Passage timings by motion preference, tested, in
  `apps/web/src/pages/world/actor/characterPassage.ts` and
  `apps/web/src/pages/world/actor/__tests__/characterPassage.test.ts`
- [X] T028 [US6] `ReplaceCharacterDialog` (alertdialog, spec FR-026 copy,
  Cancel focused, Escape cancels) in
  `apps/web/src/pages/world/actor/import/ReplaceCharacterDialog.tsx`
- [X] T029 [US6] `CharacterPassage` (out: black over the old name; in: black
  lifting from the new name; reduced: 150 ms cross-fade; pointer-events none
  while lifting) in `apps/web/src/pages/world/actor/CharacterPassage.tsx`
- [X] T030 [US6] Wire into `SheetImportPage.tsx`: Accept asks when
  `replacementFor(...).ask`; Replace applies with `overwriteAll` and clears
  the description (job: `clearDescription`; file: `updateActor` after); on
  success play the out-passage then navigate with `passage` state; the job
  path waits for DONE before the passage; nothing plays on failure
- [X] T031 [US6] Mount the in-passage on `ActorDetailPage.tsx` from router
  state, cleared after it plays
- [X] T032 [US6] e2e: bring in `fighter3-wizard2.pdf` (placeholder: no
  question), then `fighter-5.pdf` (another name): question names both;
  Cancel writes nothing; Replace overwrites name, play state and
  description; the passage shows; the GM rolls back and the old name and
  hit points return; a reduced-motion run shows the reduced passage, in
  `apps/web/e2e/actor-modes-replace.spec.ts`

## Phase 9: User Story 7 - D&D Beyond's export steps (P2)

**Goal**: the steps to make a sheet's PDF sit beside every D&D Beyond link
field, and lead the not-found failure. **Independent test**: the component
test and the worker test below.

- [X] T038 [P] [US7] `DndBeyondExportSteps` (ordered steps, the Game Master
  sentence, `where` for Connections) with a component test, in
  `apps/web/src/pages/world/actor/import/DndBeyondExportSteps.tsx` and
  `__tests__/DndBeyondExportSteps.test.tsx`
- [X] T039 [US7] Show it in `DndBeyondLinkPanel.tsx`, `DndBeyondActorLink.tsx`
  (no link, or changing it) and `pages/user/connections/DndBeyondSection.tsx`
- [X] T040 [P] [US7] FR-033 wording as `NOT_FOUND_MESSAGE` in
  `crates/thunderforge-server/src/dndbeyond/worker.rs`; the worker test
  asserts it and the order of steps then privacy (`worker_tests.rs`)
- [X] T041 [P] [US7] The steps in `docs/guides/dndbeyond-import.md` (first
  import, resync after a level up, the Game Master's username), and the
  guide's controls renamed to edit mode's Sheet panel
- [X] T043 [US6] Play state the new sheet leaves blank starts fresh: the
  plan's `playStateTargets` (`crates/thunderforge-sheet-import/src/plan.rs`,
  GraphQL `SheetImportPlan`), a replacement names them all
  (`replacement.ts`), and apply takes an unset named top-level target off
  (`crates/thunderforge-server/src/sheet_import/apply.rs`); research R12
- [X] T042 [US7] e2e: `dndbeyond-import-link.spec.ts` sees the steps beside
  the link field and the not-found message leading with them

## Phase 10: Polish & proof

- [X] T033 apps/web `tsc` and eslint, the impeccable detector over the
  changed UI files, a copy check (no "pack" or "bundle" for user content,
  FR-023); fix findings
- [X] T034 Unit tests for the touched areas (`vitest run` on
  `src/components/markdown`, `src/pages/world/actor`)
- [X] T035 Run each new e2e file (`actor-modes-gm`, `-player`, `-widths`,
  `-replace`), then the neighbours (plan.md slice list),
  one file at a time; record results here
- [X] T036 Screenshots of view and edit, GM and player, desktop and phone, to
  the scratchpad `spec120-shots/`
- [X] T037 `make lint-host`, `pnpm verify`

## Dependencies

- T001 first; T002–T006 before the stories.
- US1 (T007–T014) before US2's page wiring (T017), which both edit
  `ActorDetailPage.tsx`; T015/T016 may be written alongside US1.
- US3 needs US2 (the upload in edit mode). US4 shares `importSummary.ts` with
  US3. US5 needs only T005.
- US6 needs T021 (the accept path in `SheetImportPage.tsx`) and T022's page
  wiring; T026–T029 may be written alongside earlier stories.
- Polish last.

## Parallel opportunities

- T002 and T006 (different files); T007, T009, T010, T011 (different files);
  T015 and T016; T020 alongside US2; T026–T029 alongside US3.

## Implementation strategy

MVP is US1 + US2 (the page and its modes). US3 and US4 make re-import
legible; US5 is a small change proven by the widths spec. Commit per phase.

## Results

Run 2026-12-19/20, one e2e invocation at a time
(`THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=…`):

- New specs: `actor-modes-gm` 1/1, `actor-modes-player` 1/1,
  `actor-modes-widths` 1/1, `actor-modes-replace` 1/1 (Cancel, Replace with
  play state fresh, rollback restoring name, hit points and description,
  reduced motion).
- Neighbours, in one run: actor-claim, actor-detail-routes,
  actor-layout-widths, actor-ownership, dnd5e-sheet, sheet-import-adopt,
  -flag, -player, -refusals, -reimport, -rollback, -second-system,
  system-roll-for-shoes (+ -extras, -table, selected by substring): 38 of 39
  passed; dndbeyond-import-resync failed on the new replace question (its
  stand-in switches to another character's sheet) and passed 1/1 after the
  spec confirms the replacement.
- `dndbeyond-import-link` 2/2 with the export steps and the new not-found
  wording (US7).
- Unit: vitest on `src/pages/world/actor` and `src/components/markdown`
  (18 files, 116 tests; the export-steps component test 3/3 run on its own);
  `cargo test -p thunderforge-sheet-import --test plan` 38/38;
  `thunderforge-server` `dndbeyond::worker` 5/5 and `sheet_import` 50/50.
- `make lint-host` and `pnpm verify`: both exit 0 (2026-12-20).
