# Tasks: Actors Gallery

**Input**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: written first, as this repository asks. `S` is
`crates/thunderforge-server/src`, `W` is `apps/web/src`.

Two parts, each with its own gate, pull request and merge.

## Phase 1: Setup

- [X] T001 Commit the spec, plan and ADR in `specs/132-actors-gallery/` and `docs/adrs/20261231-132-actor_conversion.md`
- [X] T002 Add the `actors-gallery` slice to `scripts/e2e/slices.json` and its scripts to `package.json`

## Phase 2: Foundational (part 1)

- [X] T003 [P] Manifest block `actor_summary` with tests in `crates/thunderforge-pack-system-spec/src/actor_summary.rs`, `actor_summary_tests.rs`, `lib.rs`
- [X] T004 Declare it in `packs/systems/{dnd5e,cypher_system,genie,basic-game-system}/system.json`; declare Cypher's type, descriptor, focus and tier in its `data_types`
- [X] T005 Read level, class, race and type from a sheet, with tests, in `crates/thunderforge-pack-system-spec/src/actor_summary.rs`
- [X] T006 `actorsGallery` with a fixed number of queries, visibility tests (hidden NPC, moderated actor, player's view) and a query-count or pool-of-one test, in `S/graphql/queries/actors_gallery.rs`
- [X] T007 Assistant exposure, id mapping, play-pause class, budget and SDL: `S/mcp/reach.rs`, `S/graphql/play_pause_surface_gated.rs`, `apps/thunderforge/schema.graphql`, `.sqlx/`
- [X] T008 [P] The reusable `Gallery` (sections, groups, grid, table, portraits, selection, empty state) with fixtures and tests in `packages/ui/src/gallery/`

## Phase 3: User Story 2, convert (P1), server first

**Goal**: conversion that can't cross a pick. **Independent test**: convert
there and back; nothing else changed; 100 races leave no held NPC.

- [X] T009 [US2] Failing tests for every row of the contract's `convertActor` table, unchanged content, legacy claim, `updateActor`'s route, pool of one and 100 races against claim and assignment, in `S/graphql/mutations_actor_conversion_tests.rs`
- [X] T010 [US2] Lock the actor row in claim, assign and offer, and set `updated_at` there and on unclaim, in `S/graphql/mutations_actor_claims.rs`, `mutations_actor_claims_relation.rs`
- [X] T011 [US2] `convertActor` in `S/graphql/mutations_actor_conversion.rs`; `updateActor` uses it and sets `updated_at`, in `S/graphql/mutations_actors.rs`
- [X] T012 [US2] Expose `convertActor` to assistants, gate it while paused, refresh `.sqlx/` and the SDL

## Phase 4: User Story 1, find the unassigned character (P1)

**Goal**: Actors replaces NPCs. **Independent test**: open Actors, one tap,
open an unassigned character.

- [X] T013 [P] [US1] API client `W/api/actorsGallery.ts` with tests
- [X] T014 [P] [US1] Rename the area and redirect old addresses, with tests: `W/layouts/world-frame/worldAreas.ts`, `W/pages/world/destinations/oldCompendiumAddress.ts`, `W/routes/{AppRoutes,pageLoaders}.ts*`, `W/telemetry/routes.ts`, `W/pages/world/destinations/CompendiumPreviews.tsx`, settings and overview labels
- [X] T015 [US1] The page with sections, cards, table, quick choices, live refresh and states in `W/pages/world/actors/`
- [X] T016 [US1] Card menu and dialogs: convert, give to a player, offer, show or hide, preview, portrait, build look; bestiary, quick NPC and new actor in the header, in `W/pages/world/actors/`
- [X] T017 [US1] Link the party's characters in `W/pages/world/overview/PartyStrip.tsx`
- [X] T018 [US1] The actor's edit form uses the conversion dialog instead of its checkbox, in `W/pages/world/actor/ActorDetailPage.tsx`
- [X] T019 [US1] Remove what the gallery replaces: `W/pages/world/compendium/NpcCompendiumTab.tsx`, `W/pages/world/destinations/NpcsPage.tsx`, dead `NpcCatalog` and `NpcRoster`

## Phase 5: User Story 4, a player looks (P1)

**Independent test**: as a player no hidden NPC shows by any route.

- [X] T020 [US4] Leak tests over gallery, count, address, events and assistant answers in `S/graphql/queries/actors_gallery_tests.rs`, `S/mcp/player_leak_tests.rs`
- [X] T021 [US4] The player's page: copy, no Game Master actions, in `W/pages/world/actors/`

## Phase 6: User Story 3, narrow it down (P2)

**Independent test**: combine, reload, same result.

- [X] T022 [P] [US3] Filter, sort, search, counts and address model with tests, including 200 actors in under 200 ms, in `W/pages/world/actors/actorsFilter.ts`
- [X] T023 [US3] Filter buttons, phone sheet, chips and the remembered view and portraits in `W/pages/world/actors/`

## Phase 7: Part 1 gate

- [X] T024 [P] Demo backend for the new query and mutations in `apps/demo/src/backend/`, with `apps/demo/e2e/`
- [X] T025 [P] Guides: `docs/guides/{world-pages,characters-for-your-players,ai-assistants,objectives}.md`
- [X] T045 Telemetry: route name for Actors, and a test that no name, search text or filter value leaves, in `W/telemetry/` and `S/graphql/`
- [X] T026 E2E: `apps/web/e2e/actors-gallery.spec.ts`, with accessibility at desktop and phone; update the specs that used the NPCs page
- [X] T027 Run the slice, its neighbours and the demo's spec; record results here
  - 2026-12-31: the slice, its neighbours and every other spec the change
    touched (24 specs, 2 shards): 96 passed, 5 failed. All five were specs
    still describing the old page or tool list; corrected and rerun: 14 passed,
    then `actor-art` alone 3 passed. Demo: 69 passed.
- [X] T028 Finished screens, desktop and phone, to the owner's vote
- [X] T029 Up to date with main, `make ci` on the final commit, push, pull request, merge, each approved by the owner (pull request #66)

## Phase 8: User Story 5, say where someone belongs (P2, part 2)

**Independent test**: set, filter, sort; a player who may not read the entry
sees nothing.

- [X] T030 [US5] Migration `crates/thunderforge-server/migrations/*_actor_affiliations.{up,down}.sql`
- [X] T031 [US5] Failing tests for the rules in contracts/graphql.md, part 2, in `S/actor_affiliations/tests.rs`
- [X] T032 [US5] Store, readable view and `setActorsAffiliation` in `S/actor_affiliations/`, `S/graphql/mutations_actor_affiliations.rs`; add both to the gallery and `WorldActor`
- [X] T033 [US5] Export and copies in `S/users/export_content_pg.rs`, `S/collections/{copy_pg,rescue}.rs`, `S/graphql/mutations_actor_shares.rs`, with leak tests
- [X] T034 [US5] Assistant tools, SDL, `.sqlx/`, play-pause class
- [X] T035 [US5] Field with lore suggestions, cards, columns, filters, sort, groups, search and setting several at once in `W/pages/world/actors/`

## Phase 9: User Story 6, a player's own character (P2, part 2)

- [X] T036 [US6] Tests: a player sets both on the character they hold, and nothing on any other, in `S/actor_affiliations/tests.rs`
- [X] T037 [US6] The two fields on the actor's page in `W/pages/world/actor/`

## Phase 10: User Story 7, who lives there (P3, part 2)

- [X] T038 [US7] `actorsOfLoreEntry` with leak tests in `S/graphql/queries/`
- [X] T039 [US7] "Who lives here" and "Members" on the lore page in `W/pages/world/lore/`

## Phase 11: Part 2 gate

- [X] T040 [P] Demo and guides for home towns and factions
- [X] T041 E2E: `apps/web/e2e/actors-gallery-belonging.spec.ts`; run the slice, its neighbours and the demo; record results here
  - 2026-12-31: the slice, 2 shards: 25 passed, 2 failed, both mistakes in
    the new spec. Its rerun with `assistants-read` and `lore-wiki-structure`:
    4 passed, 1 failed on a real defect (a press on the dialog's button was
    lost while the lore list was open). Fixed; the spec: 2 passed.
    Demo: 69 passed.
- [X] T042 Finished screens to the owner's vote
- [ ] T043 `make ci` on the final commit, push, pull request, merge, each approved by the owner
- [ ] T044 Remove merged local branches; report what is left

## Dependencies

- Phase 2 before all. T009–T012 before T016 and T018.
- US1 needs T006 and T008. US4 and US3 build on US1's page.
- Part 2 starts after T029. US6 and US7 need T032.

## Parallel examples

- T003 and T008; T013 and T014; T024 and T025.

## Strategy

The smallest useful slice is US1 with US4: the unassigned character can be
found and nothing leaks. US2's server work comes before the screens that call
it. Part 1 merges on its own.
