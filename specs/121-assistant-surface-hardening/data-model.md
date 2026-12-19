# Data model: Assistant surface hardening

No table changes. This spec adds in-code tables and one field.

## `ToolDescriptor.destructive` (thunderforge-mcp)

- `bool`, false by default. Set by `McpSurface::mark_destructive(rule)` on mutations only.
- `annotations()`:
  - query: `readOnlyHint: true` (unchanged)
  - mutation: `readOnlyHint: false`, `destructiveHint: destructive`

## `DISCARDING` (mcp/mount.rs; the surface tables are test-only and the mount reads it at run time)

`&[(tool, reason)]`: writes outside `content:delete` that throw something away. The
entries are `discardGeneratedImage` and `cancelImageGeneration`. Each must be a tagged
mutation and must not be under `content:delete`.

## `JSON_ARGUMENTS` (graphql/mcp_surface_tables.rs)

`&[(tool, path, reason)]`. `path` is dotted through input objects (`fieldValues`,
`corrections`). Each entry must match a JSON-typed argument or input field of a tagged
field, and each such argument must have an entry.

## `BRANCH_SITES` (mcp/branch_sites.rs)

`&[(path from the repository root, lines, reason)]`. `lines` is the number of non-comment
lines that mention a marker.

## `assistant_calls` row for an early refusal (existing table)

| column | value |
|---|---|
| connection_id | the grant's connection |
| tool | the name as sent, at most 100 characters |
| outcome | `refused` |
| duration_ms | 0 |
| bytes_in | length of the arguments as sent, in JSON |
| bytes_out | 0 |

## `RateLimiter.buckets`

`HashMap<Uuid, (tokens, at)>`. When a key is added, entries with
`tokens + elapsed × rate >= burst` are removed first.

## Reach additions (US7)

- `IdKind::StagedContent`: `world_staged_content.id`, mapped to `world_id`.
- `BARE_ID += ("adoptStagedContent", StagedContent)`.
- `TOOL_ID_KINDS += ("adoptAllStagedContent", "playerId", AccountScoped)`.
- `GAME_MASTER_ONLY: &[&str] = ["adoptStagedContent", "adoptAllStagedContent"]`.
