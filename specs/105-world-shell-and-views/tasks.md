# Tasks: A World You Can Find Your Way Around

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md) (R1–R13), [data-model.md](data-model.md), [contracts/graphql.md](contracts/graphql.md), [quickstart.md](quickstart.md)

**Tests**: Required. FR-029 asks for an e2e proof per story, and SC-004
asks for automated leak tests per kind. Server visibility is
test-first.

**Paths**:
- Server paths are relative to `crates/thunderforge-server/src/`, and
  migrations to `crates/thunderforge-server/migrations/`.
- Web paths are relative to `apps/web/src/`, and e2e specs to
  `apps/web/e2e/`.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Add the `world-views` slice to `scripts/e2e/slices.json`. It owns the prefix `world-views-`. Neighbours and their seams, per plan.md: lore-wiki, world-navigation, world-overview, players-section, actor-claim, session-notes, world-appearance, world-compendium. Paths: every file in plan.md's tree. Standalone: `pnpm -F @thunderforge/ui test:layout`. Move `apps/web/src/pages/world/WorldSectionsPage.tsx` out of the `compendium` slice's paths. Add `e2e:world-views`, `e2e:world-views:standalone` and `e2e:world-views:integration` to the root `package.json`. `node scripts/verify.mjs` e2e-slices must pass.
- [x] T002 [P] Create empty spec files `apps/web/e2e/world-views-{frame,lore,homes,reveals,links,compendium,look,previews}.spec.ts`, each with a `test.describe` and one `test.fixme` naming its story, so the slice resolves.

---

## Phase 2: Foundational (blocks every story)

**Purpose**: the migrations, the `Viewer`, the visibility functions with
reveals, and the notes guard.

- [x] T003 Migration `2026-12-12-100000-0000_world_views_worlds`:
  - add `worlds.players_recap`, `players_recap_updated_at` and `link_previews`;
  - copy `session_notes` into `players_recap` where it is not null;
  - `down.sql` drops the three columns.
- [x] T004 Migration `2026-12-12-100001-0000_lore_hidden_and_reveals`: `world_lore_entries.hidden` and `world_reveals`, with the checks, the unique `NULLS NOT DISTINCT` constraint and the indexes in data-model.md.
- [x] T005 Migration `2026-12-12-100002-0000_link_sources`: `world_lore_links` gets a nullable `source_lore_entry_id`, the columns `source_actor_id`, `source_item_id`, `source_scene_id` and `target_scene_id`, `'scene'` added to the `target_kind` check, the exactly-one-source check, and indexes.
- [x] T006 Migration `2026-12-12-100003-0000_world_images`: the `world_images` table from data-model.md.
- [x] T007 Run `make migrate` and regenerate `schema.rs` with `diesel print-schema` using the pinned 2.3.13 CLI. Update the Diesel models in the server's `models` for the new and changed columns. Fix compile errors from the now-nullable `source_lore_entry_id` (`graphql/mutations_lore.rs` `replace_lore_links`, `queries/lore.rs` backlink queries).
- [x] T008 Write failing tests in `auth/viewer_tests.rs` for:
  - a GM with `X-Tf-View-As: <member>` reads as that member;
  - a non-GM's header is ignored;
  - a header naming a non-member is ignored;
  - every mutation under view-as is refused.
- [x] T009 Implement `auth/viewer.rs`:
  - `Viewer { user_id, acting_user_id, runs_world, view_as: bool }`;
  - `viewer_for(ctx, conn, world_id)`, which reads the header from the request context;
  - `refuse_if_viewing_as(ctx)`, called from a mutation guard registered in the schema builder;
  - pass the header from the Axum GraphQL handler into the async-graphql request data.
- [x] T010 Write failing tests in `auth/lore_visibility_tests.rs`. A player sees:
  - every non-hidden entry;
  - a hidden entry revealed to the party;
  - a hidden entry revealed to an actor they hold;
  - a hidden entry where they have a permission row.

  A player does not see a hidden entry revealed to another character. The GM sees all.
