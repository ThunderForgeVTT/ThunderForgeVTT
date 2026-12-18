---
description: "Tasks for spec 113, lore that links itself"
---

# Tasks: Lore That Links Itself

**Input**: `specs/113-lore-linking/spec.md`, [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Included. Constitution VI requires the feature's own slice, and the leak guarantees (FR-031, SC-004) are only credible with tests.

`S` = `crates/thunderforge-server/src`, `M` = `crates/thunderforge-server/migrations`, `W` = `apps/web/src`, `E` = `apps/web/e2e`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 link as you write, US2 link the whole world, US3 relationships, US4 wiki import

---

## Phase 1: Setup

- [x] T001 Add the `lore-linking` slice to `scripts/e2e/slices.json`: own `lore-linking-`; neighbours `lore-wiki.spec.ts` (aliases, unlinked mentions, previews it extends), `lore-wiki-structure.spec.ts` (backlinks and upkeep page), `lore-secrets.spec.ts` (secret blocks never leak through links), `lore-infobox.spec.ts` (kinds the graph filters by), `world-views-reveals.spec.ts` (the subscription filter seam); `paths` for `S/lore_events.rs`, `S/markdown/mentions.rs`, `S/graphql/lore_{autolink,link_proposals,relationships,import}*.rs`, `W/api/loreLinking.ts`, the new `W/pages/world/lore/` files and `specs/113-lore-linking/**`. Add `e2e:lore-linking` and `e2e:lore-linking:integration` (`node ./scripts/e2e-parallel.mjs --shards=1 --slice=lore-linking`) to the root `package.json`. The pre-commit e2e-slices check must pass.

---

## Phase 2: Foundational (blocks every story)

**Purpose**: the schema, the shared mention finder, and the lore world event that closes research R1's gap (lore saves made in the app reach no other member today).

- [x] T002 Migration `M/202612181000010000_lore_linking.{up,down}.sql`: `worlds.lore_auto_link`, `world_lore_auto_links` (with `created_by`), `world_lore_link_refusals` exactly as data-model.md §1.
- [x] T003 [P] Migration `M/202612181000020000_lore_relationships.{up,down}.sql`: `world_lore_relationship_types`, `world_lore_relationships` with their checks and indexes (data-model.md §2).
- [x] T004 [P] Migration `M/202612181000030000_lore_import_sources.{up,down}.sql`: `world_lore_import_sources` with `created_by`/`updated_by` (data-model.md §3).
- [x] T005 [P] Built-in relationship types as constants (`key`, `forward`, `reverse`, `both_ways`; research R6's table) in `crates/thunderforge-core/src/lore_relationships.rs`, exported from `crates/thunderforge-core/src/lib.rs`.
- [x] T006 Move `masked_ranges`, `unlinked_mentions`, `sentence_around`, `link_mention` and their tests unchanged from `S/graphql/lore_wiki.rs` to `S/markdown/mentions.rs` (+ `S/markdown/mentions_tests.rs`); `lore_wiki.rs` imports them. No behaviour change: `cargo test -p thunderforge-server --lib lore_wiki` stays green.
- [x] T007 Add `first_mentions(text, targets: &[(Uuid, Vec<String>)]) -> Vec<(Uuid, (usize, usize))>` to `S/markdown/mentions.rs`: one alternation over every target's names, longest first, first unlinked mention per target, names under three characters skipped; unit tests in `S/markdown/mentions_tests.rs` (first only, overlap "Mother Hesk"/"Hesk", inside code/link/fence, partial words).
- [x] T008 `EVENT_CODE_LORE_CHANGED = 46` with its doc comment (payloads per contracts/world-events.md) in `S/world_events.rs`; `lore_changed` in `S/telemetry/event_names.rs`.
- [x] T009 `S/lore_events.rs` (+ `S/lore_events_tests.rs`): `LoreChange::{Entry{id, gm_only}, Relationship{ids, gm_only}, World{gm_only}}`, `announce_lore_changed_pg(conn, world_id, change, caller)` (best-effort via `record_world_event_pg`), and `lore_event_reaches(state, watcher, world_id, payload)` implementing the delivery rules; tests assert payloads hold only ids and the flag.
- [x] T010 Deliver code 46 per watcher in `S/graphql/subscriptions.rs`, beside the assistant-write filter: runs-the-world receives all; `gmOnly: false` passes without a query; `gmOnly: true` entry/relationship only if `is_lore_visible_pg` holds for every id; `world` scope with `gmOnly: true` never reaches a player.
- [x] T011 Announce `LoreChange::Entry` after commit from every existing entry write: create, update, delete, restore revision and set hidden (`S/graphql/mutations_lore.rs`), move and tag add/remove (`S/graphql/mutations_lore_tree.rs`), alias add/remove and `linkLoreMention` (`S/graphql/lore_wiki.rs`), imagery (`S/graphql/lore_imagery.rs`) and kind (`S/graphql/lore_kinds.rs`). `gmOnly` = `hidden` after the write (before it, for delete). Never while holding a second connection.
- [x] T012 [P] `W/pages/world/lore/useLoreChanged.ts` (+ `__tests__/useLoreChanged.test.ts`): `isLoreNudge`, a `match` over scope and ids, subscription via `subscribeToWorldEvents` as `useObjectivesChanged` does, debounced to one call per 250 ms.
- [x] T013 Wire `useLoreChanged` into the existing lore reads so a save by another member shows without reload: `W/pages/world/lore/LoreEntryDetailPage.tsx` (its own id), `W/pages/world/lore/LoreDestinationPage.tsx` and `W/pages/world/lore/LoreBrowser.tsx` (any entry), `W/pages/world/lore/LoreWikiPanels.tsx` (upkeep).
- [x] T014 Server test in `S/lore_events_tests.rs`: a person's `updateLoreEntry` records one code-46 event with the entry id; a hidden entry's event reaches the GM and a revealed player but not another player; a deleted hidden entry's event reaches only the GM.
- [x] T015 Regenerate `apps/thunderforge/schema.graphql`, run `cargo sqlx prepare` for the server, and `node scripts/check-graphql-contract.mjs`.

**Checkpoint**: lore edits made in the app reach other members live; the finder and the tables exist.

---

## Phase 3: User Story 1 - Names become links as the Game Master writes (P1) 🎯 MVP

**Goal**: every save links the first mention of each eligible entry, undoable, behind a per-world switch.

**Independent Test**: spec US1's; quickstart scenario 1.

### Tests for User Story 1

- [x] T016 [P] [US1] `S/graphql/lore_autolink_tests.rs`: first mention only; no second link when already linked; hidden target never linked (in open text, a secret block, a hidden source); duplicate names, self, short names skipped; refusal honoured; setting off saves verbatim; over-size text saves unlinked with the note; an assistant save is linked and AI-marked; `autoLinks` rows dropped when the author edits the link.
- [x] T017 [P] [US1] `E/lore-linking-autolink.spec.ts`: quickstart scenario 1, including a second browser context that sees the new backlink without reloading.

### Implementation for User Story 1

- [x] T018 [US1] `S/graphql/lore_autolink.rs`: `eligible_targets(conn, world_id, source_id)` (not self, not hidden, not already linked by the source, not refused, names unique in the world and ≥ 3 characters; one query for titles and aliases), and `apply(conn, world_id, source_id, content) -> (content, Vec<AutoLink>)` using `first_mentions` and `[[words]]` (research R2).
- [x] T019 [US1] Call `lore_autolink::apply` inside the transaction of `create_lore_entry_impl` and `update_lore_entry_impl` in `S/graphql/mutations_lore.rs` when `worlds.lore_auto_link` is on, before the revision is written; insert `world_lore_auto_links` rows for the new revision; prune rows whose link is gone during the link rebuild (`S/markdown/links_pg.rs` caller). Keep `mutations_lore.rs` under 1000 lines by putting the helper calls in `lore_autolink.rs`.
- [x] T020 [US1] `LoreEntry.autoLinks` (editors only, with `madeInCurrentRevision`) and `undoLoreAutoLink` (Editor, conflict-checked, refusal insert, revision, announce) in `S/graphql/lore_autolink.rs`; `World.loreAutoLink` and `setLoreAutoLink` (runs the world; announce `World{gm_only: true}`); both writes call `refuse_if_paused_pg` (FR-032); `@mcp` tags per contracts/graphql.md.
- [x] T021 [US1] Leave refused pairs out of `loreUnlinkedMentions` in `S/graphql/lore_wiki.rs`.
- [x] T022 [P] [US1] `W/api/loreLinking.ts` and `W/types/lore.ts`: `getAutoLinks`, `undoLoreAutoLink`, `setLoreAutoLink`, the world's `loreAutoLink`.
- [x] T023 [US1] `W/pages/world/lore/LoreMarkdownEditor.tsx`: mark automatic links (decoration from `autoLinks`) with an undo control; after save, show "Linked N names" from the links this revision made.
- [x] T024 [US1] The setting switch (runs the world only) on the upkeep panel in `W/pages/world/lore/LoreWikiPanels.tsx`.
- [x] T025 [US1] MCP surface: add the new fields to `S/graphql/mcp_surface_tables.rs` and `S/graphql/play_pause_surface_gated.rs`; `targetEntryId` already maps in `S/mcp/reach.rs`.

**Checkpoint**: US1 works alone; `pnpm e2e:lore-linking` (autolink spec) green.

---

## Phase 4: User Story 2 - The Game Master links the whole world at once (P2)

**Goal**: one review of every proposal in a world, accept or reject in any grouping.

**Independent Test**: spec US2's; quickstart scenario 2.

### Tests for User Story 2

- [x] T026 [P] [US2] `S/graphql/lore_link_proposals_tests.rs`: grouping, eligibility identical to US1 (hidden, refused, first only), accept writes one revision per entry, reject records a refusal, `CHANGED_SINCE` leaves the entry alone but still records its rejections, runs regardless of the setting, refused to players, editors and character connections, one event per changed entry.
- [x] T027 [P] [US2] `E/lore-linking-proposals.spec.ts`: quickstart scenario 2.

### Implementation for User Story 2

- [x] T028 [US2] `S/graphql/lore_link_proposals.rs`: `loreLinkProposals(worldId)` and `applyLoreLinkProposals(worldId, decisions)` per research R5 and contracts/graphql.md, reusing `lore_autolink::eligible_targets` and `first_mentions`; one transaction per source entry, never two connections at once; `refuse_if_paused_pg` (FR-032); revisions AI-marked when an assistant calls.
- [x] T029 [US2] Add both fields to `S/graphql/mcp_surface_tables.rs` and `S/graphql/play_pause_surface_gated.rs`.
- [x] T030 [P] [US2] `getLoreLinkProposals`, `applyLoreLinkProposals` in `W/api/loreLinking.ts` and their records in `W/types/lore.ts`.
- [x] T031 [US2] `W/pages/world/lore/LoreLinkProposals.tsx`: "Link the whole world" on the upkeep page; groups by entry with the sentence and the name marked; accept/reject one, a group, or all; "changed since" reload; an empty-world message (US2 s7); shown only to whoever runs the world.

**Checkpoint**: US1 and US2 work independently.

---

## Phase 5: User Story 3 - Entries say how they are related (P3)

**Goal**: typed relationships with world types, a panel per entry, and a filterable graph.

**Independent Test**: spec US3's; quickstart scenario 3.

### Tests for User Story 3

- [x] T032 [P] [US3] `S/graphql/lore_relationships_tests.rs`: add/update/remove; reverse and both-ways wording; "child of" stored as reversed `parent_of`; duplicates and self refused; world type create, wording uniqueness across built-in and world types, rename, both-ways change refused while used, retire blocks new rows but keeps old ones editable, move with duplicates left and returned, delete refused while used; entry delete cascades; events per write with the right `gmOnly`.
- [x] T033 [P] [US3] `E/lore-linking-relationships.spec.ts`: quickstart scenario 3, as the GM and two players, including a live update in an open graph.

### Implementation for User Story 3

- [x] T034 [US3] `S/graphql/lore_relationships.rs` types: `worldLoreRelationshipTypes`, `createLoreRelationshipType`, `updateLoreRelationshipType`, `retireLoreRelationshipType`, `moveLoreRelationships`, `deleteLoreRelationshipType` (FR-035 to FR-039, research R6); every write calls `refuse_if_paused_pg` (FR-032); announce `World{gm_only: false}` (and `Relationship` per moved row).
- [x] T035 [US3] Relationships in `S/graphql/lore_relationships.rs`: `addLoreRelationship`, `updateLoreRelationship`, `removeLoreRelationship`, `loreEntryRelationships`, `worldLoreGraph` with reader filtering through `S/auth/lore_visibility.rs` and `gm_only` (FR-016, research R7); `via_assistant_write_id` set through `S/mcp/provenance.rs`; every write calls `refuse_if_paused_pg` (FR-032); announce `Relationship`. Split into `lore_relationship_types.rs` if the file passes 800 lines.
- [x] T036 [US3] MCP: `relationshipId`, `typeId`, `fromTypeId` id kinds in `S/mcp/reach.rs` (a new `IdKind::LoreRelationship`, `IdKind::LoreRelationshipType`, and `world_of` for each); fields in `S/graphql/mcp_surface_tables.rs` and `S/graphql/play_pause_surface_gated.rs`; tool count in `apps/thunderforge/src/mcp_mount.rs`.
- [x] T037 [P] [US3] Relationship and type calls and records in `W/api/loreLinking.ts` and `W/types/lore.ts`.
- [x] T038 [P] [US3] `W/pages/world/lore/loreGraphLayout.ts` (+ `__tests__/loreGraphLayout.test.ts`): deterministic seeded force layout (same input, same positions), 300 nodes under 500 ms.
- [x] T039 [US3] `W/pages/world/lore/LoreRelationshipsPanel.tsx` on `LoreEntryDetailPage.tsx`: grouped by type, both directions, add (type picker with both wordings, entry picker, note, GM-only for whoever runs the world), edit note, remove; refetch on `useLoreChanged` for its id.
- [x] T040 [US3] `W/pages/world/lore/LoreRelationshipTypes.tsx`, modelled on `LoreKinds.tsx`: create, rename, both-ways (disabled while used), retire/restore, move, delete.
- [x] T041 [US3] `W/pages/world/lore/LoreGraphPage.tsx` with filters by kind and type, clear-all, pan and zoom, open-entry on a node, and the list view; route `/world/:worldId/lore/graph` lazily in `W/routes/pageLoaders.ts` and `W/routes/AppRoutes.tsx`; a link to it from `LoreDestinationPage.tsx`.
- [x] T042 [US3] Add the graph page, relationships panel and type manager to the layout suite: `apps/web/e2e-layout/routes.ts` and its mock data under `apps/web/e2e-layout/mock/`.

**Checkpoint**: US3 works alone; relationships appear live for every member who may see them.

---

## Phase 6: User Story 4 - A wiki arrives with its connections (P4)

**Goal**: the assistant tools import a Wiki.js export in about one call per page, and re-runs update only what nobody edited.

**Independent Test**: spec US4's; quickstart scenario 4.

### Tests for User Story 4

- [x] T043 [P] [US4] `S/graphql/lore_import_tests.rs`: `importLorePage` creates with tree, tags, aliases, kind, hidden in one call; parent by path; alias clash reported not fatal; re-run `UPDATED` only while `current_revision_id = imported_revision_id`, `SKIPPED_EDITED` with the last editor otherwise (including after auto-linking or Story 2); `TITLE_CLASH` writes nothing; `UNCHANGED`; `resolveImportedLoreLinks` rewrites `/en/a/b`, `/a/b#x` and unknown paths, moves `imported_revision_id`, reports unresolved; `importSessionRecap` with the same outcomes; an image uploaded by ticket placed as `![](url)` renders for a member.
- [x] T044 [P] [US4] Fixture Wiki.js export in `E/fixtures/wikijs/`: about 12 hand-written pages (folders, front matter with tags and `published: false`, an alias line, page links including a broken one and an anchor, two images, two session notes, a "Relations" section), plus `E/fixtures/wikijs/generate.mjs`, which deterministically derives at least 100 more pages from them (renamed copies cross-linking each other, with tags, aliases, an image on every other page and a stated relationship on every fifth) for SC-006.
- [x] T045 [US4] `E/assistants-lore-linking.spec.ts` (assistants slice): quickstart scenario 4 on the generated ≥ 100-page export, asserting every page, tag, alias, image, session note and stated relationship is present and every link between existing pages resolved (SC-006), and counting the MCP calls the import makes: at most 5 per page on average (SC-007); plus proposals and a relationship through the tools, and a character connection refused.

### Implementation for User Story 4

- [x] T046 [US4] Path rewriting in `S/markdown/mentions.rs` (or `S/markdown/import_paths.rs` if clearer): normalise a Wiki.js path (strip locale prefix, `#anchor`, trailing `/`) and rewrite Markdown links whose target is a known path into `[[Title|text]]`, unknown ones into `[[Segment Title|text]]`; unit tests beside it.
- [x] T047 [US4] `S/graphql/lore_import.rs`: `importLorePage`, `importSessionRecap`, `resolveImportedLoreLinks`, `loreImportSource` per research R9 and contracts/graphql.md, through the existing create/update/alias/tag/kind/recap functions (so auto-linking, events and the pause refusal of FR-032 apply); write `world_lore_import_sources` with `updated_by` on re-runs; AI-marked.
- [x] T048 [US4] MCP surface for the four fields in `S/graphql/mcp_surface_tables.rs`, `S/graphql/play_pause_surface_gated.rs`, and the tool count in `apps/thunderforge/src/mcp_mount.rs`.
- [x] T049 [US4] "Bringing in a wiki" in `docs/guides/ai-assistants.md`: what carries over and what does not; the order (pages parents first, images by ticket replacing references with the returned `url`, `resolveImportedLoreLinks`, stated relationships only, recaps, then "Link the whole world"); re-run behaviour.

**Checkpoint**: all four stories work independently.

---

## Phase 7: Polish & Cross-Cutting

- [x] T050 [P] `S/graphql/lore_linking_leak_tests.rs`: the SC-004 leak test in quickstart.md across autoLinks, proposals, previews, relationships, graph, types, import answers, events and a player's assistant.
- [x] T051 [P] `docs/guides/world-pages.md`: linking as you write and its switch, undo, "Link the whole world", relationships, world types and the graph.
- [x] T052 Run `cargo clippy -p thunderforge-server -p thunderforge-core -p thunderforge-mcp -p thunderforge --all-targets -- -D warnings`, `pnpm --filter @thunderforge/web exec tsc --noEmit`, the targeted tests in quickstart.md, sqlx prepare and its offline check, and `node scripts/check-graphql-contract.mjs`; fix what they report in this feature's code only.
- [ ] T053 Exercise US1-US3 in a running dev instance (`pnpm dev` with the dev server), as the GM and a player in two windows.
- [x] T054 Run `pnpm e2e:layout` for the new pages in both themes at six widths.
- [x] T055 Proof: run `pnpm e2e:lore-linking` and `pnpm e2e:assistants` alone with `--record-durations`, grep the logs for ✘, and record the results and wall times here.
- [x] T056 Run `pnpm verify` and fix what it reports in the code this feature added only.

---

## Dependencies & Execution Order

- **Setup (T001)** first.
- **Foundational (T002-T015)** blocks every story. T002-T005 in parallel; T006 before T007; T008 before T009 before T010, T011, T014; T012 before T013; T015 last.
- **US1 (T016-T025)**: after Foundational.
- **US2 (T026-T031)**: after Foundational; reuses `eligible_targets` from T018, so starts after T018 even if US1's UI is unfinished.
- **US3 (T032-T042)**: after Foundational; independent of US1 and US2.
- **US4 (T043-T049)**: after Foundational; `addLoreRelationship` (T035) needed only for stated relationships in T045.
- **Polish (T050-T056)** after the stories it covers.

### Parallel opportunities

- Foundational: T003, T004, T005 together; T012 beside the server work.
- US1: T016, T017, T022 together.
- US2: T026, T027, T030 together.
- US3: T032, T033, T037, T038 together; T039-T041 after T037.
- US4: T043, T044 together; T046 beside them.
- Different stories can proceed in parallel after Foundational; US2 waits only for T018.

## Parallel Example: User Story 3

```text
Task: "S/graphql/lore_relationships_tests.rs (T032)"
Task: "E/lore-linking-relationships.spec.ts (T033)"
Task: "W/api/loreLinking.ts relationship calls (T037)"
Task: "W/pages/world/lore/loreGraphLayout.ts and its test (T038)"
```

## Implementation Strategy

### MVP

Setup + Foundational + US1. That alone closes the event gap for all lore
and makes every new save linked; prove it with the autolink spec in
`pnpm e2e:lore-linking`.

### Incremental delivery

1. Foundational: lore is live for every member.
2. US1: names link as people write.
3. US2: the backlog of unlinked lore is fixed in one review.
4. US3: relationships and the graph.
5. US4: wiki import, then the guides and the proof.

## Notes

- Commit after each task or logical group, staging explicit paths.
- No file over 1000 lines; split resolver modules before they reach it.
- Never acquire a second pool connection while holding one (spec 109).

## As built

- T020: `loreAutoLinks(loreEntryId)` and `loreAutoLink(worldId)` are root
  queries, not fields on `LoreEntry` and `World`, so assistants get them as
  tools; contracts/graphql.md says so.
- T023: the links made for you are a **Linked for you** panel beside the
  editor (`LoreAutoLinks.tsx`), each with its undo, not decorations inside
  CodeMirror; the save status says "Linked N names."
- T024: the switch sits on the lore page beside **Link the whole world**
  (`LoreDestinationPage.tsx`), not in `LoreWikiPanels.tsx`.
- T022/T030/T037: the records live in `W/api/loreLinking.ts`, not
  `W/types/lore.ts`.
- T048: writing tools with no content id in their answer are listed with a
  reason in `WRITES_UNTAGGED` (`S/graphql/mcp_surface_tables.rs`).
- T044: the generator is `E/fixtures/wikijs/generate.ts`, not `.mjs`:
  Playwright loads specs as CommonJS, where `import.meta` does not exist.
- T053 is left to the coordinator (a person in two windows).

## Proof (2026-12-17, this checkout's own stack)

- `pnpm e2e:lore-linking --record-durations`: 13 passed, 0 failed, 2.5 min.
  It needed two fixes. `lore-wiki-structure.spec.ts` (spec 108) now turns
  linking as you write off for its world, because FR-001 and FR-002 link
  "Mother Hesk pours." on save, and that scenario tests spec 108's manual
  tools. The relationships spec answers its two rename prompts in turn.
- `pnpm e2e:assistants --record-durations`: 24 passed, 2 failed, 12.9 min.
  The two failures were `assistants-read.spec.ts`'s list of read tools,
  which now has this feature's seven. After that change the spec passes
  alone (2 passed). The wiki import (`assistants-lore-linking.spec.ts`)
  brought in 120 pages in 262 accepted calls (2.2 a page, SC-007's budget
  is 5) and took 4.2 min. Spec 107's per-connection limit of 60 calls a
  minute sets that pace: the client waited out 228 refusals.
- Layout, full grid (six widths, both themes, every content set and role)
  for `/world/:id/lore`, `/world/:id/lore/:slug/view` and
  `/world/:id/lore/graph`: all pass, components 181 passed. The run found
  two problems, both fixed. The demo had no answers for this feature's
  reads, so a "not part of the demo" toast covered its banner. The graph
  was `role="img"` with focusable nodes, and names at its edges ran off
  the drawing.
- `pnpm verify`: all 22 checks passed. Clippy on the four crates with
  `-D warnings` is clean.

## Import allowance (owner decision, 2026-12-17; FR-040)

- The import tools have their own allowance per connection, 300 calls a
  minute in bursts of 50, in `S/mcp/rate.rs` (`ToolLimits`). Every other
  tool keeps spec 107's 60 a minute, and neither class spends the other's.
  Unit tests: `import_tools_have_their_own_larger_allowance` and
  `only_the_wiki_import_tools_are_imports`.
- `loreAutoLinks` now says "not found" for an entry the reader may not see,
  as every other read of an entry does; spec 107's player-leak guard
  caught it answering `[]` for a hidden id.
- The wiki import (`assistants-lore-linking.spec.ts`) alone: 120 pages in
  262 calls, 1.4 min (it was 4.2). The client waited 67 times, all on the
  ordinary allowance, for the image tickets and relationships.
- `pnpm e2e:assistants --record-durations`: 26 passed, 0 failed, 9.5 min
  (wall 577 s), recorded in `scripts/e2e/slice-durations.json`.
