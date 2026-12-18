# Implementation Plan: Lore Tools That Need No Database

**Branch**: `117-lore-assistant-tools` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/117-lore-assistant-tools/spec.md`

## Summary

Nine assistant tools' worth of gaps, closed on the server: six new lore
reads (by id, light search, a filtered light index, a batch, a revision
diff, a section), an in-place edit by exact replacements with a dry run, and
a one-fetch link to a generated picture. A new `@mcpBody` field directive
makes every lore write's answer and every nested entry light for
assistants without touching the web app (C2, C3). `searchLore` leaves the
assistant surface. Everything is GraphQL first and becomes a tool through
the existing generation (spec 107).

## Technical Context

**Language/Version**: Rust 2024 (workspace toolchain)

**Primary Dependencies**: async-graphql 7.2 (schema, directives), sqlx
(Postgres), comrak 0.54 (section parsing, anchors), `similar` 3.3 (unified
diffs; already in `Cargo.lock`, made a direct dependency), axum (the
picture link route)

**Storage**: PostgreSQL; one new table, `image_candidate_links`
([data-model.md](data-model.md))

**Testing**: `cargo test -p thunderforge-mcp` (selection rule);
`cargo test -p thunderforge-server --lib` for the new modules, the MCP
surface tables, reach, the player-leak sweep and the play-pause surface;
`cargo test -p thunderforge --bin thunderforge` for the merged tool count
and merged-schema classification; Playwright `assistants-lore-tools` and
`image-generation-assistant-link`

**Target Platform**: the ThunderForge server (Linux)

**Project Type**: web service (GraphQL + MCP)

**Performance Goals**: a page of 20 light hits under 20 KB; a batch of 50
in one call; diffs and sections computed in memory on one entry (25 MB cap)

**Constraints**: players see only what they may (FR-034); files under 1000
lines; no web app change; spec 114 and 116 are changing `image_generation/`
(new code goes in a new file)

**Scale/Scope**: 8 new root fields, 1 directive, 1 table, 1 route

## Constitution Check

| Principle                                 | Status                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I. ECS owns simulation, React owns chrome | Not touched: server only.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| II. Plugin-modular engine                 | Not touched.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| III. Ownership at the data boundary       | Every read goes through the existing visibility (`retain_visible_lore`, moderation, `SecretSight`); the edit through `update_lore_entry_impl`'s permission and pause checks; the link through the job's requester. The new table carries `created_by`/`updated_by`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| IV. Specs before divergent implementation | This spec; no new architectural dependency (`similar` is already built).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| V. Verify before claiming done            | Targeted tests per module, the surface tests and the slice entries below; warnings resolved.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| VI. Every feature proven by its own slice | No new slice. The lore tools are proved in the existing **`assistants`** slice (`pnpm e2e:assistants`) by a new own spec, `assistants-lore-tools.spec.ts`; the picture link in **`image-generation`** (`pnpm e2e:image-generation`) by `image-generation-assistant-link.spec.ts`, since it needs the debug worker. Neighbours and seams: `lore-wiki.spec.ts` (lore an edit changes is ordinary lore, already an `assistants` neighbour); `assistants-write.spec.ts` (an assistant uses a picture, already an `image-generation` neighbour). `specs/117-lore-assistant-tools/**` joins the `assistants` slice's `paths`. No standalone half: every story needs the server. Not cross-cutting: the schema gains fields, but nothing in the web app's operations changes. |
| VII. Telemetry                            | No new telemetry; the link route is traced by its template, never its path.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |

Gate: passes. Re-checked after design: no change.

## Project Structure

### Documentation (this feature)

```text
specs/117-lore-assistant-tools/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/graphql.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-mcp/src/
├── directive.rs                      # + @mcpBody, read_body_marker
├── selection.rs                      # body fields only on a query tool's root type
├── surface.rs                        # pass the root/query flag to the selection
└── selection_tests.rs

crates/thunderforge-server/
├── Cargo.toml                        # + similar
├── migrations/202612191170010000_image_candidate_links.{up,down}.sql
└── src/
    ├── graphql/
    │   ├── lore_assistant.rs         # NEW: LoreAssistantQuery (6 reads) + types
    │   ├── lore_assistant_page.rs    # NEW: cursors, page filling for search and index
    │   ├── lore_assistant_edit.rs    # NEW: LoreAssistantMutation (editLoreEntry), replacements, dry run
    │   ├── lore_assistant_text.rs    # NEW: unified diff, sections and anchors, added links
    │   ├── lore_assistant_tests.rs   # NEW
    │   ├── lore_assistant_edit_tests.rs  # NEW
    │   ├── lore_assistant_text_tests.rs  # NEW: replacements, diffs, sections
    │   ├── types_lore.rs             # @mcpBody on content, renderedHtml
    │   ├── queries/lore.rs           # searchLore untagged; descriptions (FR-032)
    │   ├── mutations_lore.rs         # descriptions (FR-032)
    │   ├── lore_destination.rs       # search candidates split out for paging
    │   ├── mcp_surface_tables.rs     # NOT_EXPOSED searchLore; WRITES_UNTAGGED
    │   ├── mcp_surface_tests.rs      # TOOL_NOT_REACHING aware
    │   ├── play_pause_surface_tables.rs      # imageCandidateLink
    │   ├── play_pause_surface_gated_lore.rs  # editLoreEntry
    │   └── mod.rs / graphql.rs       # merge the new query and mutation roots
    ├── image_generation/
    │   ├── candidate_link.rs         # NEW: issue, claim, serve, router, mutation
    │   ├── candidate_link_tests.rs   # NEW
    │   ├── graphql.rs                # imageGenerationJob description (FR-032)
    │   └── mod.rs                    # + pub mod candidate_link
    └── mcp/
        ├── reach.rs                  # TOOL_NOT_REACHING
        └── player_leak_tests.rs      # worldId-scoped id arguments for the new reads

apps/thunderforge/src/
├── main.rs                           # merge candidate_link::router()
└── mcp_mount.rs                      # tool count 145 → 152

apps/web/e2e/
├── assistants-lore-tools.spec.ts             # NEW (assistants slice)
└── image-generation-assistant-link.spec.ts   # NEW (image-generation slice)

scripts/e2e/slices.json               # assistants.paths += specs/117-lore-assistant-tools/**
docs/guides/ai-assistants.md          # the new tools, for people connecting assistants
```

**Structure Decision**: server-only, in the existing crates. New lore code
goes in new `lore_assistant*` modules (keeping `queries/lore.rs` and
`mutations_lore.rs` under 1000 lines); the picture link in its own module
so specs 114 and 116 meet it in two one-line places.

**Slice**: no new slice; `scripts/e2e/slices.json`'s `assistants` entry
gains `specs/117-lore-assistant-tools/**` in its `paths`. The root
`package.json` keeps `e2e:assistants` and `e2e:image-generation`.

## Order of work

1. Foundation: `@mcpBody` and the selection rule (R1) with its tests;
   `TOOL_NOT_REACHING` (R3); the new roots merged; `similar` added.
2. US1 read by id → US2 light search (+ `searchLore` untagged) → US3 edit
   → US4 picture link → US5 index. Each TDD, each committed.
3. US6 batch → US7 dry run. 4. US8 diff → US9 section.
4. C2/C3 proof (write answers and nested entries light through the MCP
   executor), descriptions (FR-032), surface tables, tool count, leak sweep,
   guide, e2e specs and the slice path.

## Complexity Tracking

None: no constitution gate is violated.