- [x] T011 Implement `auth/lore_visibility.rs` with `lore_visible_to(conn, viewer, entry)`, `retain_visible_lore(conn, viewer, world, entries)`, and `require_lore_visible`, which answers "not found".
- [x] T012 Write failing tests in `auth/npc_visibility.rs` tests: a hidden NPC revealed to the party, or to a held actor, becomes visible; once withdrawn it is not. Then extend `held_in_world`/`retain_visible_actors`/`require_actor_visible` to count reveals and take a `Viewer`.
- [x] T013 Make every existing lore read go through `retain_visible_lore`/`require_lore_visible` with the `Viewer`:
  - `worldLoreEntries`, `loreEntry`, `loreLinkTargets` and `loreEntryRevisions` in `graphql/queries/lore.rs`;
  - `linkedFrom` in `graphql/types_lore.rs`;
  - `/lore-assets` in `assets_serve/lore.rs`.

  Hidden answers "not found".
- [x] T014 Notes guard: make `GraphQLWorld.session_notes` (`graphql/types.rs:69`) resolve to null unless the viewer runs the world. Add the fields `playersRecap`, `playersRecapUpdatedAt` and `linkPreviews`. Add a test in `graphql/` covering a player, a GM, and a GM viewing as a player.
- [x] T015 Regenerate `apps/thunderforge/schema.graphql` (`node scripts/check-graphql-contract.mjs --fix`) and run `cargo test -p thunderforge-server lore_visibility viewer npc_visibility`.
- [x] T016 [P] ADR `docs/adrs/20261212-1xx-viewer-and-view-as.md` (R6) and ADR `docs/adrs/20261212-1xx-lore-visibility-and-reveals.md` (R4), following the numbering in `docs/adrs/`.

**Checkpoint**: the server decides visibility for lore and NPCs through
one `Viewer`. Commit, and ask the owner to push.

---

## Phase 3: User Story 1 — the world stays around you (P1) 🎯 MVP

**Goal**: one frame around every world page (FR-001 to FR-005).

**Independent test**: `world-views-frame.spec.ts`: home → lore entry →
actor → item. The nav node keeps its identity, the right area is marked,
and Back restores the scroll position. Run at 1280 and 390 px.

- [x] T017 [P] [US1] Extract the rail and phone strip from `packages/ui/src/section-stream/SectionStream.tsx` (:428-492) into `packages/ui/src/section-nav/SectionNav.tsx`:
  - props `items`, `groups`, `activeKey`, `onSelect(key, event)`, `renderLink`, `navLabel`, `navTestId`, `toggleTestId`, `collapseStorageKey`, `header?`;
  - keep every test id and class name so existing specs still match.
- [x] T018 [US1] `SectionStream` uses `SectionNav` internally (no visible change) and gains `externalNav` mode: no nav, `onActiveChange(id)`, and a `handle` ref exposing `jumpTo(id)`. Run `pnpm -F @thunderforge/ui test:layout` and `section-stream.spec.ts`; both must stay green.
- [x] T019 [P] [US1] `packages/ui/src/section-nav/SectionNav.fixtures.tsx`: ordinary, stress (long labels, 14 items, two groups) and collapsed. Register it with the ui layout harness.
- [x] T020 [US1] `layouts/world-frame/worldAreas.ts`: `worldAreas({ role, isGm, managesContent, playerSections })` returns the nav entries, grouped:
  - GM: Home sections, Lore, NPCs, Items, Abilities, Books, Scenes, Players; Admin: Brought, Settings.
  - Player: My character, Party, People I've met, What I know, What I carry, then Lore, NPCs, Items, Abilities, Books, Scenes.

  Write unit tests in `worldAreas.test.ts`, including "Settings never for a player".
