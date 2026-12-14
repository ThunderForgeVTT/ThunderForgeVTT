# Implementation Plan: AI Assistants Through MCP, Generated From GraphQL

**Branch**: `107-mcp-from-graphql` (from `main` at `03b4274d`; lands signed, story by story) | **Date**: 2026-12-14 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/107-mcp-from-graphql/spec.md`

## Summary

Each ThunderForge instance gets one MCP address, `/mcp`. Its tools are
made at startup from the server's own GraphQL schema. A root field tagged
`@mcp(scope: …)` becomes a tool. A call runs through the same schema, in
process, as the connected person (never as a site admin). Every rule the
app already has applies unchanged. An assistant's writes are tagged
AI-assisted in a side table and recorded as world event 45. People connect
assistants through a standard OAuth flow that ends on a ThunderForge
consent page. They list and revoke connections in settings. Each world's
Game Masters decide what assistants may do there. Players' assistants
connecting, players' assistants writing, and a Game Master's assistant
writing the character it is connected as are all off until turned on.
Game Masters' own assistants are on, and a co-Game Master can turn them
off.

Technically:
- **Generation:** a generic crate `thunderforge-mcp` (SDL with `@mcp` in,
  rmcp tools out). It is proposed upstream as `mbr-mcp-graphql`.
- **Serving:** `mbr-mcp-http` (shared) mounts `/mcp` with our bearer layer
  and the protected-resource metadata.
- **Authorisation:** a local OAuth authorisation server with dynamic
  registration, PKCE, opaque hashed tokens and rotation. It is marked
  `TODO(shared): mcp-oauth-authorization-server` and proposed upstream.
- **Guard:** a classification test over the merged schema, plus closed
  deny lists for running the table, deleting, and account and admin
  operations.
- **Reach:** one check before execution, by argument kind, against the
  connection's worlds and the world's capabilities.
- **Storage:** three additive migrations.

Research decisions are R1–R16 in [research.md](research.md). The
contracts are [mcp.md](contracts/mcp.md), [oauth.md](contracts/oauth.md)
and [graphql.md](contracts/graphql.md). The tables are in
[data-model.md](data-model.md).

## Technical Context

**Language/Version**: Rust (edition 2024, stable), TypeScript 5 / React 19

**Primary Dependencies**:
- Axum 0.8 + async-graphql 7.2.1 + Diesel (server)
- **New**: `rmcp` (≥ 3.12, the shared workspace's range), plus
  `mbr-mcp-http` and `mbr-mcp-core` by git tag from mbround18-shared
  (latest tag at implementation time, v0.2.0 today; confirm it carries
  both crates, else take the first tag that does). Dev: `mbr-mcp-testkit`
  and `mbr-testkit-http`.
- `sha2` and `rand` (already in the server).
- Web: React Router and `@thunderforge/ui`. No new web dependency; the
  e2e MCP client is a small `fetch` helper.

**Storage**: PostgreSQL (Diesel migrations; diesel CLI 2.3.13, matching the Dockerfile pin)

**Testing**:
- `cargo test -p thunderforge-mcp`, `-p thunderforge-server` (`mcp::`
  modules), `-p thunderforge` (the merged-schema surface test), via
  `make test-rust STACK=checkout`
- vitest for the web units
- Playwright: the `assistants-*` specs in slice `assistants`

**Target Platform**: the server on Linux; consent and settings pages on Chromium at 320–2560 px

**Project Type**: Web application (Rust server + React SPA), plus one new library crate

**Performance Goals**:
- Tool-call overhead is under 20 ms beyond the operation itself: token
  lookup cached 5 s, reach lookups indexed by primary key.
- Content written by an assistant reaches other members within 2 s
  (SC-007), through the existing event path.
- Revocation takes effect within 5 s (SC-006), bounded by the token cache.

**Constraints**:
- **No hand-written tools** (FR-002, SC-001). The only per-operation
  artefact is the `@mcp` tag.
- **Never as an admin**: `is_admin` is forced false on every MCP execution.
- **File length** ≤ 1000 lines (`scripts/check-file-length.sh`). New code
  is split by concern: `mcp/{scopes,access,reach,grant,executor,provenance,rate_limit,audit,import_link}.rs`
  and `mcp/oauth/{metadata,register,authorize,token,revoke,store,bearer}.rs`,
  each with `_tests.rs`. `mcp_surface_tables.rs` is split like
  `play_pause_surface_*` if it nears the limit.
- **No system names** in shared code (system registry check). Pack fields
  are classified in each pack's own `PackSurface`.
- **Schema contract**: `schema.graphql` gains the `@mcp` directive
  definition and its uses. `scripts/check-graphql-contract.mjs` must
  accept it (task T004).
- **Signing**: signed commits through gitops; no pushes from agent
  sessions.
- **Shared box**: one build job at a time, cargo and e2e under the memory
  watchdog, e2e on one shard.

**Scale/Scope**:
- About 40 tagged fields in version 1 (reads and content writes), and
  about 400 root fields classified.
- 3 migrations, 1 new crate, about 15 server modules, 4 web pages or
  cards, 1 UI component, 6 e2e specs.

## Constitution Check

| Principle | Status |
|---|---|
| I. ECS owns simulation | Pass. No engine or board change. Running the table is structurally excluded (FR-032). |
| II. Plugin-modular engine | N/A. |
| III. Authorization at the data boundary | Pass, and central. Every call executes the existing resolvers as the person, so their checks apply. The reach check narrows further, before execution. `is_admin` is forced false. New tables carry `created_by`/`updated_by` where a person changes them. The consent and connection mutations check the signed-in person. A Game Master's character-perspective write runs as the Game Master, but only after the reach check has narrowed it to that one character, and its result is reduced to the id (R6). |
| IV. ADRs and specs first | Spec 107 exists. **ADR owed** with US1: "MCP tools generated from GraphQL, and the instance as an OAuth authorisation server" (`docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md`). Spec 105's ADR on viewing as a player gets an amendment note for `SelfAsPlayer` (R6). |
| V. Verify before done | Native `cargo check`/`clippy` for the server and the new crate; `tsc`, eslint and vitest for web; each story's e2e spec green before its tasks are ticked. |
| VI. Own slice | Slice **`assistants`** (`pnpm e2e:assistants`), owning `assistants-*`, with the neighbours in R15. There is no standalone half, because every story needs the server. The slice says so, as `objectives` does. |
| VII. Telemetry | Pass. One span per call, counters with bounded labels (tool code names, outcomes). No ids or content (R13). Tests run with `TELEMETRY=false`. |
| DMCA guardrail | Not engaged. Nothing becomes visible outside a world; an assistant receives only what its person can already see. The guide says that what a person's assistant reads goes to that person's AI provider, which is the person's choice. |

Gate result: **pass**, with one ADR owed in US1. Re-checked after the
design: still pass.

## Project Structure

### Documentation (this feature)

```text
specs/107-mcp-from-graphql/
├── spec.md
├── plan.md            # this file
├── research.md        # R1–R16
├── data-model.md
├── contracts/{mcp,oauth,graphql}.md
├── quickstart.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code

