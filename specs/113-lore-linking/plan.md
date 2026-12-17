# Implementation Plan: Lore That Links Itself

**Branch**: `113-lore-linking` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/113-lore-linking/spec.md`

## Summary

Spec 108's mention finder moves to `markdown/mentions.rs` and runs in two
new places: inside every lore save, where it links the first mention of each
eligible entry in the same revision and records which links it made; and
across a whole world, where it returns proposals the Game Master accepts or
rejects, one revision per changed entry. Undo and reject share one table of
refusals. Relationships are a new pair of tables (a world's own types,
modelled on custom kinds, and the relationships themselves) with reader
filtering in the server and a lazily loaded SVG graph in the web app. Import
gains three tools (`importLorePage`, `importSessionRecap`,
`resolveImportedLoreLinks`) and a table of source references, so a Wiki.js
wiki arrives in about one call per page and a re-run updates only what
nobody has edited.

Lore saves made in the app record no world event today (research R1). This
plan closes that for lore entries as a whole: a new
`EVENT_CODE_LORE_CHANGED` (46), announced after every entry, relationship
and type write, carrying ids and a `gmOnly` flag only, filtered per watcher
in the subscription as GM-only rolls and assistant writes already are, and
consumed by a `useLoreChanged` hook that refetches.

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) server; TypeScript 6 / React 19 web app

**Primary Dependencies**: Axum, async-graphql, sqlx (PostgreSQL, checked macros), `regex`; `thunderforge-mcp` (tools from `@mcp` tags); React, Vite, `@thunderforge/ui`. No new dependency (research R8).

**Storage**: PostgreSQL: three migrations ([data-model.md](data-model.md)); no object storage change (images use spec 110/111 tickets as they are)

**Testing**: `cargo test -p thunderforge-server --lib` (mentions, autolink, proposals, relationships and types, import, events and their delivery, leak tests, MCP surface tables); `cargo test -p thunderforge --bin thunderforge` (merged tool count); Vitest for the graph layout and event matcher; Playwright slices `lore-linking` and `assistants`; the layout suite for new pages

**Target Platform**: Linux server (container); Chromium

**Project Type**: Web application (Rust server + React web app)

**Performance Goals**: a save with auto-linking adds under 50 ms in a world of 500 entries (one scan of the saved text, names loaded in one query); proposals for 500 entries in under 1 s; the graph lays out 300 nodes in under 500 ms in the browser; an accepted batch reaches other members within 2 s (SC-002)

**Constraints**: never a second pool connection while one is held (spec 109); event payloads carry ids and a flag only (FR-030); no hidden entry is ever an automatic-link or proposal target (FR-004); nothing runs the table (assistants propose and import, the Game Master decides); files under 1000 lines (`scripts/check-file-length`)

**Scale/Scope**: 3 migrations, ~21 new GraphQL fields (5 queries, 2 object fields, 14 mutations; every query and mutation a tool), 1 world event code, 6 new server modules, ~8 new web files, 1 route, 2 guides updated

## Constitution Check

| Principle | How this plan holds it |
|---|---|
| I. ECS owns simulation, React owns chrome | No engine change. The graph is page chrome drawn by React as SVG, not the board. |
| II. Plugin-modular engine | No engine change. |
| III. Ownership and authorization at the data boundary | Every new write checks on the server: Editor on the source entry for relationships and undo (`require_lore_permission`), whoever runs the world for proposals, types, the setting and import (`require_runs_world`). Every read filters through `auth/lore_visibility.rs`. New tables carry `created_by`/`updated_by`. |
| IV. Specs before divergent implementation | This spec, plan and tasks land with the code. No ADR: the event follows spec 106's nudge pattern and the tables extend spec 108's; the decisions are in research R1-R11. |
| V. Verify before claiming done | Native `cargo check`/clippy for the server crates; `tsc` and Vitest for the web app; sqlx offline metadata; `scripts/check-graphql-contract.mjs`; UI changes exercised in a running dev instance. |
| VI. Every feature proven by its own slice | New slice **`lore-linking`** (`pnpm e2e:lore-linking`), owning the prefix `lore-linking-` (longer than `lore-`, so it wins ownership). Own specs: `lore-linking-autolink`, `lore-linking-proposals`, `lore-linking-relationships`. Neighbours and their seams: `lore-wiki.spec.ts` (aliases, unlinked mentions and link previews it extends), `lore-wiki-structure.spec.ts` (backlinks and upkeep page it adds to), `lore-secrets.spec.ts` (secret blocks never leak through links), `lore-infobox.spec.ts` (kinds the graph filters by). The assistant tools are proved by `assistants-lore-linking.spec.ts` in the existing `assistants` slice. No standalone half: every story needs the server. Not cross-cutting, though it touches the subscription filter; `world-views-reveals.spec.ts` joins as a neighbour for that seam. |
| VII. Telemetry | `event_names.rs` names code 46 `lore_changed`; no payload content leaves the operator tier. |

**Gate**: passes; no violations to justify.

**Post-design re-check**: unchanged. The design adds no engine code, no new
dependency, and every surface reads through the existing visibility rule.

## Project Structure

### Documentation (this feature)

```text
specs/113-lore-linking/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── graphql.md
│   └── world-events.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-core/src/lore_relationships.rs     # built-in types (key, wordings, both ways)
crates/thunderforge-server/
├── migrations/
│   ├── 202612181000010000_lore_linking.{up,down}.sql
│   ├── 202612181000020000_lore_relationships.{up,down}.sql
│   └── 202612181000030000_lore_import_sources.{up,down}.sql
└── src/
    ├── world_events.rs                 # EVENT_CODE_LORE_CHANGED
    ├── lore_events.rs (+ _tests)       # announce_lore_changed_pg, lore_event_reaches
    ├── telemetry/event_names.rs
    ├── markdown/mentions.rs (+ _tests) # moved from lore_wiki.rs; first_mentions; path links
    ├── graphql/
    │   ├── lore_wiki.rs                # uses markdown::mentions; refusals filter
    │   ├── mutations_lore.rs           # autolink in create/update; announce after commit
    │   ├── mutations_lore_tree.rs, mutations_lore_images.rs, lore_kinds.rs  # announce
    │   ├── lore_autolink.rs (+ _tests) # eligibility, apply, autoLinks, undo, setting
    │   ├── lore_link_proposals.rs (+ _tests)
    │   ├── lore_relationships.rs (+ _tests)   # types and relationships, graph
    │   ├── lore_import.rs (+ _tests)
    │   ├── lore_linking_leak_tests.rs
    │   ├── subscriptions.rs            # per-watcher delivery of code 46
    │   ├── mcp_surface_tables.rs, play_pause_surface_gated.rs
    └── mcp/reach.rs                    # relationshipId, typeId, fromTypeId