- [x] T021 [US1] `layouts/world-frame/WorldNavContext.tsx`: the context `{ activeKey, setActiveFromStream, registerStream(handle) }`, and `areaForPath(pathname)`, which marks Lore for `/lore/*`, NPCs and Players for `/actor/*` depending on whether the actor is an NPC, Items for `/item/*`, and so on. Unit-test `areaForPath`.
- [x] T022 [US1] `layouts/world-frame/WorldFrameHeader.tsx`: the world icon (US7 slot, nothing when unset), the name, a short description, Play / "Resume in {scene}", and `PlayPausedBanner`. Move these from `WorldSectionsPage.tsx:364-425`.
- [x] T023 [US1] `layouts/world-frame/WorldFrame.tsx`:
  - loads the world (`useKnownWorld`), the role (`useWorldRole`) and the claim gate;
  - renders `WorldAppearance` › `SectionNav` + `WorldFrameHeader` + `<Outlet/>`;
  - nav selection on the home calls the stream's `jumpTo`, and elsewhere navigates;
  - restores the home's scroll position on Back, using a `sessionStorage` key per world and the `SectionStream` address.
- [x] T024 [US1] Restructure `routes/AppRoutes.tsx` so that `/world/:id` is a layout route with element `<WorldFrame/>`:
  - **index:** `WorldHome`, keeping the stream addresses `scenes`, `players`, `compendium` and `settings/system` as children that render the home.
  - **Moved as children, paths unchanged:** `actor/*`, `lore/*`, `item/*`, `ability/*`, `scenes/:sceneId`, `actor-select`, `collections`, `compendium/npc|item/*`, `paused`.
  - **Left outside the frame:** `play` and `join`.
  - `apps/web/e2e-layout/routes.test.ts` must pass.
- [x] T025 [US1] Make `pages/world/WorldSectionsPage.tsx` the frame's home (`pages/world/home/WorldHome.tsx`): its header now lives in the frame and it uses `SectionStream externalNav`. Remove `layouts/world-layout/WorldSectionShell.tsx` and `WorldSidebarNav.tsx`; `SceneDetailRoutePage` now relies on the frame. Make `ActorDetailPage`, `LoreEntryDetailPage`, `ItemDetailPage`, `AbilityDetailPage` and `ActorSelectionPage` drop their own `Container`/`WorldAppearance` wrappers where the frame now gives them.
- [x] T026 [US1] Write `world-views-frame.spec.ts` covering US1 scenarios 1–4:
  - for the identity check, mark the nav element with `data-frame-mount` set from a `useRef` counter and assert it is unchanged after three navigations;
  - Back restores `scrollY` within 8 px.

  Run: `pnpm e2e:world-views:integration -- world-views-frame`.
- [x] T027 [US1] Run the neighbours `world-navigation`, `world-overview` and `world-appearance` and fix whatever the frame moved. Then add every world route still missing to `apps/web/e2e-layout/routes.ts` and run `pnpm e2e:layout` (quick tier). Done 2026-12-14: `world-navigation`, `world-overview` and `world-appearance` pass; the layout route table covers every world route (`routes.test.ts`).

**Checkpoint**: commit, then ask the owner to push.

---

## Phase 4: User Story 2 — lore has a home (P1)

**Goal**: FR-006 to FR-012.

**Independent test**: `world-views-lore.spec.ts`.

- [x] T028 [US2] Server: `searchLore(worldId, query)` in `graphql/queries/lore.rs`:
  - case-insensitive match on title and content, limited to visible entries, 50 at most;
  - each hit carries a 160-character excerpt around the first match, with Markdown stripped.

  Tests: a player never gets a hidden entry's hit, and its excerpt never appears.
