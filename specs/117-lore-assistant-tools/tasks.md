# Tasks: Lore Tools That Need No Database

**Input**: Design documents from `/specs/117-lore-assistant-tools/`
**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/graphql.md, quickstart.md

**Tests**: TDD for all server code (requested): each story's tests are
written first and must fail before its implementation.

**Running tests**: one heavy cargo run at a time, under the watchdog:
`FLOOR_MB=2500 <scratchpad>/watchdog.sh <cmd>`, with
`CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=8` and `CARGO_TARGET_DIR` unset.
New queries need `cargo sqlx prepare` (the `.sqlx/` files are committed).

## Format: `[ID] [P?] [Story] Description`

Paths are from the repository root. `S` = `crates/thunderforge-server/src`.

## Phase 1: Setup

- [x] T001 Add `similar` (the version in `Cargo.lock`, 3.3) as a direct dependency in `crates/thunderforge-server/Cargo.toml` (research R7)
- [x] T002 Add `specs/117-lore-assistant-tools/**` to the `assistants` slice's `paths` in `scripts/e2e/slices.json`; the e2e-slices check of `pnpm verify` must pass

## Phase 2: Foundational (blocks every story)

- [x] T003 [P] Test first: in `crates/thunderforge-mcp/src/selection_tests.rs`, a field marked `@mcpBody` is selected on a query tool's root type (object and list item) and left out one level down and in every mutation answer; unmarked fields are unchanged
- [x] T004 Declare `@mcpBody` (`FieldDefinition`) and a reader for it in `crates/thunderforge-mcp/src/directive.rs`; give `default_selection` in `crates/thunderforge-mcp/src/selection.rs` the operation kind and apply the rule; pass it from `crates/thunderforge-mcp/src/surface.rs` (research R1)
- [x] T005 [P] Test first: in `S/mcp/reach_tests.rs`, an argument listed in `TOOL_NOT_REACHING` for its tool is not collected (neither known nor unknown), and the same name on another tool still is
- [x] T006 Add `TOOL_NOT_REACHING` to `S/mcp/reach.rs` and honour it in `walk`; teach the id check in `S/graphql/mcp_surface_tests.rs` to accept those pairs (research R3)
- [x] T007 Create `S/graphql/lore_assistant.rs` with empty `LoreAssistantQuery` and `S/graphql/lore_assistant_edit.rs` with empty `LoreAssistantMutation`, declare them in `S/graphql.rs` and merge them into `QueryRoot` and `MutationRoot`; shared light types (`LoreEntrySummary`, `LoreEntrySummaryPage`) in `lore_assistant.rs` per contracts/graphql.md

**Checkpoint**: `cargo test -p thunderforge-mcp` and the reach tests pass.

## Phase 3: User Story 1 - Read an entry by id (P1) 🎯 MVP

**Goal**: `loreEntryById(worldId, id)` returns the entry as the caller sees it.
**Independent test**: ids from other tools read back; hidden, deleted, foreign and made-up ids all answer null; a player's read leaves out secrets.

- [x] T008 [US1] Test first in `S/graphql/lore_assistant_tests.rs`: a Game Master reads every field of contracts' `LoreEntryText` (content, aliases, tags, imagery, field values, dates, map pin) and no `renderedHtml`; a player reads the body without an unseen `:::secret`; hidden, deleted, another world's and made-up ids answer `null` alike; a non-member is refused as for any world read
- [x] T009 [US1] Implement `loreEntryById` and `LoreEntryText` in `S/graphql/lore_assistant.rs` (load in world, moderation filter, `retain_visible_lore`, `SecretSight::content`, aliases, tags, dates, pin), tag `@mcp(world:read)`, doc comment written for an assistant; add (`loreEntryById`, `id`) to `TOOL_NOT_REACHING`
- [x] T010 [US1] Run `cargo sqlx prepare` for the new queries and commit `.sqlx/`

## Phase 4: User Story 2 - Light search (P1)

