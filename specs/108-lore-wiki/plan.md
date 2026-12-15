# Implementation Plan: Lore as a Wiki, Read Like a Book

**Branch**: `108-lore-wiki` | **Date**: 2026-12-15 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/108-lore-wiki/spec.md`

**Note**: This template is filled in by the `/speckit-plan` command; its definition describes the execution workflow.

## Summary

Make world lore read like a book and work like a wiki, in five stories
built in order, each shippable alone: the book look (cover with focal
point, lead image, drop cap, document blocks), the wiki structure
(contents, breadcrumbs, child lists, red links and the wanted list,
aliases, previews, unlinked mentions, indexes, upkeep), infoboxes (kinds
with fields), secrets (secret blocks revealed per character, players'
notes), and time and place (calendar and timeline, world-map pins,
session recaps).

The approach extends what exists: lore image assets and their guarded
serving route for images; fenced Markdown blocks for documents and
secrets, stripped per reader by one function before any text reaches
the reader; the reveals table for secret reveals; the links table for
red links, mentions, recaps and secret-aware backlinks; the reader's
already-filtered entry list for client-side structure (breadcrumbs,
children, indexes, timeline). See [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) server; TypeScript 5 / React 19 web

**Primary Dependencies**: Axum, async-graphql, Diesel (PostgreSQL), comrak + ammonia (Markdown), RustFS (S3) storage; React, Vite, CodeMirror, `@thunderforge/ui`

**Storage**: PostgreSQL (new tables and columns per [data-model.md](data-model.md)); RustFS bucket for images (existing lore asset keys)

**Testing**: `cargo test` (server units, leak tests), Vitest (web units), Playwright (`pnpm e2e:lore`, one spec per story), the spec 104 layout suite

**Target Platform**: Linux server (container); modern browsers, phone to desktop

**Project Type**: Web application (Rust server + React web + demo backend)

**Performance Goals**: An entry's text is readable before its cover finishes loading (SC-006); previews answer on hover without visible delay on a world of hundreds of entries

**Constraints**: No secret word, image or count reaches a reader without the right (FR-028, SC-005); opaque lore URLs (spec 012 FR-012a); every new page passes the layout suite (both themes, six widths); assistants reach every non-upload write

**Scale/Scope**: Worlds of up to ~1 000 entries; 5 stories, ~5 migrations, ~25 GraphQL operations, ~8 new or reworked pages and panels

## Constitution Check

| Principle | How this plan holds it |
|---|---|
| I. ECS owns simulation, React owns chrome | Lore is chrome: all new UI is React. Map pins go on the React-drawn world map; scene maps keep the engine's own map objects. |
| II. Plugin-modular engine | No engine change. |
| III. Ownership and authorization at the data boundary | Every new read goes through lore visibility and `content_for_reader`; secrets through reveals; Game-Master-only queries check the role on the server. Leak tests per story. |
| IV. Specs before divergent implementation | This spec and plan; the three findings that changed the spec are recorded in its Clarifications. |
| V. Verify before claiming done | Per-story unit tests, leak tests and one e2e spec each; the batch-end gate before landing. |
| VI. Every feature proven by its own slice | The `lore` e2e slice gains one spec file per story; layout routes for every new page. |
| VII. Telemetry | No new personal data in telemetry; new GraphQL operations are covered by the existing GraphQL extension's anonymous spans. |

**Gate**: passes; no violations to justify.

## Project Structure

### Documentation (this feature)

```text
specs/108-lore-wiki/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/graphql.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-server/
├── migrations/2026-12-15-1000NN-0000_lore_*/     # one per story
└── src/
    ├── markdown/blocks.rs            # new: document/secret segments, content_for_reader
    ├── markdown/links.rs             # aliases in resolve_title, red links, secret keys
    ├── lore_kinds.rs                 # new: built-in kinds
    ├── graphql/types_lore.rs         # new fields
    ├── graphql/lore_imagery.rs       # new: setLoreEntryImagery
    ├── graphql/lore_wiki.rs          # new: aliases, previews, upkeep, mentions
    ├── graphql/lore_kinds.rs         # new: kinds and infobox
    ├── graphql/lore_secrets.rs       # new: secrets, notes (reveals.rs extended)
    ├── graphql/lore_time_place.rs    # new: calendar, dates, pins, recaps
    └── mcp/reach.rs                  # new id kinds

apps/web/src/
├── api/lore.ts, types/lore.ts        # new operations and fields
└── pages/world/lore/
    ├── LoreEntryDetailPage.tsx       # cover, lead, contents, breadcrumbs, children, infobox, secrets, notes
    ├── LoreCover.tsx, LoreImageryEditor.tsx
    ├── LoreTableOfContents.tsx, LoreLinkPreview.tsx
    ├── LoreIndexPage.tsx, LoreUpkeepPage.tsx
    ├── LoreInfobox.tsx, LoreKindsEditor.tsx
    ├── LoreSecretsPanel.tsx, LoreNote.tsx
    └── LoreTimelinePage.tsx, LoreRecapsPage.tsx, CalendarEditor.tsx

apps/demo/src/backend/handlers/lore.ts   # answers the new fields
apps/web/e2e/lore-*.spec.ts              # one per story
apps/web/e2e-layout/routes.ts            # new routes
```

**Structure Decision**: The existing web application layout; new server
modules per story keep files under the length limit.

## Complexity Tracking

No constitution violations. The largest risk is FR-028 (secret words
reaching a player through a path nobody thought of); it is contained by
routing every reader-facing text through `content_for_reader` and by a
leak test that lists every surface.