- [x] T029 [US2] Server: `loreEntry(worldId, slug)` accepts a UUID (lookup by id) or a slug. Make `markdown/links.rs` render hrefs as `/world/{w}/lore/{entryId}/view`. Add tests.
- [x] T030 [US2] Server: `setLoreEntryHidden` (GM), and `createLoreEntry` input `hidden`. Expose `hidden` on `LoreEntry`. Run the contract `--fix`.
- [x] T031 [P] [US2] `api/lore.ts` + `types/lore.ts`: `searchLore`, `setLoreEntryHidden`, the `hidden` field, and `getLoreEntry` by id.
- [x] T032 [US2] `pages/world/lore/LoreBrowser.tsx`:
  - a tree from `loreTree.ts`, one level open at a time, with expand state in the URL `?open=`;
  - tag chips from the visible entries;
  - "Recently changed" (8).
  - Test ids `lore-destination-tree`, `lore-tag-filter`, `lore-recent`.
- [x] T033 [US2] `pages/world/lore/LoreSearch.tsx`: debounced at 250 ms, results with excerpts, test id `lore-search`.
- [x] T034 [US2] `pages/world/lore/LoreDestinationPage.tsx`: a map slot (filled by US7), the search, the browser, and a GM "New entry" with a "Hidden (draft)" checkbox. Route it at `/world/:id/lore` inside the frame.
- [x] T035 [US2] Opaque addresses: `LoreEntryDetailPage` opened by a slug calls `navigate(idUrl, { replace: true })`. Every in-app link to lore uses the id (grep `lore/${` in `apps/web/src`).
- [x] T036 [US2] Turn the home's lore section into a preview: up to six recent visible entries, the visible count, and "All lore →". Remove the old `LoreCompendiumTab` as a section; the destination replaces it.
- [x] T037 [US2] Write `world-views-lore.spec.ts` covering US2 scenarios 1–6 and FR-011, seeding a player and a hidden entry with a tag of its own. Run it, then the neighbour `lore-wiki.spec.ts`. Add `/world/:id/lore` (GM and player) to `apps/web/e2e-layout/routes.ts` and run `pnpm e2e:layout`.

**Checkpoint**: Phase 2 (the MVP: frame + lore). Commit, and ask the owner
to push.

---

## Phase 5: User Story 7 — a world that looks like itself (P2)

**Goal**: FR-030 to FR-036.

**Independent test**: `world-views-look.spec.ts` + `world-views-previews.spec.ts`.

- [x] T038 [US7] Server `graphql/mutations_world_images.rs`:
  - `uploadWorldImage(worldId, role, file)` (GM, refused while paused, like lore images), transcoding with `storage/transcode.rs`;
  - per-role maximum dimensions (icon 512, header and background 2048, map 4096), a 256 px thumbnail, the 25 MiB cap, and width and height recorded;
  - a replace inserts the new row first, then deletes the old row and its objects;
  - `removeWorldImage`.
- [x] T039 [US7] Server `assets_serve/world.rs`: `/world-assets/{id}` and `/{id}/thumb`, ranged and member-gated. Icon and header are public when `link_previews` is on. Write tests for a member, a stranger with previews off (404), a stranger with previews on (icon and header 200, map and background 404).
- [x] T040 [US7] Server: `World.images` resolver and `setWorldLinkPreviews` (GM). Run the contract `--fix`.
- [x] T041 [US7] Server `static_files/world_preview.rs`:
  - for HTML GETs under `/world/{uuid}`, when `link_previews` is on, rewrite `og:title`, `og:description` (200 characters) and `og:image` (absolute URL to the header, else the icon), HTML-escaped;
  - otherwise serve byte-identical `index.html`;
  - always send `X-Robots-Tag: noindex, nofollow` on `/world/*`.

  Tests: previews off and an unknown world are identical to the plain response; previews on, the tags are correct, and a script in the name comes out escaped.
