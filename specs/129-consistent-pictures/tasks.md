---
description: "Task list for spec 129: characters and places that look the same in every picture"
---

# Tasks: Characters and Places That Look the Same in Every Picture

**Input**: Design documents from `/specs/129-consistent-pictures/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/

**Tests**: written first and seen failing, as in specs 112 and 116.

**Organization**: by user story. US5 (the suite) comes first, although it is
last in the spec: every other story needs it, and the owner judges likeness
before any server work.

Paths: `IG` = `crates/thunderforge-imagegen/src`, `LA` = `apps/thunderforge-local-ai`,
`S` = `crates/thunderforge-server/src`, `G` = `S/image_generation`,
`R` = `S/picture_references`, `W` = `apps/web/src`.

## Phase 1: Setup

- [X] T001 Create branch `129-consistent-pictures` and confirm it builds before any change: `cargo check -p thunderforge-imagegen -p thunderforge-local-ai` with SQLX_OFFLINE
- [X] T002 Write `docs/adrs/20261226-129-reference_picture_generator.md`, amending ADR-123: the packaged generator and default model change (FR-040, research R1); add it to `docs/adrs/README.md`
- [X] T003 Record in that ADR the licence, source, size and sha256 of every file to be pinned (transformer, text encoder, VAE) and of the packaged server; stop and report if one does not allow commercial use (FR-040)

## Phase 2: User Story 5 - The suite can paint from references (P1), up to the stop

**Goal**: the suite paints from reference pictures with its new default model.

**Independent test**: the updated suite connects with an existing key and
reports the capability; the owner judges the likeness.

### Tests first

- [X] T004 [P] [US5] Tests in `IG/protocol.rs`: `references` in the hello round-trips, is absent by default, and an unknown value reads as absent; a claim with and without `references` parses
- [X] T005 [P] [US5] Tests in `IG/worker_tests.rs`: the hello carries the generator's capability; references are fetched in order and passed on; one that cannot be fetched fails the job with `reference_unavailable` and nothing is painted (SC-005); a job without references is painted as before
- [X] T006 [P] [US5] Tests in `IG/painter.rs`: the test painter keeps the asked size and seed, and records prompt and references
- [X] T007 [P] [US5] Tests in `LA/src/main.rs`: `IMAGEGEN_BACKEND` picks `sd-server` (default), `comfyui` or the test painter; each reports `supported` or `unsupported` correctly

### Implementation

- [X] T008 [US5] Add `mbr-imagegen` (features `comfyui`, `sd-server`) and `mbr-storyboard` by git tag `v0.6.3` to the workspace `Cargo.toml`; confirm `cargo deny`/licence checks pass
- [X] T009 [US5] Extend `IG/protocol.rs`: `Hello.references`, `ClaimedJob.references`, `reference_unavailable` in `FAIL_CODES` (contracts/worker-protocol.md)
- [X] T010 [US5] Turn `IG/mem.rs` into `IG/painter.rs`, implementing the shared `ImageGenerator` port, with a log of what it was given (`IMAGEGEN_MEM_LOG`, test and debug builds only); update the server's dev-dependency uses
- [X] T011 [US5] Move `IG/worker.rs` to the shared port and types; fetch references before painting
- [X] T012 [US5] Remove `IG/comfyui.rs`, `IG/comfyui_tests.rs`, `IG/workflow.rs` and our port types from `IG/lib.rs`; read `_thunderforge.negativePrompt` through the shared `Workflow` metadata, keeping `crates/thunderforge-imagegen/tests/shipped_workflows.rs` passing (FR-041, spec 116)
- [X] T013 [US5] Pick the backend in `LA/src/main.rs` and report its capability
- [X] T014 [P] [US5] Add `LA/sd-server/Dockerfile` (the project's own finished image, pinned by digest, so no builder stage) and `LA/models/flux2-klein-4b.lock` with the checksums of T003
- [X] T015 [US5] Update `compose.local-ai.yml`: `sd-server` by default, `comfyui` behind a profile, `restart: ${RESTART_POLICY:-no}`, key and address variables unchanged (FR-043); update `scripts/local-ai-fetch-models.sh`, which must delete nothing (FR-044)
- [X] T016 [US5] Add a `likeness` command to `LA/src/main.rs` and three descriptions and one place in `specs/129-consistent-pictures/likeness/`: paints sheets, views and pictures from them locally, worded by `mbr-storyboard`, with no server
- [X] T017 [US5] Run `cargo test` and clippy for `thunderforge-imagegen` and `thunderforge-local-ai`, and `cargo check -p thunderforge-server --tests`
- [X] T018 [US5] **STOP, owner**: run `likeness` on the owner's card (needs working `nvidia-smi`) and show the pictures; record the verdict in `specs/129-consistent-pictures/quickstart.md`. If poor, no later task starts

**Checkpoint**: the owner has said the likeness is good enough.

## Phase 3: Foundational (blocks US1 to US4)

- [X] T019 Write `crates/thunderforge-server/migrations/202612271000010000_picture_references.{up,down}.sql` from data-model.md; prove up, down, up on the test database
- [X] T020 [P] Tests in `R/tests.rs`: who may (own character, locked art, hand-granted Editor, GM, lore Editor, stranger); the refusal is identical for hidden, absent, unreferenced, taken down and no-longer-a-location (FR-021); limits; versions replace and remove; objects swept only when no open job and no other row needs them (research R9)
- [X] T021 Create `R/mod.rs` (rights through `may_change_actor_imagery` and `require_lore_permission`, limits, the one refusal) and `R/store.rs` (versions, approve, replace, remove); sweep from `G/sweep.rs`
- [X] T022 Create `R/wording.rs`: an `mbr-storyboard` `Library` from rows, returning `painted_prompt` and the ordered references; tests for names, order, sheet and view wording (FR-012)
- [X] T023 Create `R/uses.rs`: check, insert and recheck a job's references on the caller's connection (never a second one), with tests on a pool of one
- [X] T024 Add `TargetKind::{ActorSheet,PlaceView}` and `AssetKind::Reference` to `G/targets.rs` and `G/provenance.rs`; decide every `match` the compiler names; candidates and reports of these kinds readable only by those who may change the owner
- [X] T025 Declare `feature.picture_references` in `S/settings/registry/declarations/features.rs` (default false, off when image generation is off), `S/settings/features.rs` and `feature_cards.rs`, with tests (FR-052)
- [X] T026 Store `reported_references` from the hello in `G/worker_routes.rs` and show it on keys, shares and availability in `G/graphql.rs` and `S/sharing/graphql.rs` (FR-042), with tests for yes, no and silence
- [X] T027 Refuse at admission in `G/admission.rs` when no connected generator, own or shared, can use the references (`GENERATOR_WITHOUT_REFERENCES`); keep such jobs from incapable keys in `try_claim`; tests that no job with references ever reaches one (FR-013, SC-005)
- [X] T028 Recheck rights in `try_claim` and in `G/accept.rs`; fail with `reference_unavailable`, naming the reference only to someone who may still change it; send `painted_prompt` (FR-022)
- [X] T029 Create `R/serve.rs`: the worker route (PNG through `resilience::blocking`, research R4) and `GET /api/picture-references/{id}`; mount both in their `resilience::assemble` classes; tests for each 404 case (FR-020, FR-024)
- [X] T030 Show the capability in `W/pages/user/connections/LocalAiSuitesSection.tsx` and `W/api/imageGeneration.ts`, with a Vitest test

**Checkpoint**: US5 is complete (scenarios 1 to 3), and jobs can carry references.

## Phase 4: User Story 1 - A character keeps the same face (P1) MVP

**Goal**: approve a sheet, and portraits and tokens are painted from it.

**Independent test**: approve a sheet, generate a portrait, see the job
carried the sheet; turn it off and see it did not.

### Tests first

- [X] T031 [P] [US1] Tests in `G/tests_references.rs`: sheet candidate, approve, replace leaves old pictures unchanged; no sheet before approval; from the portrait; a player with their own character and no other; a paused world refuses (FR-003, FR-004, FR-005)
- [X] T032 [P] [US1] Tests in `S/image_upload_tickets.rs`: a sheet upload passes the portrait's checks, needs a short description, and gets no generation record (FR-002, FR-007, FR-031)
- [X] T033 [P] [US1] Add US1 scenarios to `apps/web/e2e/image-generation-references.spec.ts`

### Implementation

- [X] T034 [US1] Accept `ACTOR_SHEET`, `subject`, `fromPortrait` and `references` in `G/graphql.rs` and `G/admission.rs`; store an approved sheet in `G/accept.rs`
- [X] T035 [US1] Add `actorReferenceSheet`, `updateActorReferenceSheet`, `removeActorReferenceSheet` to `R/graphql.rs`, and `suggestedReferences` to the availability answer (FR-011)
- [X] T036 [US1] Add the `ActorSheet` ticket target and `requestActorSheetUpload` to `S/image_upload_tickets.rs` and `S/graphql/image_assets.rs`
- [X] T037 [US1] Add `W/api/pictureReferences.ts`, `W/hooks/usePictureReferences.ts` and `W/pages/world/actor/ReferenceSheetPanel.tsx`, with words filled in from the last portrait request (FR-006); mount it in `ActorImageryPanel.tsx`
- [X] T038 [US1] Add `W/components/images/ReferencePicker.tsx` to `GenerateImageDialog.tsx`: the preselected sheet, turn it off, and "Generate without references" (contracts/ui.md)
- [X] T039 [US1] Regenerate `.sqlx/`; run the US1 tests and `image-generation-references.spec.ts`

**Checkpoint**: US1 works alone.

## Phase 5: User Story 2 - A place is the same place each time (P1)

**Goal**: up to 12 views on a location, one used per picture.

**Independent test**: approve two views, generate a cover from the second,
see the job carried only that picture.

### Tests first

- [X] T040 [P] [US2] Tests in `R/tests.rs` and `G/tests_references.rs`: add, reword, reorder; the 13th refused, also when two are added at once; not a location; kind changed and changed back; a view drawn without the others (FR-014); a view with no picture cannot be used (FR-001)
- [X] T041 [P] [US2] Add US2 scenarios to `apps/web/e2e/image-generation-references.spec.ts`

### Implementation

- [X] T042 [US2] Add `placeViews`, `addPlaceView`, `updatePlaceView`, `reorderPlaceViews`, `removePlaceView` to `R/graphql.rs`
- [X] T043 [US2] Accept `PLACE_VIEW` in `G/graphql.rs`, `G/admission.rs` and `G/accept.rs`; the approved prompt becomes the view's words
- [X] T044 [US2] Add the `PlaceView` ticket target and `requestPlaceViewUpload` (`lore:write`) to `S/image_upload_tickets.rs` and `S/graphql/mutations_lore_images.rs`
- [X] T045 [US2] Add `W/pages/world/lore/PlaceViewsEditor.tsx`, for location entries, and the view choice in `ReferencePicker.tsx`
- [X] T046 [US2] Regenerate `.sqlx/`; run the US2 tests and the references spec file

**Checkpoint**: US1 and US2 work alone.

## Phase 6: User Story 3 - Several of them in one picture (P2)

**Goal**: up to three characters and one view, for any target.

**Independent test**: two characters and a view; three references in a
stated order, all named in the record.

### Tests first

- [X] T047 [P] [US3] Tests in `G/tests_references.rs`: three and one; a fourth, a second view and a repeat refused; order (FR-010); the record for someone who may change them and someone who may not; removed references said so (FR-030); a hidden character onto a visible target needs `confirmHidden`, onto a hidden one does not (FR-023)
- [X] T048 [P] [US3] Add US3 scenarios to `apps/web/e2e/image-generation-references.spec.ts`

### Implementation

- [X] T049 [US3] Return a job's and record's `references` and `hiddenReferences` in `G/graphql.rs` and `G/provenance.rs`; require `confirmHidden` in `G/accept.rs`
- [X] T050 [US3] Extend `ReferencePicker.tsx` to other characters and places, with the ones needing a picture and a link to draw it; add the hidden notice and the record's text to `GenerateImageDialog.tsx`
- [X] T051 [US3] Shared generators: `referencesNotice` in `G/graphql.rs`, `referenceCount` on an awaiting request in `S/sharing/graphql.rs`, and both screens; a test that the sharer sees nothing else (FR-025)

**Checkpoint**: US1 to US3 work.

## Phase 7: User Story 4 - An assistant does the same (P2)

**Goal**: every action is a tool with the same checks.

**Independent test**: through the assistant surface alone, draw and approve a
sheet, make a portrait from it, and read back its references.

### Tests first

- [X] T052 [P] [US4] Tests in `G/tests_mcp.rs`: each tool's scope; a connection as one character reaches only its own sheet and no views; no removal without `content:delete`; an older connection without `images:generate` sees no new tool and no trace of references (FR-051)
- [X] T053 [P] [US4] Create `apps/web/e2e/image-generation-references-assistant.spec.ts` with the independent test above

### Implementation

- [X] T054 [US4] Register the new tools and id arguments in `S/mcp/reach.rs`, `S/mcp/branch_sites.rs` and `S/graphql/mcp_surface_tables.rs`, and the new mutations in `S/graphql/play_pause_surface_seed.rs`
- [X] T055 [US4] Write the tool descriptions in `R/graphql.rs` and `G/graphql.rs`: show a sheet or view candidate and get a yes before approving; pass `suggestedReferences`; say when pictures go to a shared machine
- [X] T056 [US4] Add `pictureReferenceLink` to `R/serve.rs` and `R/graphql.rs`, following `G/candidate_link.rs`, with expiry tests; check every row of contracts/graphql.md has both its tool and its screen (FR-050)

**Checkpoint**: every row of contracts/graphql.md works both ways.

## Phase 8: Copies, takedown and finish

- [X] T057 [P] Create `R/copy.rs` and call it from `copy_actor_pg` and `copy_lore_pg` in `S/collections/copy_pg.rs`; tests: rescue carries, a share or collection carries only for someone who could change the original, and says nothing otherwise (FR-033)
- [X] T058 [P] Delete references' objects with their character, entry, world or account (`S/users/deletion_pg.rs` and the entity deletions), keeping objects other rows name; include a person's own references in `S/users/export_content_pg.rs`; tests
- [X] T059 [P] Add moderation entity type `picture_reference` to `S/moderation/`: a version taken down is unusable, copies are reached, and the pictures made from it are listed on the administrator's case screen (FR-032); tests
- [X] T060 [P] Write `R/leak_tests.rs`: as a player, try each path in FR-020 (queries, tools, live updates, picture links, copies, errors, records, reports) and learn nothing (SC-004)
- [X] T061 [P] Add reference counts and refusal reasons to `S/telemetry/instruments.rs` and `crates/thunderforge-telemetry-policy/src/lists.rs`, with the policy test (FR-053)
- [X] T062 [P] Add the switch to `W/pages/admin` beside `ImageGenerationSection.tsx` and to `guidedSetups.ts`; extend `apps/web/e2e/image-generation-flag.spec.ts`: off keeps references, and spec 112 behaves as today (FR-052)
- [X] T063 [P] Update `docs/guides/local-ai-suite.md` (upgrade with the same key, the ComfyUI option, removing old models: FR-044) and `docs/guides/ai-assistants.md`; amend the contracts of specs 112 and 116 with a pointer here
- [X] T064 Extend the `image-generation` slice in `scripts/e2e/slices.json` with the neighbours and paths named in plan.md
- [X] T065 **Proof**: run `pnpm e2e:image-generation` and record its result and stage time here
  - 2026-12-29: 42 passed, 0 failed, 0 flaky, 0 skipped; 18.2 min of browser time in one shard, on commit c3f22100.
- [X] T066 Run `make ci` once on the finished branch and record the result here
  - 2026-12-29: `make ci` succeeded on commit 78a94cd3 (30 min).
- [ ] T067 **Owner**: SC-001, SC-002, SC-003 and SC-006 on the real card, as in quickstart.md; record the counts here
  - 2026-12-29, pictures painted by `likeness` (seed 1, RTX 3090 Ti, 46 in
    4 min 37 s), matched by the owner on a page without names:
    SC-001 30 of 30, SC-002 10 of 10. Both met.
  - Seen in the same pictures: the character was painted twice in 2 of the 30;
    rain, snow and fog on the keep changed the sky and light but hardly showed
    as weather.
  - 2026-12-29, SC-003, the owner by hand on a warmed-up suite: 73 s from
    asking for the sheet to accepting the portrait (server times; typing the
    first description is not in them). Not counted as met: the owner had to
    describe the character again for the portrait to match, and a token
    without that came out as a man. Spec 131 covers it and repeats the run.
  - 2026-12-30, SC-003 again with spec 131, the owner by hand: 63 s,
    described once, and the token and portrait both matched. Met; details in
    `specs/131-character-gender/quickstart.md`.
  - Still open: SC-006.

## Dependencies

- Phase 2 needs nothing from the server and ends at T018. Nothing after
  it starts without the owner's yes.
- Phase 3 blocks phases 4 to 7. US2 needs US1's `ReferencePicker`. US3 needs
  US1 and US2. US4 needs the operations of US1 to US3.
- In phase 8 the first four server tasks need US1 and US2; the proof needs
  everything before it.

## Parallel examples

- Phase 2: the four test tasks; the Dockerfile and lock beside the Rust work.
- Each story: its test tasks together, before its implementation.
- Phase 8: every [P] task.

## Implementation strategy

1. The suite, then stop for the owner (T018).
2. MVP: phase 3 and US1, behind the switch, off by default.
3. US2, US3, US4, each proven alone; then phase 8. Commit per task or small
   group; the owner pushes.
