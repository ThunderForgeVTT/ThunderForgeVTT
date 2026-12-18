# Implementation Plan: D&D Beyond Character Import and Assistant Actor Management

**Branch**: `118-dndbeyond-character-import` | **Date**: 2026-12-18 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/118-dndbeyond-character-import/spec.md`

## Summary

A D&D Beyond username (and, optionally, a write-only `CobaltSession`) on
Profile → Connections lets a person paste a character link on an actor. The
server queues a Postgres job, claimed with `SKIP LOCKED` by an in-process
worker, which fetches exactly `https://www.dndbeyond.com/sheet-pdfs/<user>_<id>.pdf`
behind an SSRF guard, reads it with spec 048's 5e reader and plans it against
the actor. The job pauses at *ready for review*; the person (or, under
FR-061, their assistant) accepts, and the worker applies it through spec
048's apply. State reaches the page over a per-job subscription on the
existing socket. The actor keeps its D&D Beyond link and offers Resync.
Assistant tools cover the import, the link, actor upkeep, assignment and
deletion. The session is envelope-encrypted with the shared `mbr-seal` v0.3.0 behind a
`SecretSealer` port (ADR-125) in a table under row-level security. Everything is behind `feature.dndbeyond_import` (default
off). Research found the export carries no portrait, masteries or containers,
so only the appearance gap (G2) is built.

US9 (owner direction, 2026-12-18) redesigns the Connections page around the
registry spec 114 began (`pages/user/connections/kinds.ts`). Each kind also
declares its group and what it holds, and the groups are declared in one
list. The page draws grouped cards in spec 115's components (`Card`
`surface="parchment"`, `StatusBadge`). Each kind's panel reports its live
status and one primary action through `useReportConnection`, from data it
already loads. A pure `shownGroups(kinds, groups, flags)` decides what is
drawn, so the registry rule is a unit test. Kinds keep their fragment
addresses; the admin pages' section stream (one path per section) is not
adopted (Out of Scope).

## Technical Context

**Language/Version**: Rust 2024 (server), TypeScript 5 + React 19 (web)

**Primary Dependencies**: Axum, async-graphql, sqlx (macros, offline
`.sqlx/`), reqwest (rustls, redirects off), mbr-seal v0.3.0 (by tag), sha2; graphql-ws on the
web. No new dependency.

**Storage**: PostgreSQL (four table changes, one new role where allowed,
RLS); RustFS for the pending PDF (`dndbeyond-pending/`) and, on apply, spec
048's kept-file key.

**Testing**: `cargo test` (server lib, through `make test-rust`), vitest,
Playwright e2e slice `dndbeyond-import` with a Node stand-in for D&D Beyond.

**Target Platform**: Linux server; Chromium web.

**Project Type**: web service + web app (existing monorepo).

**Performance Goals**: job state on screen within 2 s (SC-009); link to
review in under a minute (SC-001); fetch ≤ 20 s.

**Constraints**: fetch only the exact host and path (FR-012); 10 MB / 20
pages (spec 048 bounds); 3 open jobs and 10 jobs/hour per person; 2 working
jobs per process; the session never leaves the server or reaches a log.

**Scale/Scope**: a handful of imports per session per table; no bulk path.

## Constitution Check

| Principle | Status |
|---|---|
| I. ECS owns simulation | Pass: no canvas state. Deleting an actor removes its tokens through the server, which announces them; the engine reacts to the events. |
| II. Plugin-modular engine | N/A: no engine change. |
| III. Ownership at the data boundary | Pass: every new mutation checks permission server-side (`require_may_import`, GM checks, holder checks); new tables carry `created_*`/`updated_*` or are per-user rows keyed by `user_id`; the credential table adds RLS. |
| IV. ADR and spec first | Pass: ADR-125 (third-party credentials, proposed, on main) governs the session, its table and the fetch. |
| V. Verify before done | Pass: server `cargo check`/tests, web `tsc`/vitest, and the UI exercised in the slice. |
| VI. Own slice | Pass: `e2e:dndbeyond-import` (integration) plus the reader's existing standalone; neighbours listed below. |
| VII. Telemetry | Pass: counts by outcome, reason and state duration only; no username, id, link, name, file or session (FR-021, FR-124). Tests run with `TELEMETRY=false`. |
| DMCA guardrail | N/A: nothing leaves a world. |

Post-design re-check: unchanged. The one judgement call, an outward fetch to
a third party, is opt-in per instance and documented (research R3).

## Project Structure

### Documentation (this feature)