```text
crates/thunderforge-mcp/                         # NEW, generic (TODO(shared): mcp-tools-from-graphql)
├── Cargo.toml
└── src/{lib,directive,surface,json_schema,selection,request,server}.rs (+ _tests)
crates/thunderforge-server/
├── migrations/2026-12-14-10000{0,1,2}-0000_assistant_*/{up,down}.sql
└── src/
    ├── mcp/mod.rs, scopes.rs, access.rs, grant.rs, reach.rs, executor.rs,
    │   provenance.rs, provenance_extension.rs, rate_limit.rs, audit.rs,
    │   import_link.rs, debug_mint.rs (cfg(debug_assertions))    (+ _tests)
    ├── mcp/oauth/{mod,metadata,register,authorize,token,revoke,store,bearer,client_metadata}.rs (+ _tests)
    │                                            # TODO(shared): mcp-oauth-authorization-server
    ├── graphql/mcp_surface_tables.rs, mcp_surface_tests.rs   # classification (R2)
    ├── graphql/assistants.rs, assistants_types.rs (+ _tests) # consent, connections, capabilities, usage
    ├── graphql/{types_lore,types_actors,types_items,types_abilities,objectives_types}.rs  # aiAssisted
    ├── graphql/{mutations_lore,mutations_actors,mutations_items,mutations_abilities,
    │            objectives,mutations_shelf_collections, …}.rs  # @mcp tags on chosen fields
    ├── graphql/queries/*.rs                     # @mcp tags on read fields
    ├── auth/viewer.rs                           # SelfAsPlayer for reads (R6)
    ├── auth/session_registry.rs, auth/password_change.rs, moderation/standing.rs  # end connections
    │                                            # (account deletion: foreign-key cascade)
    ├── play_pause/surface.rs                    # PackSurface.mcp_not_exposed
    ├── settings/features.rs, settings/registry/declarations.rs  # feature.ai_assistants, mcp.*
    ├── telemetry/instruments.rs                 # mcp spans and counters, allow-list
    └── world_events.rs                          # EVENT_CODE_ASSISTANT_WROTE = 45
packs/systems/genie/server/src/session/play_pause_surface.rs          # mcp_not_exposed
packs/systems/roll_for_shoes/server/src/settings/play_pause_surface.rs # mcp_not_exposed
apps/thunderforge/src/
├── mcp_mount.rs                                 # compose AppSchema + mount /mcp and /oauth
├── mcp_surface_tests.rs                         # merged-schema classification
└── main.rs, schema_roots.rs                     # register directive + ProvenanceExtension
apps/thunderforge/schema.graphql                 # regenerated with @mcp
apps/web/src/
├── api/assistants.ts, types/assistants.ts
├── pages/user/ConnectAssistantPage.tsx, AssistantsSettingsPage.tsx, assistants/*.tsx
├── pages/world/settings/AssistantsCard.tsx
├── pages/library/LibraryPage.tsx, ImportBook.tsx   # ?import= link
├── pages/world/{lore,actor,item,ability,objectives}/…  # show the tag
└── routes/AppRoutes.tsx, routes/pageLoaders.ts
packages/ui/src/ai-assisted-tag.tsx (+ .fixtures.tsx)
apps/demo/src/backend/handlers/assistants.ts     # aiAssisted null; assistants pages empty
apps/web/e2e/fixtures/mcpClient.ts
apps/web/e2e/assistants-{read,write,connect,player,source,guard}.spec.ts
scripts/e2e/slices.json, package.json            # assistants slice
docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md
docs/guides/ai-assistants.md
```

