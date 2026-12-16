# Tasks: Lore as a Wiki, Read Like a Book

**Input**: Design documents from `specs/108-lore-wiki/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/graphql.md

**Tests**: Requested. The constitution (VI) asks for every story to be proven by its own slice, and FR-028 needs a leak test.

`S` = `crates/thunderforge-server/src`, `W` = `apps/web/src`, `D` = `apps/demo/src/backend`.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [X] T001 Add the `lore` e2e slice's new spec files and new web paths to `scripts/e2e/slices.json` (`lore-book`, `lore-wiki-structure`, `lore-infobox`, `lore-secrets`, `lore-time-place` under `own: ["lore-"]`; paths `pages/world/lore/**` already covered; add `S/markdown/blocks.rs`, `S/lore_kinds.rs`, `S/graphql/lore_*.rs`).

---

## Phase 2: Foundational (blocks every story)

- [X] T002 Create `S/markdown/blocks.rs`: split content into segments (plain, `:::letter|notice|handout`, `:::secret <key>`), assign missing secret keys on save, and `content_for_reader(content, can_see_secret: impl Fn(&str) -> bool) -> String`. Unit tests in `S/markdown/blocks_tests.rs`: nesting refused, an unterminated document is plain text but an unterminated secret runs to the end (a typo never publishes a secret), keys stable across saves, stripping leaves no marker, and a save by a writer who could not see a secret keeps it (`keep_unseen_secrets`).
- [X] T003 Render through blocks in `S/graphql/queries/lore.rs::render_lore_content`: render kept segments with the existing pipeline, wrap documents in `<aside class="lore-doc lore-doc-{kind}" data-doc="{n}">`, wrap visible secrets in `<div class="lore-secret" data-secret="{key}">` for those who run the world; allow these classes and attributes in the ammonia settings (`S/markdown/mod.rs`); give headings ids (comrak `header_ids`). Until US4, no secret is visible to players (secret blocks are stripped for anyone not running the world).
- [X] T004 Route every reader-facing text through `content_for_reader`: `GraphQLLoreEntry.content` and `renderedHtml` (`S/graphql/types_lore.rs`), revisions' `contentMarkdown`/`renderedHtml`, `searchLore` matches and excerpts (`S/graphql/lore_destination.rs`), the demo's `renderLore` (`D/lore.ts`). Leak test `S/graphql/lore_secret_leak_tests.rs` asserting no secret word for a player in any of them.

**Checkpoint**: documents render; secrets are the Game Master's alone everywhere.

---

## Phase 3: User Story 1 — An entry opens like the page of a book (P1) 🎯 MVP

**Goal**: cover with focal point, lead image with caption, drop cap, document blocks, cover thumbnails everywhere.

**Independent Test**: spec US1.

### Tests

- [X] T005 [P] [US1] Server tests in `S/graphql/lore_imagery_tests.rs`: set, replace and clear a cover and lead; refuse an asset from another entry; focal point clamped to 0–1; caption length; a player who may not see the entry gets 404 at `/lore-assets/{id}` for its cover.
- [X] T006 [P] [US1] e2e `apps/web/e2e/lore-book.spec.ts`: upload a cover, set the focal point, add a lead image and caption, switch on the drop cap, write a notice, open on a phone viewport and check the focal point is inside the crop; read as a player; check the thumbnail on `/world/:id/lore` and in search.

### Implementation

- [X] T007 [US1] Migration `2026-12-15-100001-0000_lore_imagery` (data-model US1); regenerate `S/schema.rs`.
- [X] T008 [US1] `S/graphql/lore_imagery.rs`: `setLoreEntryImagery` (editor permission, same-entry asset check, not while paused), tagged `lore:write`/`lore_entry`; `cover`, `lead`, `dropCap` on `GraphQLLoreEntry`.
- [X] T009 [P] [US1] `W/api/lore.ts`, `W/types/lore.ts`: imagery fields on every entry query; `setLoreEntryImagery`.
- [X] T010 [P] [US1] `W/pages/world/lore/LoreCover.tsx`: the banner (focal point as `object-position`, fade to page in both themes, text never waits for the image) and `LoreThumb` for lists.
- [X] T011 [US1] `W/pages/world/lore/LoreImageryEditor.tsx` on the edit page: upload cover and lead (existing `uploadLoreImage`), click or drag to set the focal point with a live phone-width preview, caption, drop-cap switch, clear buttons.
- [X] T012 [US1] `LoreEntryDetailPage.tsx`: cover over the title, lead image floated beside the first paragraph (above it under the narrow breakpoint), drop cap via CSS on the first paragraph only when it is text; document block styles (letter, notice, handout) and a "Show on its own" view in `LoreMarkdownRenderer.scss`/`LoreDocumentView.tsx`.
- [X] T013 [US1] Thumbnails in `LoreBrowser.tsx`, `LoreSearch.tsx`, `LorePreview.tsx`.
- [X] T014 [US1] Editor help: the `:::letter`/`:::notice`/`:::handout` snippets in `LoreMarkdownEditor.tsx`'s toolbar or completions.
- [X] T015 [US1] Demo: `D/handlers/lore.ts` answers `cover`, `lead`, `dropCap`; the `the-grassy-path` fixture gains a cover, a lead image with caption, a drop cap and a notice.
- [ ] T016 [US1] Layout: run the full grid for `/world/:id/lore` and `/world/:id/lore/:slug/view` (both roles) and fix what it finds.

---

## Phase 4: User Story 2 — Lore works like a wiki (P2)

**Goal**: contents, breadcrumbs and neighbours, child list, red links and the wanted list, aliases, previews, unlinked mentions, indexes, random, upkeep.

### Tests

- [X] T017 [P] [US2] Server tests `S/graphql/lore_wiki_tests.rs`: alias uniqueness and title clash; an alias link resolves; a red link renders as `lore-link-missing` for an editor and plain words for a player; wanted list re-resolves (an alias removes a title); upkeep lists orphans, stale drafts, duplicates, Game Master only; mentions skip links, code and partial words; `linkLoreMention` writes a revision and refuses a stale revision; previews refuse an entry the reader may not see and carry no secret words.
- [X] T018 [P] [US2] e2e `apps/web/e2e/lore-wiki-structure.spec.ts`.

### Implementation

- [X] T019 [US2] Migration `2026-12-15-100002-0000_lore_aliases`; schema.
- [X] T020 [US2] `S/markdown/links.rs`: aliases in `resolve_title` (after lore titles); unresolved links render `<a class="lore-link-missing" data-title>` when the reader may create entries.
- [X] T021 [US2] `S/graphql/lore_wiki.rs`: `addLoreAlias`, `removeLoreAlias`, `aliases`, `loreLinkPreview`, `loreUpkeep`, `loreUnlinkedMentions`, `linkLoreMention`; MCP tags per research R11; reach kinds for `aliasId`, `sourceEntryId`, `targetEntryId` in `S/mcp/reach.rs`.
- [X] T022 [P] [US2] `W/pages/world/lore/LoreTableOfContents.tsx`: from rendered headings, sticky beside the text on wide screens, collapsed on narrow, scroll-spied.
- [X] T023 [P] [US2] Breadcrumbs, previous/next and "In this section" on the detail page, from `loreTree.ts`.
- [X] T024 [P] [US2] `W/pages/world/lore/LoreLinkPreview.tsx`: hover (and press-and-hold) preview of `a.lore-link` to lore entries.
- [X] T025 [US2] Red links in `LoreMarkdownRenderer.tsx`: clicking `a.lore-link-missing` creates the entry (title filled, filed under the current entry by default) and opens its editor.
- [X] T026 [US2] A–Z index and random entry in `W/pages/world/lore/LoreIndexes.tsx` (`LoreAtoZ`), on the lore page under the browser; per-tag indexes are the browser's existing `?tag=` view. (Built as a panel, not a separate route: one page holds every index.)
- [X] T027 [US2] Upkeep for the Game Master in `LoreIndexes.tsx` (`LoreUpkeepPanel`) on the lore page: wanted, unconnected, stale drafts, duplicate titles; each list shown only when it has something.
- [X] T028 [US2] Aliases and unlinked mentions on the edit page (`LoreOrganisationPanel.tsx` or a new `LoreAliasesPanel.tsx`).
- [ ] T029 [US2] Demo handlers and routes in `apps/web/e2e-layout/routes.ts`; layout grid for the new pages.

---

## Phase 5: User Story 3 — The facts at a glance (P3)

### Tests

- [x] T030 [P] [US3] Server tests `S/graphql/lore_kinds_tests.rs`: built-ins present; custom kind CRUD; a removed field's value kept; Game-Master-only field absent for a player; links in fields counted (backlinks, wanted).
- [x] T031 [P] [US3] e2e `apps/web/e2e/lore-infobox.spec.ts`.

### Implementation

- [x] T032 [US3] Migration `2026-12-15-100003-0000_lore_kinds`; schema.
- [x] T033 [US3] `S/lore_kinds.rs` (built-ins) and `S/graphql/lore_kinds.rs`: `worldLoreKinds`, `createLoreKind`, `updateLoreKind`, `deleteLoreKind`, `setLoreEntryKind`, `kind` and `infobox` on the entry; links in field values saved with the entry's links; MCP tags and reach (`updateLoreKind`/`deleteLoreKind` bare `id`).
- [x] T034 [P] [US3] `W/pages/world/lore/LoreInfobox.tsx` (side panel; above the text when narrow, with the contents) and its editor on the edit page.
- [x] T035 [P] [US3] `LoreKindsEditor` in `W/pages/world/lore/LoreKinds.tsx`, on the lore page for the Game Master, for custom kinds.
- [x] T036 [US3] Kind index with a field filter (`LoreKindIndex` in `LoreKinds.tsx`, on the lore page).
- [ ] T037 [US3] Demo and layout. (Demo done; layout rides with T016/T029.)

---

## Phase 6: User Story 4 — Secrets kept inside an entry (P4)

### Tests

- [x] T038 [P] [US4] Extend `S/graphql/lore_secret_leak_tests.rs`: reveal to one character, to all, withdraw; every surface (content, rendered, revisions, search, previews, backlinks, linkedFrom, wanted, mentions, MCP read as a character) for the two players; the reveal log. (Built: words and backlinks per reader through one, all, withdraw; the log; a secret's reveal never shows its entry; private notes. The GM-only upkeep, wanted and mentions lists need no filter.)
- [x] T039 [P] [US4] e2e `apps/web/e2e/lore-secrets.spec.ts`.

### Implementation

- [x] T040 [US4] Migration `2026-12-15-100004-0000_lore_secrets`; schema.
- [x] T041 [US4] `S/auth/reveals.rs` and `S/graphql/reveals.rs`: `LORE_SECRET` target with a secret key; the reveal log; `content_for_reader` decides per reader from reveals.
- [x] T042 [US4] Links carry `secret_key`; backlinks, `linkedFrom`, wanted and orphans filter on it.
- [x] T043 [US4] `S/graphql/lore_secrets.rs`: `secrets` (Game Master), `myNote`, `setMyLoreNote` (MCP tag).
- [x] T044 [P] [US4] `W/pages/world/lore/LoreSecretsPanel.tsx`: each secret's excerpt, reveal to all or to characters, withdraw, the log; secret blocks visibly marked for the Game Master in the entry.
- [x] T045 [P] [US4] `LoreNote` in `W/pages/world/lore/LoreSecretsPanel.tsx`: a player's private note.
- [ ] T046 [US4] Editor: a `:::secret` snippet; demo and layout. (Snippet from US1 and demo done; layout rides with T016/T029.)

---

## Phase 7: User Story 5 — Time and place (P5)

### Tests

- [ ] T047 [P] [US5] Server tests `S/graphql/lore_time_place_tests.rs`: calendar validation and default; dates (end ≥ start, month needs year); pins only for visible entries; recaps' links set "last came up" and respect visibility. (Calendar, dates and pins done; recaps open.)
- [ ] T048 [P] [US5] e2e `apps/web/e2e/lore-time-place.spec.ts`. (Calendar, timeline and pins done; recaps open.)

### Implementation

- [ ] T049 [US5] Migration `2026-12-15-100005-0000_lore_time_and_place`; schema; `world_lore_links.source_session_recap_id`. (Calendar, dates and pins in this migration; recaps get their own.)
- [ ] T050 [US5] `S/graphql/lore_time_place.rs`: calendar, dates, pins, recaps, `lastCameUpIn`; MCP tags and reach (recap bare `id`). (Calendar, dates, pins and `worldLorePins` done; `removeLoreMapPin` not a tool until `content:delete`; recaps open.)
- [x] T051 [P] [US5] Calendar editor (on the timeline page, `LoreTimelinePage.tsx`) and the date fields on the edit page (`LoreTimeAndPlace.tsx`).
- [x] T052 [P] [US5] `W/pages/world/lore/LoreTimelinePage.tsx` at `/world/:id/lore/timeline`.
- [x] T053 [P] [US5] Pins on `WorldMapViewer.tsx` (markers in the full-size map, a list of places under the preview, open the entry; place a pin from an entry's edit page).
- [ ] T054 [P] [US5] `W/pages/world/lore/LoreRecapsPage.tsx` at `/world/:id/lore/recaps`, and "Last came up" on the entry.
- [ ] T055 [US5] Demo and layout.

---

## Phase 8: Polish

- [ ] T056 MCP: tool count and surface tables (`mcp_surface_tables.rs`, `apps/thunderforge/src/mcp_mount.rs`), reach honesty ids for the new kinds, the guide `docs/guides/ai-assistants.md`.
- [ ] T057 User guide `docs/guides/lore.md`: covers and lead images, documents, the wiki tools, kinds, secrets, the calendar, pins and recaps.
- [ ] T058 Batch-end gate: file length, `make lint`, server and app tests for the touched modules, `node scripts/check-graphql-contract.mjs --schema`, web unit tests, the layout grid for every lore route, `pnpm e2e:lore` on one shard; record results here.
- [ ] T059 `make gc`.

---

## Dependencies

- Phase 2 blocks every story (US4 builds on its stripping; US1's documents need its rendering).
- US1 → US2 (thumbnails in previews and lists) → US3 (kind indexes reuse the index page) → US4 → US5. Each story is shippable on its own once its predecessors are in.
- Within a story: migration → server → web → demo/layout → e2e.

## Parallel examples

- US1: T009, T010 in parallel once T008's shapes are fixed; T005 and T006 written alongside.
- US2: T022, T023, T024 in parallel (separate components).

## Implementation strategy

Ship US1 first (the owner's first ask) to vtt-dev, then each story in
turn. Commit per task group; land per story on `108-lore-wiki-on-main`
after the story's slice passes.
