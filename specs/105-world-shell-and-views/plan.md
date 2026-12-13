# Implementation Plan: A World You Can Find Your Way Around

**Branch**: `105-world-shell-and-views` (work lands on `main`, signed, as phases go green) | **Date**: 2026-12-12 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/105-world-shell-and-views/spec.md`

## Summary

Give every world page one frame (header and navigation that stay mounted),
turn the scrolling home into previews that lead to destination pages
(lore first, then the compendium), split the home into a GM's and a
player's, record what the GM has shown players, make links work across
kinds and respect what their writer and reader may see, and let the GM
give the world its look (icon, header, background, map) with opt-in link
previews.

Technically:
- **Navigation:** a React Router layout route for `/world/:id/*`, plus a
  nav extracted from `SectionStream` into its own `@thunderforge/ui`
  component.
- **Visibility:** server-side functions taking a `Viewer` (which may be
  "see as player"), used by every read this spec touches.
- **Storage:** four additive migrations (worlds columns, lore `hidden`,
  `world_reveals`, links' new sources, `world_images`).
- **Previews:** a server HTML rewrite for link previews.

Research decisions are R1–R13 in [research.md](research.md).

## Technical Context

**Language/Version**: Rust (edition 2024, stable), TypeScript 5 / React 19

**Primary Dependencies**:
- Axum + async-graphql + Diesel (server)
- React Router, `@thunderforge/ui` (SectionStream, Radix-based primitives)
- `marked` + DOMPurify, only where already used

**Storage**: PostgreSQL (Diesel migrations); RustFS bucket `thunderforge-canvas-assets` for images under `worlds/`

**Testing**:
- `cargo test -p thunderforge-server`
- vitest (web units)
- Playwright: the `world-views-*` specs, the spec 104 layout suite, and the ui package's layout suite

**Target Platform**: Chromium (Constitution); 320–2560 px

**Project Type**: Web application (Rust server + React SPA)

**Performance Goals**:
- Moving between world pages shows the new page within 1 s, and the frame never unmounts (SC-003).
- Lore search answers within 1 s on 500 entries.

**Constraints**:
- **Visibility.** Decided on the server for every read (FR-027). A hidden thing answers "not found".
- **File length.** No tracked `.ts/.tsx/.rs` file over 1000 lines (`scripts/check-file-length.sh`). `ActorDetailPage.tsx` is at 945, so its additions go in new components.
- **Signing.** Signed commits through gitops; pushes are made by the owner (`! git push origin main`), because the pre-push check outlasts the tool.
- **Shared box.** ≤4 Playwright workers while the router runs; heavy runs under the watchdog.

**Scale/Scope**:
- 500-entry worlds.
- About 12 new or changed routes, 4 migrations, about 15 resolvers.

## Constitution Check

| Principle | Status |
|---|---|
| I. ECS owns simulation | Pass. No canvas state; the board (`/play`) is untouched. |
| II. Plugin-modular engine | N/A. No engine change. |
| III. Authorization at the data boundary | Pass, and central. Every new read and mutation checks `Viewer`/role on the server; new tables carry `created_by`/`uploaded_by`. Fixes the existing `sessionNotes` read leak. |
| IV. ADRs and specs first | Spec 105 exists. **ADR required**: "Viewer: reading a world as another member" (R6), and "Visibility of lore and reveals" (R4). Both land with Phase 2. |
| V. Verify before done | `cargo check`/tests for the server; `tsc` + build for web; UI exercised in a running dev instance and the layout suite. |
| VI. Own slice | Slice **`world-views`** (`pnpm e2e:world-views`). It owns specs prefixed `world-views-`. Standalone half: `pnpm -F @thunderforge/ui test:layout` (the `SectionNav` fixture). The routes and frame are cross-cutting, so the batch end runs the full suite. See the neighbours below. |
| VII. Telemetry | No new telemetry. Previews add no data to the collector. |

**Neighbours of `world-views`** (each spec, and the seam it crosses):
- `lore-wiki.spec.ts`: lore pages, links, addresses.
- `world-navigation.spec.ts`: the nav moved into the frame.
- `world-overview.spec.ts`: the home's sections.
- `players-section.spec.ts`: the roster on the GM home.
- `actor-claim.spec.ts`: the player home's no-character path.
- `session-notes.spec.ts`: the notes guard and the recap.
- `world-appearance.spec.ts`: the frame wraps the interface pack's look.
- `world-compendium.spec.ts`: the compendium destinations.

Gate result: **pass**, with the two ADRs owed in Phase 2. Re-checked after
design, still pass. Nothing goes in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/105-world-shell-and-views/
├── spec.md
├── plan.md            # this file
├── research.md        # R1–R13
├── data-model.md
├── contracts/graphql.md
├── quickstart.md
├── checklists/requirements.md
└── tasks.md           # /speckit-tasks
```

### Source Code

```text
crates/thunderforge-server/
├── migrations/2026-12-12-1000xx-000N_*            # worlds recap/previews, lore hidden, reveals, link sources, world images
└── src/
    ├── auth/viewer.rs                               # new: Viewer, view-as header (R6)
    ├── auth/lore_visibility.rs                      # new: lore_visible_to, retain_visible_lore (R4)
    ├── auth/npc_visibility.rs                       # + reveals
    ├── graphql/queries/{lore,world_views,reveals}.rs  # searchLore, myCharacters, actorKnowledge
    ├── graphql/mutations_{reveals,world_images,world_recap}.rs
    ├── graphql/types_{lore,scene,items,abilities}.rs  # Backlink, descriptionHtml, linkedFrom
    ├── markdown/links.rs                            # writer-resolved save, per-reader render, scene targets, sources
    ├── assets_serve/world.rs                        # /world-assets
    └── static_files/{mod,world_preview}.rs          # og rewrite, X-Robots-Tag
packages/ui/src/section-nav/{SectionNav.tsx,SectionNav.fixtures.tsx}   # extracted rail + strip
packages/ui/src/section-stream/SectionStream.tsx                        # externalNav mode
apps/web/src/
├── routes/AppRoutes.tsx                             # /world/:id layout route
├── layouts/world-frame/{WorldFrame,WorldFrameHeader,worldAreas,WorldNavContext}.tsx
├── pages/world/home/{WorldHome,buildGmSections,buildPlayerSections,PlayerCharacterCard,PlayersRecapPanel,ViewAsControl}.tsx
├── pages/world/lore/{LoreDestinationPage,LoreBrowser,LoreSearch,WorldMapViewer}.tsx
├── pages/world/reveals/{RevealControl,KnowledgeList}.tsx
├── pages/world/destinations/{NpcsPage,ItemsPage,AbilitiesPage,BooksPage}.tsx
├── pages/world/settings/WorldLookCard.tsx
├── pages/world/lore/LoreMarkdownRenderer.tsx       # in-app link navigation
├── api/{worldViews,reveals,worldImages}.ts
└── hooks/{useViewAs,usePlayerFocus}.ts
apps/web/e2e/world-views-{frame,lore,homes,reveals,links,compendium,look,previews}.spec.ts
apps/web/e2e-layout/routes.ts                        # new routes, GM + player
scripts/e2e/slices.json, package.json                # world-views slice + e2e:world-views scripts
docs/adrs/2026xxxx-1xx-viewer-and-view-as.md, docs/adrs/2026xxxx-1xx-lore-visibility-and-reveals.md
docs/guides/world-pages.md                           # GM/player guide: frame, lore, showing, look, previews
```

**Structure Decision**: the existing web application layout (server crate
plus `apps/web`, shared UI in `packages/ui`). The new UI lives in the
world's page folders; the one reusable piece (`SectionNav`) goes to
`@thunderforge/ui`, per the constitution's frontend-shell rule.

**Slice**: `scripts/e2e/slices.json` gains `world-views` (prefix
`world-views-`, the neighbours above, paths for every file in the tree),
and the root `package.json` gains `e2e:world-views`,
`e2e:world-views:standalone` and `e2e:world-views:integration`.
`WorldSectionsPage.tsx` moves out of the `compendium` slice's paths into
`world-views`.

## Phases

Phases follow the spec's order. Each ends green on its own specs and is
pushed:

1. **Foundation.** Migrations, `Viewer`, the lore/actor visibility
   functions with reveals, and the notes guard. Server tests.
2. **US1 + US2.** The frame, `SectionNav`, the lore destination, search,
   and opaque addresses.
3. **US7.** World images, the look card, the map on lore, previews and
   noindex.
4. **US3.** The two homes, the recap, the player focus, and view-as.
5. **US4.** Reveals: the control on NPC and lore pages, and "met" and
   "knows" on the player home.
6. **US5.** Cross-kind links: sources, backlinks, writer-resolved saves,
   and in-app link clicks.
7. **US6.** Compendium destinations.
8. **Polish.** Guide, ADRs, layout suite sweep, and the full suite with
   `make ci`.

## Complexity Tracking

None.