**Structure Decision**: the generic part (schema → tools) is a library
crate with no ThunderForge types, so it can move to the shared repository
unchanged. ThunderForge's rules (scopes, reach, provenance, OAuth stopgap)
live in the server crate under `mcp/`. The binary composes them over the
merged schema, as it composes the packs.

## Phases

1. **Foundation**: dependencies, crate skeleton, the `@mcp` directive
   spike, migration 1, scopes, the access gate and the feature flag.
2. **US1 + US6**: generator, executor (read), reach check, debug mint,
   `/mcp` mount, classification tests, deny lists, read tags, the ADR.
3. **US2**: migration 2, provenance (executor and extension), event 45,
   write tags, `aiAssisted` fields, the UI tag.
4. **US3**: the OAuth stopgap, consent page, connected assistants page,
   ending connections, rate limits, audit, world capabilities.
5. **US4**: `SelfAsPlayer` reads, character-perspective reach, a Game
   Master's character writes (run as the Game Master, narrowed to the
   character, results reduced), the player honesty e2e.
6. **US5**: migration 3, import link, library hand-off, attribution.
7. **US7**: the guide.
8. **Polish**: demo handlers, layout coverage, telemetry allow-list,
   usage for the operator, slice run, `gc`.

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| A new crate `thunderforge-mcp` | Keeps the generic generator free of ThunderForge types, so it can move upstream unchanged | Putting it in `thunderforge-server/src/mcp` would mix generic and domain code and make the later move a rewrite |
| A local OAuth authorisation server | MCP clients need one, and the instance is where people sign in | An external IdP burdens self-hosters; personal tokens skip consent and the standard client flow. The local code is marked for replacement by the shared crate |