**Goal**: `searchLoreEntries` pages light hits; `searchLore` leaves the assistant surface.
**Independent test**: 25 matches with 10 KB bodies: page 1 of 20 and page 2 of 5, nothing repeated, no body.

- [x] T011 [US2] Test first in `S/graphql/lore_assistant_tests.rs`: paging over 25 long matches (20 + 5, order `updated_at DESC, id DESC`, no repeats), more than 50 matches all reachable, a player's search skips hidden entries and entries found only inside unseen secrets, title-only hits excerpt the opening, empty query answers an empty page, `first` capped at 50
- [x] T012 [US2] Create `S/graphql/lore_assistant_page.rs`: opaque keyset cursors and the chunked page filler shared by search and the index (research R4); split the candidate query of `search_lore_impl` in `S/graphql/lore_destination.rs` so both callers use it, the web app's search unchanged (its existing tests in `S/graphql/lore_destination_tests.rs` stay green, FR-013)
- [x] T013 [US2] Implement `searchLoreEntries` in `S/graphql/lore_assistant.rs`, tagged `world:read`
- [x] T014 [US2] Remove `@mcp` from `searchLore` in `S/graphql/queries/lore.rs` (its doc comment names `searchLoreEntries`) and add it to `NOT_EXPOSED` with a new reason in `S/graphql/mcp_surface_tables.rs`

## Phase 5: User Story 3 - Edit in place (P1)

**Goal**: `editLoreEntry` applies exact replacements against a base revision, saved as one revision.
**Independent test**: one replacement in a 20 KB entry makes one revision differing only there; stale base, missing and ambiguous text are refused and save nothing.

- [x] T015 [P] [US3] Test first in `S/graphql/lore_assistant_text_tests.rs`: the pure replacement function applies in order, refuses empty, missing (position) and ambiguous (position, count) text, allows a later replacement to match inserted text, reports no-ops
- [x] T016 [US3] Test first in `S/graphql/lore_assistant_edit_tests.rs`: success makes exactly one revision and answers id, new revision, `applied`, `saved: true`, no body; stale base → `CONFLICT` naming the current revision; missing/ambiguous → refused, entry and history unchanged; a player-editor's edit keeps an unseen secret byte for byte and cannot match inside it; an added `[[link]]` is indexed; paused world → `WORLD_PLAY_PAUSED`; a Viewer is refused; all no-ops → `saved: false`, no revision; an assistant call (with `McpCall` data) records provenance only when it saved
- [x] T017 [US3] Implement the replacement function in `S/graphql/lore_assistant_text.rs`
- [x] T018 [US3] Implement `editLoreEntry` (`EditLoreEntryInput`, `LoreReplacementInput`, `LoreEditResult`) in `S/graphql/lore_assistant_edit.rs` through `update_lore_entry_impl` (research R5), recording the assistant write in the resolver as `S/graphql/lore_relationships.rs` does; tag `@mcp(lore:write)` with no `writes`; add it to `WRITES_UNTAGGED` in `S/graphql/mcp_surface_tables.rs`
- [x] T019 [US3] Add `editLoreEntry` with its request to `GATED_LORE` in `S/graphql/play_pause_surface_gated_lore.rs`

## Phase 6: User Story 4 - Picture preview link (P1)

**Goal**: `imageCandidateLink(jobId)` mints a one-fetch, ten-minute link for the requester.
**Independent test**: fetch once without a cookie (bytes), again (404); other people, accepted, discarded, expired candidates refused.

