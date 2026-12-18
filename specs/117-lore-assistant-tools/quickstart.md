# Quickstart: proving spec 117

## Prerequisites

- The test database and RustFS bucket the server tests use (see
  `CONTRIBUTING.md`; `thunderforge-canvas-assets` must exist).
- Heavy cargo runs under the watchdog, one at a time:
  `FLOOR_MB=2500 <scratchpad>/watchdog.sh <cmd>` with
  `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=8` and `CARGO_TARGET_DIR` unset.

## Server, by module

```sh
# The selection rule (R1): body fields dropped below the root and in writes.
cargo test -p thunderforge-mcp selection

# New reads, the edit, dry runs, diffs, sections (US1-3, 5-9).
cargo test -p thunderforge-server --lib graphql::lore_assistant

# The picture link (US4): issue, one fetch, refusals.
cargo test -p thunderforge-server --lib image_generation::candidate_link

# Surfaces: every root field classified once; reach knows every id; the
# player-leak sweep covers the new reads; pause gate on editLoreEntry.
cargo test -p thunderforge-server --lib mcp_surface player_leak play_pause_surface reach

# The merged schema: 152 tools; classification of the merged schema.
cargo test -p thunderforge --bin thunderforge mcp_mount mcp_surface play_pause_surface
```

Expected: all pass; `the_merged_schema_makes_the_read_tools` counts 152.

## End to end

```sh
pnpm e2e:assistants -- --only=assistants-lore-tools
pnpm e2e:image-generation -- --only=image-generation-assistant-link
```

`assistants-lore-tools.spec.ts` connects an assistant to a world with long
entries and, through the MCP tools only: searches (a full page under the
default size cap), reads by id, lists entries with no cover, reads a batch,
dry-runs and then saves an edit, compares the two revisions, reads one
section, and checks that a player's connection sees no hidden entry
through any of them.

`image-generation-assistant-link.spec.ts` (image-generation slice, needs the
debug worker) generates a picture, mints a link, fetches it once without a
cookie (`200`, an image), fetches it again (`404`), and mints and fetches
a new one after the picture is accepted (`JOB_UNKNOWN`).

## By hand (vtt-dev, after landing)

Ask an assistant connected to a world to "find every place without a cover
and tell me which have a lead picture without a caption": it should answer
from `loreEntryIndex` alone, with no ledger and no database.
