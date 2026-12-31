# Tasks: Generated Characters Keep Their Gender

**Input**: Design documents from `/specs/131-character-gender/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/

**Tests**: asked for (constitution V and VI). Each is written with the code
it proves.

**Proving slice**: `pnpm e2e:image-generation`, by its spec
`image-generation-references.spec.ts` while iterating.

## Phase 1: Prove the wording

- [X] T001 Paint 12 same-seed pictures with the answer leading the description, look at them, and record the result in `specs/131-character-gender/research.md` (R1)

---

## Phase 2: Foundational (blocks every story)

- [X] T002 Migration `crates/thunderforge-server/migrations/202612301000010000_depicted_as.{up,down}.sql` (data-model.md)
- [X] T003 [P] The word list `config/depicted-words.json` (research R2)
- [X] T004 The answer in `crates/thunderforge-server/src/picture_references/depicted.rs`: the choices, reading a request's fields, the described subject, the notice; unit tests for once, never twice, nothing added when unanswered or without words, an empty Clothes and pose, and the notice (FR-010 to FR-013)

**Checkpoint**: `cargo test -p thunderforge-server --lib depicted` passes.

---

## Phase 3: User Story 1 - Say it once, and every picture agrees (P1) 🎯 MVP

**Goal**: the question is answered before a sheet is drawn or uploaded, and
the sheet and every later picture say it.

**Independent Test**: a genderless description, Woman, approve, then a token
with only a scene in the words: the painted words say woman both times.

- [X] T005 [US1] Drawing a sheet: require the answer, word the sheet with it, check the person's own words against the operator's terms and store it on the job, in `picture_references/ask.rs`, `picture_references/uses.rs`, `image_generation/{graphql,admission}.rs` and `sharing/admission.rs`
- [X] T006 [US1] Approving: save the job's answer on the sheet, leaving the sheet's own when the job has none, in `image_generation/accept.rs` and `picture_references/store.rs`
- [X] T007 [US1] Later pictures: word each character with its own answer in `picture_references/uses.rs`
- [X] T008 [US1] Uploading: require the answer and keep it on the ticket, in `image_upload_tickets.rs`, `graphql/image_assets.rs` and `picture_references/graphql.rs`
- [X] T009 [US1] The notice in the replies to `generateImage` and `requestActorSheetUpload`, and the tools' descriptions, in `image_generation/graphql.rs` and `graphql/image_assets.rs` (FR-030, FR-031)
- [X] T010 [US1] Server tests in `image_generation/tests_depicted.rs`: refused without an answer and nothing queued, by a person and by an assistant; the painted words of a sheet, a sheet from a portrait, a later token and a picture of two characters; own words with a refused term; upload keeps the answer; an old job or ticket without one still finishes
- [X] T011 [P] [US1] The question `apps/web/src/components/images/{DepictedAsField.tsx,depictedAs.ts}` with tests (contracts/ui.md)
- [X] T012 [US1] The question in `apps/web/src/components/images/GenerateImageDialog.tsx` and in `apps/web/src/pages/world/actor/ReferenceSheetPanel.tsx`, uploading waiting for it, through `apps/web/src/api/{imageGeneration,pictureReferences}.ts`, with tests

**Checkpoint**: Story 1 works on its own.

---

## Phase 4: User Story 2 - A sheet that shows only the character (P2)

**Goal**: "Clothes and pose" is optional, for a sheet only.

**Independent Test**: a sheet drawn with the box empty is queued; an empty
description for anything else is refused.

- [X] T013 [US2] An empty prompt for `ACTOR_SHEET` only, in `image_generation/{admission,graphql}.rs`, and no words on the version it makes, in `image_generation/accept.rs`; tested in `image_generation/tests_depicted.rs`
- [X] T014 [US2] The label, hint and rule in `apps/web/src/components/images/GenerateImageDialog.tsx`, and the places that show a request's words when there are none, with tests

---

## Phase 5: User Story 3 - Fix the characters that already have a sheet (P3)

**Goal**: answer or change the answer beside the sheet.

**Independent Test**: a sheet with no answer; choose Woman; the version is
the same and a later token's words say woman.

- [X] T015 [US3] Read and change the answer, with the notice, in `picture_references/graphql.rs`; tests that the version stays and that leaving it out changes nothing
- [X] T016 [US3] The panel shows, changes and asks for it, in `apps/web/src/pages/world/actor/ReferenceSheetPanel.tsx` and `apps/web/src/hooks/usePictureReferences.ts`, with tests

---

## Phase 6: Privacy, parity and polish

- [X] T017 Copy and export the answer with the description in `picture_references/copy.rs` and `users/export_content_pg.rs`, with tests in `picture_references/copy_tests.rs`; a player learns nothing in `picture_references/leak_tests.rs`; telemetry carries neither (FR-032, FR-034)
- [X] T018 Refresh `.sqlx/` and `apps/thunderforge/schema.graphql`; the contract check passes
- [X] T019 Browser tests in `apps/web/e2e/image-generation-references.spec.ts`: a sheet with an empty box, a later token, an old sheet answered, an upload
- [X] T020 [P] Guides: the question, what belongs on a sheet and the bearded-dwarf limit in `docs/guides/local-ai-suite.md`; the fields in `docs/guides/ai-assistants.md` (FR-035)
- [X] T021 `make ci` once on the finished branch (passed 2026-12-30 on `0cddc077`, with file times renewed inside the container: the shared `tf-ci-target` cache otherwise reused a build of another checkout)
- [X] T022 With the owner: SC-001 to SC-004 as in quickstart.md, recorded there and in `specs/129-consistent-pictures/tasks.md` for its SC-003

---

## Dependencies & Execution Order

- T001 before everything. T002 to T004 before the stories.
- T005 → T006 → T007 → T008 → T009 → T010 (the same files). T011 → T012.
- US2 and US3 need Phase 2 and T005; not each other.
- T018 after the last server change; T019 after the screens; T021 last
  before T022.

### Parallel opportunities

T003 beside T002; T011 beside T005 to T010; T020 beside T019.

## Implementation Strategy

Story 1 alone fixes the reported fault. Stories 2 and 3 follow in the same
branch, and everything lands together behind spec 129's switch.