- [x] T020 [US4] Migration `crates/thunderforge-server/migrations/202612191170010000_image_candidate_links.{up,down}.sql` per data-model.md (with `created_by`, `updated_by`)
- [x] T021 [US4] Test first in `S/image_generation/candidate_link_tests.rs`: the requester mints a link for a waiting candidate; another member, the Game Master and a site admin get `JOB_UNKNOWN`; no candidate yet / accepted / discarded / expired → `JOB_UNKNOWN`; the route serves the bytes with the image type and `private, no-store` once, then 404; an expired link 404; accepting after minting makes the link 404; a revoked connection's link 404; only the hash is stored
- [x] T022 [US4] Implement `S/image_generation/candidate_link.rs` (issue, claim, release, serve via `candidate::read`, `router()`, `ImageCandidateLinkMutation` tagged `images:generate`, absolute URL from the call's origin) and declare it in `S/image_generation/mod.rs`; merge the mutation into `MutationRoot` in `S/graphql.rs`
- [x] T023 [US4] Merge `candidate_link::router()` without a signed-in layer in `apps/thunderforge/src/main.rs`, beside the upload ticket route
- [x] T024 [US4] Classify `imageCandidateLink`: not world-scoped in `S/graphql/play_pause_surface_tables.rs`; `WRITES_UNTAGGED` in `S/graphql/mcp_surface_tables.rs`; `cargo sqlx prepare`

## Phase 7: User Story 5 - Light, filtered lore index (P1)

**Goal**: `loreEntryIndex` lists entries by imagery state, kind and parent, paged and light.
**Independent test**: each filter and combination lists exactly the matching entries a caller may see.

- [x] T025 [US5] Test first in `S/graphql/lore_assistant_tests.rs`: `NO_COVER`, `NO_LEAD`, `LEAD_WITHOUT_CAPTION`, kind, parent (direct children only) and combinations; no filter lists all; order `lower(title), id` with stable paging; a player's list leaves out hidden entries; items carry no body
- [x] T026 [US5] Implement `loreEntryIndex` and `LoreImageryGap` in `S/graphql/lore_assistant.rs` on `lore_assistant_page.rs`; add (`loreEntryIndex`, `parentId`) to `TOOL_NOT_REACHING`; `cargo sqlx prepare`

## Phase 8: User Story 6 - Batch read (P2)

- [x] T027 [US6] Test first in `S/graphql/lore_assistant_tests.rs`: 50 ids in one call in the order asked, duplicates once, unreadable (hidden, deleted, foreign, made-up) in `notFound` alike, 51 ids → `TOO_MANY_IDS`, alias counts right
- [x] T028 [US6] Implement `loreEntriesByIds` and `LoreEntryBatch` in `S/graphql/lore_assistant.rs`; add (`loreEntriesByIds`, `ids`) to `TOOL_NOT_REACHING`; `cargo sqlx prepare`

## Phase 9: User Story 7 - Dry run (P2)

- [x] T029 [P] [US7] Test first in `S/graphql/lore_assistant_text_tests.rs`: the unified diff of two texts (headers, three lines of context, empty when equal) and the links a change adds
- [x] T030 [US7] Test first in `S/graphql/lore_assistant_edit_tests.rs`: a dry run answers the diff and added links (resolved id/title, broken) and saves nothing (no revision, event, provenance); refused exactly as the real edit for stale base, missing, ambiguous, Viewer, paused; never shows an unseen secret
- [x] T031 [US7] Implement the diff and added-link helpers in `S/graphql/lore_assistant_text.rs` and `dryRun` in `S/graphql/lore_assistant_edit.rs` (research R6, R7); fill `diff` and `addedLinks` on a save too

## Phase 10: User Story 8 - Revision comparison (P3)

- [x] T032 [US8] Test first in `S/graphql/lore_assistant_tests.rs`: first vs third revision, a revision vs current, two entries' revisions refused, a player's comparison leaves out unseen secrets on both sides, a hidden entry's revision is not found
- [x] T033 [US8] Implement `loreRevisionDiff` in `S/graphql/lore_assistant.rs`; add its two revision arguments to `TOOL_NOT_REACHING`; `cargo sqlx prepare`

## Phase 11: User Story 9 - Section read (P3)

- [x] T034 [P] [US9] Test first in `S/graphql/lore_assistant_text_tests.rs`: sections by text (case ignored) and by anchor, sub-sections included up to the next same-or-higher heading, anchors equal to the rendered page's (`h-…`, duplicates made unique), headings in code ignored, ambiguous text refused with anchors, not found lists headings
- [x] T035 [US9] Test first in `S/graphql/lore_assistant_tests.rs`: `loreEntrySection` through GraphQL, including a heading inside an unseen secret not found and not listed for a player
- [x] T036 [US9] Implement the section finder in `S/graphql/lore_assistant_text.rs` (comrak with the renderer's options, research R9) and `loreEntrySection` in `S/graphql/lore_assistant.rs`; add (`loreEntrySection`, `loreEntryId`) to `TOOL_NOT_REACHING`

## Phase 12: Light answers (C2, C3), surfaces and polish

- [x] T037 Test first in `S/mcp/executor_tests.rs` (or a new `S/mcp/light_answers_tests.rs`): through the MCP executor, `updateLoreEntry`, `createLoreEntry` and `linkLoreMention` answer without `content`/`renderedHtml`; `loreEntryRelationships`' `other` and `loreUnlinkedMentions`' `sourceEntry` come back light; `loreEntry` still carries `content`
- [x] T038 Mark `content` and `renderedHtml` of `LoreEntry` with `@mcpBody` in `S/graphql/types_lore.rs` (FR-042, FR-043)
- [x] T039 [P] Descriptions (FR-032): `loreEntry`, `worldLoreEntries`, `loreEntryRevisions` in `S/graphql/queries/lore.rs`, `updateLoreEntry` in `S/graphql/mutations_lore.rs`, `imageGenerationJob` in `S/image_generation/graphql.rs` each point to the new tool
- [x] T040 Tool count 145 → 152 with a comment line for spec 117 in `apps/thunderforge/src/mcp_mount.rs`; run the merged-schema tests (`mcp_mount`, `mcp_surface_tests`, `play_pause_surface_tests` in `apps/thunderforge`)
- [x] T041 Player-leak sweep in `S/mcp/player_leak_tests.rs` covers the new reads: candidate values for `id`, `ids`, `fromRevisionId`, `toRevisionId`, `heading`, `query` aimed at the hidden entry; run it with `S/graphql/lore_secret_leak_tests.rs`
- [x] T042 [P] `docs/guides/ai-assistants.md`: the new tools, for people connecting an assistant (find, read, edit, check a picture)
- [x] T043 E2E `apps/web/e2e/assistants-lore-tools.spec.ts` (assistants slice): search page under the default cap, read by id, index with no cover, batch, dry run then save, revision diff, section, and a player's connection seeing nothing hidden
- [x] T044 E2E `apps/web/e2e/image-generation-assistant-link.spec.ts` (image-generation slice): mint, fetch without cookie (200 image), refetch (404), after accepting → `JOB_UNKNOWN`
- [x] T045 Proof: run `pnpm e2e:assistants` for `assistants-lore-tools` and `pnpm e2e:image-generation` for `image-generation-assistant-link` with `--record-durations`, grep logs for ✘, record result and wall time here
  - 2026-12-17: `pnpm e2e:assistants --record-durations` 27 passed, 0 failed, 0 skipped, 10.3 min; `pnpm e2e:image-generation --record-durations` 25 passed, 0 failed, 0 skipped, 12.2 min. No ✘.
- [x] T046 Run `scripts/check-file-length.sh`, `cargo clippy -p thunderforge-server -p thunderforge-mcp` (no new warnings) and `cargo fmt`

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. US1 first (MVP); US2 needs the page module
  (T012), which US5 reuses; US3 → US7 (dry run extends the edit); US8
  reuses US7's diff helper; US4, US6 and US9 are independent of the rest.
- Phase 12's T037-T038 depend only on Phase 2 (T004); T040-T041 come after
  every new field exists.

## Parallel Opportunities

- T003 and T005 (different crates); T015, T029 and T034 (pure functions in
  one test file, written together before their implementations); T039 and
  T042 (docs and comments).
- Cargo runs are never parallel (shared RAM): one heavy run at a time.

## Implementation Strategy

MVP is US1 (read by id): with it an assistant already needs no database to
read. Then the P1 stories in order (search, edit, picture link, index),
each committed when its tests pass, then P2 and P3, then the light answers
and the surfaces. Commit after each story, signed, with explicit paths.