- [x] T042 [P] [US7] `api/worldImages.ts` and `api/world.ts` `setWorldLinkPreviews`. Use `postGraphQLMultipart`.
- [x] T043 [US7] `pages/world/settings/WorldLookCard.tsx`: four slots (preview, upload, remove) modelled on `actor/ActorImageryPanel.tsx`, plus the link-preview switch with a plain sentence on what it shares. Mount it in `WorldSystemSettingsSection.tsx` for the GM.
- [x] T044 [US7] The frame shows the icon and header: the header image is a banner behind the name, cropped and with a scrim, and only the name strip on phones. Add `layouts/world-frame/WorldBackdrop.tsx`, a fixed background layer under the frame, with the page surface at 88% over it in both themes.
- [x] T045 [US7] `pages/world/lore/WorldMapViewer.tsx`: the map leads the lore page; it opens full-size in a dialog with wheel/pinch zoom and pan (CSS transform), and keyboard `+`/`-`/`0`.
- [x] T046 [US7] Write `world-views-look.spec.ts` covering US7 scenarios 1–4, plus `world-views-previews.spec.ts` covering scenarios 5–6 and FR-036, which fetches the raw HTML with `request.get` and checks the headers. Run both and the neighbour `world-appearance`. Add a world with all four images to the layout mock fixtures, and run `pnpm e2e:layout` in both themes.

**Checkpoint**: commit, and ask the owner to push.

---

## Phase 6: User Story 3 — two homes (P2)

**Goal**: FR-013 to FR-018 and FR-016a.

**Independent test**: `world-views-homes.spec.ts`.

- [x] T047 [US3] Server: `myCharacters(worldId)`, the PCs the viewer holds with the claim first. Also `updateWorldPlayersRecap` (GM; sets `players_recap_updated_at`) and `playersRecapHtml`, rendered by the lore renderer per reader. Add tests and run the contract `--fix`.
- [x] T048 [P] [US3] `api/worldViews.ts`: `getMyCharacters`, `updatePlayersRecap`. `hooks/usePlayerFocus.ts`: the focused actor, using `localStorage` `tf:world-focus:{worldId}` and falling back to the claim.
- [x] T049 [US3] `pages/world/home/buildGmSections.tsx`, moving the current `WorldSections` list:
  - **Overview:** next session, a Play/resume card, the GM's own notes, and the players' recap editor.
  - **Scenes, Players (roster + claims), NPCs (preview), Lore:** preview plus "Drafts", which are the hidden entries.
  - **Brought, Settings:** in the admin group.
- [x] T050 [US3] `pages/world/home/PlayersRecapPanel.tsx`: the GM edits it (reusing the `SessionNotesPanel` editor); players read `playersRecapHtml` with its "written …" date, or "No recap yet; last played {date}". Relabel the GM's `SessionNotesPanel` as "Your notes (only you see these)".
- [x] T051 [US3] `pages/world/home/PlayerCharacterCard.tsx`: portrait, name, key stats from the pack's sheet summary when one exists, "Open sheet", and a switcher when the player has more than one character. With no character, a card leading to `actor-select`.
- [x] T052 [US3] `pages/world/home/buildPlayerSections.tsx`, in this order:
  - **My character:** the card plus the recap.
  - **Party:** the other PCs, which link out.
  - **People I've met:** US4 fills it; until then, the NPCs visible to players.
  - **What I know:** US4 fills it; until then, the lore preview.
  - **What I carry:** `actorInventory` of the focus, with links.

  `WorldHome` picks the GM or player sections by `isGm`. Feed the player sections into `worldAreas` (T020).
- [x] T053 [US3] View-as:
  - `hooks/useViewAs.ts` keeps the state per world in `sessionStorage`, and `api/graphqlClient.ts` adds `X-Tf-View-As` while it is set;
  - `pages/world/home/ViewAsControl.tsx` (GM home, Players section) offers "See as …" with a member select;
  - a banner across the frame reads "Seeing {name}'s view, changes are off · The board is not covered · Back to my view".
