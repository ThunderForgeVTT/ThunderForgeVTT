# Implementation Plan: An Assistant Manages a World's Images

**Branch**: `111-assistant-image-assets` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/111-assistant-image-assets/spec.md`

**Note**: This template is filled in by the `/speckit-plan` command; its definition describes the execution workflow.

## Summary

Spec 110's upload ticket becomes one mechanism for every image a world has.
Its table is renamed `image_upload_tickets` and names its target by kind,
id and role instead of a lore foreign key; its route, now
`PUT /api/image-uploads/{ticket}` (spec 110's path kept), runs the target's
own upload as the person who asked. Three request tools join
`requestLoreImageUpload`, one per target, each refusing through the same
`authorize_*` function as the app's upload. Four reads, `setSceneBackground`
and four removals let an assistant manage the images afterwards. One scope
is added, `scenery:write`, for the world's and scenes' images, which no
scope reached before (see [research.md](research.md) R2).

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) server

**Primary Dependencies**: Axum, async-graphql, sqlx (PostgreSQL, checked macros), RustFS (S3) storage; `thunderforge-mcp` (tools from `@mcp` tags)

**Storage**: PostgreSQL: one migration renaming and widening spec 110's ticket table ([data-model.md](data-model.md)); RustFS objects through the existing upload functions, unchanged

**Testing**: `cargo test -p thunderforge-server --lib` (ticket route per target, reads, background, removals, surface and pause tables, MCP executor and leak tests); `cargo test -p thunderforge --bin thunderforge` (merged tool count); the `assistants` e2e slice

**Target Platform**: Linux server (container)

**Project Type**: Web application (Rust server); no web UI change

**Performance Goals**: None new: an upload costs what the app's upload costs; a ticket is one insert and one conditional update

**Constraints**: Image bytes never pass through an MCP call; each ticket refuses at request and at use exactly as its upload mutation; never a second pool connection while one is held (spec 109 ADR); nothing that runs the table (spec 107 FR-033)

**Scale/Scope**: 1 migration, 12 new tools (3 requests, 4 reads, 1 set, 4 removals), 1 new scope

## Constitution Check

| Principle | How this plan holds it |
|---|---|
| I. ECS owns simulation, React owns chrome | No engine or UI change. A background set through `setSceneBackground` reaches the board through the scene levels' existing update and event. |
| II. Plugin-modular engine | No engine change. |
| III. Ownership and authorization at the data boundary | Every request and the route call the target's own `authorize_*`; the route re-runs the upload as the ticket's person; reads reuse each target's visibility check; reach maps the new ids (`loreImageId`, a scene image's `assetId`) to their worlds. |
| IV. Specs before divergent implementation | This spec, plan and tasks land with the code. No ADR: the ticket is spec 110's, widened; the new scope is recorded in research R2. |
| V. Verify before claiming done | Native `cargo check`/clippy for the server and app crates; targeted server tests; contract and sqlx offline checks. |
| VI. Every feature proven by its own slice | The feature belongs to the `assistants` slice (`pnpm e2e:assistants`); its proof task is T014 in [tasks.md](tasks.md). |
| VII. Telemetry | No new personal data. The route's traces record the route template, never the ticket in the path. |

**Gate**: passes; no violations to justify.

## Project Structure

### Documentation (this feature)

```text
specs/111-assistant-image-assets/
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── graphql.md       # The tools and their arguments, scopes, answers
│   └── upload-route.md  # PUT /api/image-uploads/{ticket}
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-server/
├── migrations/202612171000010000_image_upload_tickets.{up,down}.sql
└── src/
    ├── image_upload_tickets.rs        # was lore_upload_tickets.rs: Target, issue/claim, the route
    ├── image_upload_tickets_tests.rs
    ├── graphql/
    │   ├── image_assets.rs            # request tools, reads, background, removals
    │   ├── image_assets_tests.rs
    │   ├── mutations_actor_images.rs  # authorize_actor_image_upload; removeActorImage tagged
    │   ├── mutations_assets.rs        # authorize_canvas_image_upload
    │   ├── mutations_world_images.rs  # authorize_world_image_upload, store_world_image; removeWorldImage tagged
    │   ├── mutations_lore_images.rs   # requestLoreImageUpload issues a `lore` ticket
    │   ├── mcp_surface_tables.rs, play_pause_surface_gated.rs
    └── mcp/{scopes.rs, reach.rs}
apps/thunderforge/
├── schema.graphql
└── src/{main.rs, mcp_mount.rs}
docs/guides/ai-assistants.md
```

**Structure Decision**: The existing server layout. The ticket module keeps
storage and the route; the GraphQL surface for the new targets lives in one
new resolver module, beside the existing upload modules whose authorisation
it shares.

## Complexity Tracking

No constitution violations.
