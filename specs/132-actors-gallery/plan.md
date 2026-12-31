# Implementation Plan: Actors Gallery

**Branch**: `132-actors-gallery` | **Date**: 2026-12-31 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/132-actors-gallery/spec.md`

## Summary

The world's NPCs area becomes **Actors**: every NPC and player character in
one gallery, laid out "Party first" (the owner's vote), as a grid or a table,
with or without portraits. One batched read answers everything a card, filter
or sort needs. Level, class, race and type come from the sheet through a new
declaration in each game system's manifest, so shared code names no system's
words. Converting an actor changes its kind, visibility and offer in one
locked step that cannot cross a pick or an assignment.

It ships in two parts, each merged on its own: **part 1** is stories 1 to 4,
**part 2** stories 5 to 7 (home towns and factions).

## Technical Context

**Language/Version**: Rust (edition 2024, stable); TypeScript 5 / React 19.

**Primary Dependencies**: Axum, async-graphql, sqlx (checked queries,
`.sqlx/` committed); Vite, Tailwind v4, `@thunderforge/ui`, Vitest,
Playwright. Nothing new.

**Storage**: PostgreSQL. Part 1 has no migration. Part 2 adds one table
(data-model.md).

**Testing**: `cargo test -p thunderforge-server` by module, including a pool
of one and 100 raced pick-and-convert attempts; Vitest; the new
`actors-gallery` e2e slice; the demo's own specs.

**Target Platform**: Linux server; Chromium, desktop and phone.

**Project Type**: web service + web app.

**Performance Goals**: SC-002: with 200 actors a filter, sort or search
answers within 200 ms. The read makes a fixed number of queries, whatever the
number of actors.

**Constraints**: no path tells a player that a hidden NPC or an unreadable
lore entry exists; never two sqlx connections at once; files under 1 000
lines; event payloads carry ids only; no name, search text or filter value in
telemetry or logs.

**Scale/Scope**: dozens to a few hundred actors per world; no paging.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: chrome only. Pass.
- **II. Plugin-modular engine**: no engine change. Pass.
- **III. Ownership at the data boundary**: role, kind, claim and visibility
  are checked in the server functions every route shares; the new table
  carries `created_by` and `updated_by`. Pass.
- **IV. ADRs and specs first**: ADR-132 records conversion as one locked step
  and the manifest's `actorSummary`. Pass.
- **V. Verify before done**: checks per task, one `make ci` per part. Pass.
- **VI. Every feature is proven by its own slice**: `actors-gallery` (see
  Slice). Pass.
- **VII. Telemetry**: which action and whether it worked, nothing else.
  Pass.
- **VIII. Assistants and the app do the same things**: the table in
  contracts/graphql.md. Exceptions: view and portrait choices, which are one
  browser's display preference. Pass.

**Re-check after design (2026-12-31)**: passes.

## Project Structure

### Documentation (this feature)

```text
specs/132-actors-gallery/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/graphql.md, contracts/ui.md
└── tasks.md
docs/adrs/20261231-132-actor_conversion.md
```

### Source Code (repository root)

```text
crates/thunderforge-pack-system-spec/src/actor_summary.rs   # new: the manifest block
packs/systems/{dnd5e,cypher_system,genie,basic-game-system}/system.json
crates/thunderforge-server/
├── migrations/20270101…_actor_affiliations.{up,down}.sql   # part 2
└── src/
    ├── actor_summary.rs                      # new: sheet -> level, class, race, type
    ├── actor_affiliations/                   # new, part 2
    ├── graphql/mutations_actor_conversion.rs # new
    ├── graphql/mutations_actor_affiliations.rs # new, part 2
    ├── graphql/queries/actors_gallery.rs     # new
    ├── graphql/mutations_actor_claims{,_relation}.rs   # row lock
    ├── graphql/mutations_actors.rs           # isNpc goes through conversion
    ├── collections/{copy_pg,rescue}.rs, users/export_content_pg.rs   # part 2
    └── mcp/reach.rs, graphql/play_pause_surface_gated.rs
packages/ui/src/gallery/                      # new: the reusable gallery
apps/web/
├── src/pages/world/actors/                   # new: the Actors page
├── src/pages/world/destinations/oldCompendiumAddress.ts
├── src/layouts/world-frame/worldAreas.ts, routes/
├── src/pages/world/overview/PartyStrip.tsx
└── e2e/actors-gallery*.spec.ts
apps/demo/src/backend/                        # the same reads and writes
docs/guides/{world-pages,characters-for-your-players,ai-assistants}.md
```

**Structure Decision**: the gallery's layout (sections, grid, table,
portraits, selection, empty state) is a component in `packages/ui` that knows
nothing about actors. What an actor's card says and does, and the filter
rules, live in `apps/web/src/pages/world/actors/`.

**Slice**: new, `actors-gallery` (`pnpm e2e:actors-gallery`), prefix
`actors-gallery`. `:standalone` runs the gallery component's fixtures and the
filter model without a server. `:integration` crosses the seams with
`npc-visibility`, `actor-claim`, `world-navigation` and `world-compendium`,
the neighbours whose data or screens this changes. No engine, auth or shared
transport change, so the full suite is not needed.

## Complexity Tracking

No violations.