- [x] T054 [US3] Write `world-views-homes.spec.ts` covering US3 scenarios 1–6, FR-016a and the notes guard (quickstart 5). Run it and the neighbours `players-section`, `actor-claim` and `session-notes`, updating the latter for the new labels. Add player-home routes to `e2e-layout/routes.ts` (player role, a mock with a focus PC), and run `pnpm e2e:layout`.

**Checkpoint**: commit, and ask the owner to push.

---

## Phase 7: User Story 4 — a player's world is about their character (P2)

**Goal**: FR-019 to FR-021.

**Independent test**: `world-views-reveals.spec.ts`.

- [x] T055 [US4] Server `graphql/mutations_reveals.rs`:
  - `reveal(worldId, target, targetId, toActorIds)`: GM; an empty or absent `toActorIds` means the party; idempotent;
  - `withdrawReveal`;
  - `LoreEntry.shownTo`, and the same on `WorldActor` (GM only, empty otherwise).

  Tests: party reveal, per-character secret, withdraw, a non-GM refused.
- [x] T056 [US4] Server `graphql/queries/reveals.rs` (built in `graphql/reveals.rs` beside the mutations): `actorKnowledge(worldId, actorId)` returns `met`, `knows` and `secretIds`, and requires that the viewer holds the actor or runs the world. Run the contract `--fix`.
- [x] T057 [P] [US4] `api/reveals.ts`, `types/reveals.ts`. Built as `api/reveals.ts` with its types beside it.
- [x] T058 [US4] `pages/world/reveals/RevealControl.tsx` (GM), placed on the lore entry page, the NPC/actor page (in a new panel component, keeping `ActorDetailPage.tsx` under 1000 lines) and the lore destination's rows:
  - "Show the party" in one click;
  - "Show only…" with a PC multi-select;
  - the current reveals as chips with withdraw.
- [x] T059 [US4] `pages/world/reveals/KnowledgeList.tsx`: lists `met` and `knows` for the focus actor, marking secrets "only you". Wire it into the player home's "People I've met" and "What I know" (T052).
- [x] T060 [US4] Write `world-views-reveals.spec.ts` covering US4 scenarios 1–4 (GM plus two players, each in its own browser context), including the hidden NPC's address answering "not found" for the second player. Run it and `lore-wiki`.

**Checkpoint**: commit, and ask the owner to push.

---

## Phase 8: User Story 5 — everything links (P3)

**Goal**: FR-022 to FR-025 and FR-023a.

**Independent test**: `world-views-links.spec.ts`.

- [x] T061 [US5] Server `markdown/links.rs`:
  - `extract_and_resolve` takes the writer's `Viewer`; a target the writer may not see is stored `unresolved`;
  - `scene` becomes a target kind (titles are scene names);
  - `render` checks lore and NPC visibility per reader, and renders a dead link `lore-link-broken` only for readers who may edit the source, plain words otherwise;
  - change the three `viewer_is_dm = true` call sites in `graphql/mutations_lore.rs`.

  Tests: FR-023a, i.e. a player's link to a hidden entry is plain words for the GM too, and typing a hidden name yields the same output as typing nonsense.
