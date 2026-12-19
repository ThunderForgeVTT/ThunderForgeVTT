# Implementation Plan: Assistant surface hardening

**Branch**: `121-assistant-surface-hardening` | **Date**: 2026-12-19 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/121-assistant-surface-hardening/spec.md`

## Summary

This spec closes gaps G1 to G8 from `docs/architecture/assistants-mcp-graphql.md`. Each
gap gets its guard test first and then the smallest fix. Two gaps are defects in what
callers get:

- G1: removal tools say they are not destructive.
- G2: every connection is told it cannot delete.

Two are defects in guards:

- G7: refusals before the executor are not audited.
- G8: the rate limiter fails open and never forgets a connection.

The other four (G3, G4, G5, G6) are missing coverage, and each is closed with a test that
scans or sweeps, so new code joins it without anyone remembering to add it. No resolver's
behaviour changes for the web app.

User Story 7 was added by the owner: the Game Master's assistant may adopt staged
content. `adoptStagedContent` and `adoptAllStagedContent` are tagged under `items:write`,
which takes the tool count from 170 to 172. Reach learns the staged piece's id. A closed
list of Game-Master-only tools refuses every connection that is not a Game Master's own
in a world they run. The resolver marks each adopted piece AI-assisted when an assistant
calls.

## Technical Context

**Language/Version**: Rust 1.100, edition 2024 (workspace)

**Primary Dependencies**: async-graphql 7, rmcp 3.12 (MCP server types), mbr-mcp-core
and mbr-mcp-http v0.2.0 (shared), axum 0.8, tower 0.5 (`ServiceExt::oneshot` for the
HTTP test), sqlx (Postgres). No new dependency.

**Storage**: PostgreSQL. `assistant_calls` already exists. No migration.

**Testing**: `cargo test -p thunderforge-mcp`; server lib tests through `make test-rust
STACK=checkout` (`mcp::`, `graphql::mcp_surface`); app bin tests (`mcp_mount`,
`mcp_reach_honesty_tests`, `mcp_surface_tests`); e2e for the assistants specs, one file at
a time.

**Target Platform**: Linux server (native). The engine is not touched.

**Project Type**: web service (Axum + GraphQL), with a generic library crate
(`thunderforge-mcp`).

**Performance Goals**: The rate limiter's check stays O(1) amortised. Pruning is O(n) in
live buckets, and it runs only when a new connection's bucket is added.

**Constraints**: Answers to legitimate callers do not change, apart from the hints and the
greeting. GM-only data is never exposed. The generic crate stays free of ThunderForge
scope names (it is proposed upstream as `TODO(shared): mcp-tools-from-graphql`).

**Scale/Scope**: 170 tools (172 after US7), 9 scopes, about 13 resolver branch sites.

## Constitution Check

- **III. Ownership & Authorization at the Data Boundary**: unchanged. Authorisation stays
  in the resolvers. This spec only adds tests, records refusals, and tightens a limiter.
  PASS.
- **IV. ADRs and specs before divergent implementation**: this spec. ADR-121 gains a dated
  note for the fifth difference and the order of checks. Its Decision text is not
  rewritten. PASS.
- **V. Verify before claiming done**: the server is checked natively, `make lint-host` and
  `make lint-wasm` run, and the schema contract check runs. No engine change. PASS.
- **VI. Every feature is proven by its own slice**: slice `assistants` (`pnpm
  e2e:assistants`). Its own specs are `assistants-*`. Neighbours touched:
  `dndbeyond-import-assistant.spec.ts` (the only `@mcpExpand` user, now in the leak sweep)
  and `image-generation-assistant-link.spec.ts` (its tools change hint). There is no
  standalone half, because every story needs the server. Under the box's limits this
  change is proven one file at a time (`--only=<name>`), not the whole slice in one run.
  The `@mcp` tags and descriptions of the two adopt tools change the printed SDL
  (`apps/thunderforge/schema.graphql`). That is checked by the GraphQL contract script,
  and US7's own proof is `dndbeyond-import-assistant.spec.ts`.

The gate passes, with no violations to justify.

## Project Structure

### Documentation (this feature)

```text
specs/121-assistant-surface-hardening/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── mcp-surface.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-mcp/src/
├── surface.rs            # G1: ToolDescriptor.destructive, McpSurface::mark_destructive
├── surface_tests.rs      # G1 unit tests
├── server.rs             # G7: ToolExecutor::refused_early, called on early refusals
└── server_tests.rs       # G1 (hint) and G7 (hook called) tests

crates/thunderforge-server/src/
├── mcp/mount.rs          # G1: apply the destructive rule; G2: instructions from scopes
├── mcp/mount_tests.rs    # G2 tests
├── mcp/mount_http_tests.rs  # G7: /mcp over HTTP, a refused row
├── mcp/executor.rs       # G7: refused_early writes the audit row
├── mcp/rate.rs           # G8: fail closed, prune
├── mcp/branch_sites.rs   # G5: the closed list
├── mcp/branch_sites_tests.rs  # G5: the source scan
├── mcp/player_leak_tests.rs   # G3: every query tool, every scope, write answers
├── mcp/oauth/bearer.rs   # G7 test support: a switch override for tests
├── mcp/reach.rs          # US7: IdKind::StagedContent, GAME_MASTER_ONLY
├── mcp/executor.rs       # US7: refuse a Game-Master-only tool to any other connection
├── mcp/staged_adopt_tests.rs  # US7: adopt over the executor, every refusal
├── graphql/mutations_staged_content.rs  # US7: @mcp tags, wording, AI-assisted mark
├── graphql/mcp_surface_tables.rs  # G6 JSON_ARGUMENTS (G1 DISCARDING is in mcp/mount.rs)
└── graphql/mcp_surface_tests.rs   # G1 and G6 table tests

apps/thunderforge/src/
├── mcp_reach_honesty_tests.rs  # G4 account-scoped tools; G6 ids that reach nothing
└── mcp_surface_tests.rs        # G6 for the merged schema (packs)

docs/architecture/assistants-mcp-graphql.md  # Gaps marked closed; fifth difference
docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md  # dated note
docs/guides/dndbeyond-import.md  # US7: the GM can ask their assistant to adopt
```

**Structure Decision**: Everything goes into the existing MCP modules. Two new files hold
the branch-site list and the HTTP test. No new crate.

## Complexity Tracking

None.