```text
specs/118-dndbeyond-character-import/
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
├── migrations/<v>_dndbeyond_import.{up,down}.sql
└── src/
    ├── secret_sealer.rs (+ _tests)     # SecretSealer port + MbrSealer adapter over mbr-seal
    ├── user_credentials.rs (+ _tests)  # RLS-scoped access, redaction newtype
    ├── dndbeyond/
    │   ├── mod.rs                      # Hub (watch channels, wake), limits, spawn_background
    │   ├── link.rs (+ _tests)          # parse links, canonical form, sheet URL
    │   ├── fetch.rs (+ _tests)         # the SSRF-guarded fetch
    │   ├── connection.rs               # username + session metadata
    │   ├── jobs.rs (+ _tests)          # rows, state moves, claim
    │   ├── worker.rs                   # download → parse → review; importing → apply
    │   ├── sweep.rs                    # expiry, silence, purge
    │   ├── telemetry.rs
    │   └── graphql.rs (+ _tests)       # queries, mutations, subscription
    ├── sheet_import/{apply,snapshot,rollback,records}.rs  # source, clearDescription, description snapshot, assistant
    ├── graphql/mutations_actors.rs     # deleteActor, setActorDndBeyondLink
    ├── graphql/mcp_surface_tables.rs   # classifications
    ├── mcp/import_link.rs              # sheet links
    ├── settings/{features,feature_cards,registry}  # feature.dndbeyond_import
    └── users/{mod,export_content}.rs   # export: username, session metadata
packs/systems/dnd5e/system.json         # trait_data.appearance + mapping (G2)
apps/thunderforge/src/main.rs           # spawn worker + sweep
apps/web/src/
├── api/dndBeyond.ts                    # GraphQL calls (no component imports GraphQL)
├── services/dndBeyondImportJobs.ts     # job store: dispatch + subscribe, fed by the subscription
├── engine/world/sync/subscriptionClient.ts  # subscribeToDndBeyondImportJob on the shared socket
├── hooks/{useDndBeyondConnection,useDndBeyondImportJob}.ts
├── pages/user/ConnectionsPage.tsx      # US9: grouped cards drawn from the registry
├── pages/user/connections/{kinds.ts,shown.ts,ConnectionCard.tsx,useReportConnection.ts}  # US9 registry, groups, card shell, status hook
├── pages/user/connections/{AssistantsSection,LocalAiSuitesSection,DndBeyondSection}.tsx  # panels; each reports its status
├── pages/world/actor/import/{SheetImportPage.tsx,DndBeyondLinkPanel.tsx,JobProgress.tsx,PlaceholderDecisions.tsx}
└── pages/world/actor/...               # actor settings: D&D Beyond link, Resync, Delete
scripts/dndbeyond-stub.mjs, scripts/e2e-parallel.mjs, scripts/e2e/slices.json
apps/web/e2e/dndbeyond-import-*.spec.ts, connections-page.spec.ts (US9)
apps/web/e2e-layout/routes.ts           # US9: the D&D Beyond flag on the measured page
docs/guides/dndbeyond-import.md (ADR-125 already on main)
```

**Structure Decision**: server code in a `dndbeyond` module beside
`sheet_import` and `image_generation`, reusing spec 048's pipeline rather
than a new crate: the reading and the mapping already sit in game-neutral
crates, and the new code is adapter work (HTTP, jobs, storage). The
credential store is its own module because it is not D&D Beyond specific.

**Slice**: `scripts/e2e/slices.json` gains `dndbeyond-import`, owning
`dndbeyond-import-`, with neighbours (the pipeline it feeds),
`connections-page.spec.ts` (the page it adds a section to),
`actor-detail-routes.spec.ts` (the actor screen's new controls),
`user-data-export.spec.ts` and `library-account-deletion.spec.ts` (the
personal data it adds), and `assistants-write.spec.ts` (new tools). Neighbours are named by spec file, not by every file of their slice: `sheet-import-review.spec.ts` and `sheet-import-reimport.spec.ts` stand for the pipeline.

## Phases

1. Setup and the flag; migration and `.sqlx`.
2. Foundations, TDD: link parser, SSRF fetch, SecretSealer port, credential store
   with RLS, job rows and moves.
3. US3 Connections (username) → US1 link import (job, worker, subscription,
   UI) → US2 placeholder decisions → US7 link and resync.
4. US4 appearance field; US5/US6 assistant tools and classification; actor
   deletion and assignment.
5. US8 session; redaction tests.
6. US9 Connections redesign: registry groups and holds, `shownGroups` unit
   test, card shell and status hook, panels report, page drawn by group;
   e2e and layout tier updated; one screenshot pass at desktop and 375 px.
7. Slice, guides, telemetry disclosure; proof.

**Owner steps (vtt-dev)**: a `MASTER_KEY` in the thunderforge SOPS secret in
fluxified, exposed to the deployment (research R8). **Split out (owner, yes)**:
the non-superuser role for compose, dev and e2e (ADR-125 section 4) is its
own follow-up spec (research R7).

## Complexity Tracking

| Choice | Why needed | Simpler alternative rejected because |
|---|---|---|
| A per-job subscription rather than a world event | Jobs are one person's (FR-045) | A world event reaches every member of the world |
| A probe role in the RLS test only | The test database connects as a superuser, which skips RLS | `FORCE` alone would leave the policy untested where tests run |
| A debug-only origin override for the stand-in | e2e must never reach dndbeyond.com | A runtime setting would let production be pointed anywhere |