- [x] T062 [US5] Server: a generalised `replace_links(conn, source, markdown, writer)` writes source rows for actor and item descriptions and scene summaries, called from the actor, item and scene update mutations. Add `descriptionHtml` on `WorldActor` and `Item`. Called from item create as well; `save_links` resolves in the writer's view and replaces the source's rows.
- [x] T063 [US5] Server: `Backlink` type and a `linkedFrom` resolver on lore, actor, item, ability and scene, returning sources of every kind and filtered by the reader's visibility of each source. Add `Item.carriedBy` (visible actors whose inventory holds it), `Scene.appearing` (visible actors with a token in the scene) and `WorldActor.carries`. Keep `loreLinkedFrom` and `linkedFromLore`, marked deprecated. Add tests and run the contract `--fix`. Built as `backlinks` (the lore entry's `linkedFrom` already returns entries, so the name stays theirs), plus a root `backlinks(worldId, kind, id)` the panel reads; the old fields are kept, not yet marked deprecated.
- [x] T064 [US5] Server: `loreLinkTargets` filters by the writer's view and adds scenes. The writer filter was already in place (R8); scenes added, hidden ones only for those who run the world.
- [x] T065 [P] [US5] `pages/world/links/LinkedFromPanel.tsx` (shared): backlinks grouped by kind, test id `linked-from`. Use it on the lore, actor, item, ability and scene pages, replacing the per-page cards (`lore-linked-from`, `actor-lore-linked-from`, `item-lore-linked-from`); keep those test ids on the wrapper for the neighbour specs. On the lore, item, ability and actor pages (the actor page keeps `ActorLorePanel` for lore, so its panel lists the other kinds); scenes have no page of their own yet.
- [x] T066 [US5] Render actor and item descriptions with `descriptionHtml` through `LoreMarkdownRenderer`, and edit them with the lore Markdown editor (with `[[` autocomplete), in new components to stay under the line cap. Add "Carried by" on items and "Appearing" on scenes. Descriptions render through `DescriptionText`; actor and item descriptions (the actor page, the item page and the item editor) edit with `DescriptionEditor`, the lore editor loaded on demand (its `loreEntryId` is optional now: without one, links and `[[` work and image upload does not); items show "Carried by"; scenes show "Appearing" and "Linked from" (`SceneLinks`).
- [x] T067 [US5] `pages/world/lore/LoreMarkdownRenderer.tsx`: intercept clicks on `a.lore-link` (left click, no modifier keys) and `navigate()`, so the frame stays.
- [x] T068 [US5] Write `world-views-links.spec.ts` covering US5 scenarios 1–4, FR-023a and the in-frame navigation. Run it and the neighbours `lore-wiki`, `world-links` and `players-section`. Green with `lore-wiki`, `world-links`, `players-section`.

**Checkpoint**: commit, and ask the owner to push.

---

## Phase 9: User Story 6 — compendium destinations (P3)

**Goal**: FR-026.

**Independent test**: `world-views-compendium.spec.ts`.

Done 2026-12-14. Items have no kind, so their page narrows by search and the abilities' page by kind (the system's types). The bare `/world/:id/compendium` and `?tab=npcs|items|abilities|books` open the kind's page; lore and "brought by players" stay home sections. Pages inside the frame load with an in-frame loader, and the frame preloads them while idle (spec 101 SC-001). Green: `world-views-compendium`, `world-compendium`, `world-navigation`, `world-views-frame`, `actor-ownership`, `npc-visibility`, `actor-share`, `lore-wiki`, `world-views-links`, `genie-npc-and-items`, `abilities-compendium`, `scene-management` (44 passed).

- [x] T069 [US6] `pages/world/destinations/{NpcsPage,ItemsPage,AbilitiesPage,BooksPage}.tsx`:
  - each wraps the existing compendium tab component (`compendium/CompendiumSections.tsx`) with a search, the kind filters it already supports, and an empty state with "Add" for those who may;
  - routes `/world/:id/{npcs,items,abilities,books}` inside the frame;
  - point `worldAreas` at them.
- [x] T070 [US6] Make the home's NPCs, items, abilities and books sections previews (six items plus "All … →"), and redirect `/world/:id/compendium?tab=X` to the destination.
- [x] T071 [US6] Write `world-views-compendium.spec.ts` covering US6 scenarios 1–2. Run it and `world-compendium`. Add the four routes, GM and player, to `e2e-layout/routes.ts`.

**Checkpoint**: commit, and ask the owner to push.

---

## Phase 10: Polish & cross-cutting