apps/thunderforge/
├── schema.graphql
└── src/mcp_mount.rs                    # tool count
apps/web/src/
├── api/loreLinking.ts                  # proposals, relationships, types, setting, undo
├── types/lore.ts                       # new records
├── pages/world/lore/
│   ├── useLoreChanged.ts (+ test)
│   ├── LoreMarkdownEditor.tsx          # auto-link marks and undo
│   ├── LoreEntryDetailPage.tsx         # relationships panel, live refetch
│   ├── LoreRelationshipsPanel.tsx
│   ├── LoreRelationshipTypes.tsx       # like LoreKinds.tsx
│   ├── LoreLinkProposals.tsx           # on the upkeep page, with the setting switch
│   ├── LoreGraphPage.tsx
│   └── loreGraphLayout.ts (+ test)
├── routes/AppRoutes.tsx, routes/pageLoaders.ts   # /world/:id/lore/graph, lazy
apps/web/e2e/
├── lore-linking-{autolink,proposals,relationships}.spec.ts
├── assistants-lore-linking.spec.ts
└── fixtures/wikijs/                    # a small Wiki.js export
apps/web/e2e-layout/routes.ts, mock/    # graph and panels in the layout suite
scripts/e2e/slices.json                 # lore-linking slice
package.json                            # e2e:lore-linking, e2e:lore-linking:integration
docs/guides/world-pages.md              # linking, relationships, graph
docs/guides/ai-assistants.md            # importing a Wiki.js wiki
```

**Structure Decision**: The existing server and web layout. Pure text work
sits in `markdown/` beside the link parser it serves; each story gets its
own resolver module so no file nears the 1000-line limit (`lore_wiki.rs` is
802 lines, `mutations_lore.rs` 888, `api/lore.ts` 851, so new web calls get
`api/loreLinking.ts`).

**Slice**: `scripts/e2e/slices.json` gains `lore-linking` (own
`lore-linking-`, the neighbours above with their seams, `paths` for the new
server and web files and `specs/113-lore-linking/**`), and the root
`package.json` gains `e2e:lore-linking` and `e2e:lore-linking:integration`.

## Build order

1. **Foundation**: migrations, core types, the event and its delivery, the
   mention module move. The event lands first and is announced from the
   existing entry writes, so the gap closes before any story depends on it.
2. **US1** auto-link on save, undo, setting.
3. **US2** proposals and apply.
4. **US3** relationships, types, panel, graph.
5. **US4** import tools and guide.
6. Polish: guides, layout suite, leak tests, slices.

## Complexity Tracking

No constitution violations.