- [x] T072 [P] `docs/guides/world-pages.md`, for GMs and players: the frame, lore, hiding and showing, the two homes, see-as-player, links, the world's look, and link previews (what is shared, and that a world is never indexed).
- [x] T073 [P] Note in `specs/012-lore-wiki/spec.md` that FR-012a is now implemented (spec 105 T029/T035), and update the memory `project_lore_url_slugs_todo.md`.
- [x] T074 Run the layout suite's full grid on the new routes (`LAYOUT_SHARDS=4 LAYOUT_WORKERS=4 pnpm e2e:layout:full`); fix every new finding, and record none in `known-problems.json` (SC-006). Done 2026-12-14: 1,908 screens pass on 4 shards (from 425 failures on the first run). Fixed: the frame's world description (`title`), long words in rendered Markdown and the home previews (`overflow-wrap:anywhere`, `minmax(0,1fr)` columns), the world-look card's file inputs, NPC description cells (`title`), the player card's description, and contrast for the editor placeholder, the selected lore revision and the header's "Command center". The suite now skips nav entries that lead to a page of their own (`data-section-destination`) and goes back when an entry leaves the page. Two known problems this fixed are removed; none added.
- [x] T075 Run `pnpm e2e:world-views` in full and record the result here. Done 2026-12-14: 64 passed after updating `world-appearance` T103 for the compendium address now opening the NPCs page.
- [x] T076 Batch end, with the box free (message pcb-design, run under the watchdog): the full e2e suite (`node scripts/e2e-parallel.mjs`, 4 shards), then `LAYOUT_WORKERS=4 CARGO_BUILD_JOBS=6 make ci`. Record both results here, and send "gate done".
  - **Result (2026-12-14).** Full suite: 593 passed, 10 failed. Eight were this spec's own moves (fixed in `bf57c9b7`: the paused route outside the frame, the `brought` grouping, six specs measuring or finding the new shell). `two-factor-recovery` and `world-cache-isolated-adjudication` were flaky and passed on rerun. The 40 affected specs, rerun: 40/40.
  - `make ci`: the first run stopped at file length, because the walk entered an agent's worktree (fixed: `.claude/worktrees/` ignored, `74391294`). The second run stopped at `routes.test.ts`: nine world routes from specs 105 and 106 were missing from the telemetry templates (fixed, `41f1b8f1`). The third run passed all 21 checks; the lowest MemAvailable was 5.3 GB.
- [x] T077 Clean up: remove the `test.fixme` placeholders if any remain, and run the `gc` target.
  - No `test.fixme` remains under `apps/web/e2e`. `make gc` ran at batch end.

---

## Dependencies & order

- **Setup** (T001–T002), then **Foundational** (T003–T016), which blocks everything.
- **US1** (T017–T027), then **US2** (T028–T037). Together they are the MVP. US2 needs the frame for "inside the frame" and for the preview's link.
- **US7** (T038–T046) needs US1 (the header and icon slot) and US2 (the map slot).
- **US3** (T047–T054) needs US1. It is independent of US7.
- **US4** (T055–T060) needs Foundational (reveals) and US3 (the player home lists).
- **US5** (T061–T068) needs Foundational. T067 needs US1. Otherwise it is independent of US3, US4 and US7.
- **US6** (T069–T071) needs US1.
- **Polish** comes last.

Order of work, per the owner (all six straight through): Foundational → US1 → US2 → US7 → US3 → US4 → US5 → US6 → Polish.

## Parallel opportunities

- T016 (ADRs) alongside T008–T015.
- T017/T019 (packages/ui) alongside T020–T022 (app).
- The `[P]` client API tasks in each story (T031, T042, T048, T057, T065) alongside that story's server tasks once the contract is printed.
- Server and client halves of a story can go to two agents in separate worktrees. Merge before the story's e2e.

## Implementation strategy

- **MVP**: Phases 1–4 (frame + lore), pushed as soon as `world-views-frame` and `world-views-lore` are green with their neighbours.
- **Increments**: each later phase lands as one or more signed commits after its own spec and neighbours pass. The owner pushes (`! git push origin main`); GitHub runs are cancelled after each push.
- **Batch end**: the full suite and `make ci` run once, at T076.
