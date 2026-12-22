# Implementation Plan: Sharing a Connection With a World

**Branch**: `125-shared-connections` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/125-shared-connections/spec.md`

## Summary

A person shares one of their image generators (a spec 112 local AI key)
with a world; members ask it for pictures through the existing Generate
dialog and `generateImage`, under the sharer's rules (run at once or wait
for approval, a per-member daily cap, what members may target, sharer
first, pause). The only reach that widens is the worker's claim: a key
takes its owner's jobs, plus jobs admitted through a live share of that
very key (research D1). Every other path (read, cancel, accept, discard,
candidate, provenance, assistant reach) stays requester-only, so spec
124's tests hold unchanged and are extended by
[contracts/sharing-paths.md](contracts/sharing-paths.md). Sharing is a
generic facility (`sharing/` module, `ShareableKind` registry) that the
image generator opts into; a test-only kind proves a later kind needs no
change to it (US6). Endings are enforced by database triggers so every
path that revokes a key or removes a member ends its shares (D5).

## Technical Context

**Language/Version**: Rust (workspace edition, stable); TypeScript/React
(Vite) for the web app

**Primary Dependencies**: Axum, async-graphql, rmcp (assistant surface via
`@mcp`), sqlx (PostgreSQL), OpenTelemetry meters; React, `@thunderforge/ui`

**Storage**: PostgreSQL. One migration
`202612251000000000_connection_sharing` (later than every existing
migration, latest `202612231100000000`): `connection_shares`,
`shared_requests`, `worlds.connection_sharing_allowed`, job columns and
states, two notice kinds, `end_connection_share()` and two triggers
([data-model.md](data-model.md))

**Testing**: `cargo test` through `make test-rust STACK=checkout`
(server tests against the checkout's own stack); vitest for web units;
Playwright slice `pnpm e2e:shared-connections` with the debug local AI
worker

**Target Platform**: ThunderForge server (Linux container), web app
(Chromium)

**Project Type**: web service + web app (existing monorepo)

**Performance Goals**: a shared request reaches the sharer's waiting
worker within 1 s of admission (spec 112 FR-006, by waking the sharer's
claim); the claim stays one transaction with one bounded read of eligible
jobs (≤ 32 rows) for the fair pick

**Constraints**: spec 124's guarantees for everything not shared
(FR-002, FR-041); no new LISTEN connection; telemetry labels from fixed
lists only (FR-052); refusal records never hold a target id; prompts never
reach the sharer in ThunderForge except while awaiting approval (FR-050,
see OD1)

**Scale/Scope**: one shareable kind; ~9 GraphQL fields (all `@mcp`), 1 new
scope, 3 new reach id kinds; 3 web surfaces (account Connections, Generate
dialog, world Connections)

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Status |
|---|---|---|
| I. ECS owns simulation, React owns chrome | No engine or board change | ✓ n/a |
| II. Plugin-modular engine | No engine change | ✓ n/a |
| III. Ownership & authorization at the data boundary | The ownership boundary changes by the owner's decision (spec 112 FR-005 amended): enforced in the claim statement itself (share live, key match, approval) and by triggers for endings; new tables carry `created_by`/`updated_by` | ✓ justified, ADR (D17) |
| IV. Real ADRs and specs | Spec 125 clarified; ADR for the ownership change lands with the code (D17); spec 112 FR-005 and spec 124 FR-001 annotated | ✓ |
| V. Verify before claiming done | Tests first for every story, red run logged; `cargo check` server, `tsc` web, UI exercised in dev | ✓ |
| VI. Every feature proven by its own slice | See below | ✓ |
| VII. Telemetry on, anonymous | Two counters with fixed-list labels (D15); no world, person, share or prompt; worker unchanged (sends nothing of its own) | ✓ |
| VIII. Assistants and the app do the same things | Every action has both paths (D13, [contracts/graphql.md](contracts/graphql.md)); no exception claimed | ✓ |
| Never an AI Game Master | A shared generator makes pictures people ask for; it decides nothing at the table | ✓ |
| DMCA guardrail | Pictures stay in the world they were asked in; nothing is published beyond a world | ✓ n/a |

- **VI. Every feature is proven by its own slice** — slice
  `shared-connections` (`pnpm e2e:shared-connections`, integration only).
  Own specs: `shared-connections-share.spec.ts` (US1),
  `shared-connections-approval.spec.ts` (US2),
  `shared-connections-limits.spec.ts` (US3, US4),
  `shared-connections-game-master.spec.ts` (US5). Neighbours, by seam:
  `connections-page.spec.ts` (the account Connections page gains share
  controls on local AI cards), `image-generation-local-ai.spec.ts` (key
  cards), `image-generation-portrait.spec.ts` (the Generate dialog gains a
  generator choice), `image-generation-provenance.spec.ts` (the record
  gains "shared by"), `image-generation-assistant.spec.ts`
  (`generateImage` input gains `shareId`), `world-connections.spec.ts`
  (the world Connections page opens to members). No standalone half: every
  story needs the server and a worker. **Cross-cutting**: the migration and
  `schema.graphql` are cross-cutting paths in `scripts/e2e/slices.json`,
  so the batch-end proof before merging is the full suite; the slice is
  the gate while iterating. Confirm neighbours with `pnpm e2e:which --diff`
  at the proof task.

**Post-design re-check**: unchanged. The design adds no second source of
truth, no new listener, and no path that reaches another's connection
except the claim clause, which requires a live share of that exact key.

## Project Structure

### Documentation (this feature)

```text
specs/125-shared-connections/
├── spec.md
├── plan.md              # this file
├── research.md          # decisions D1–D20, owner decision OD1
├── data-model.md        # tables, columns, triggers
├── quickstart.md        # how to prove it
├── contracts/
│   ├── graphql.md       # schema, tools, scopes, reach
│   ├── sharing-paths.md # spec 124's probes, extended
│   └── ui.md            # the three surfaces and test ids
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/thunderforge-server/
├── migrations/202612251000000000_connection_sharing.{up,down}.sql
├── src/sharing/                         # the facility (new)
│   ├── mod.rs                           # share, update, pause, stop, end
│   ├── kinds.rs                         # ShareableKind trait + registry (+ cfg(test) test_echo)
│   ├── rules.rs                         # pure: cap, targets, approval routing
│   ├── queue.rs                         # pure: fair pick, sharer first
│   ├── admission.rs                     # shared-request admission (D9)
│   ├── approval.rs                      # approve, decline, lapse sweep
│   ├── notices.rs                       # shared_request_waiting, share_stopped
│   ├── metrics.rs                       # fixed-list labels (D15)
│   ├── graphql.rs                       # queries and mutations, @mcp
│   ├── tests.rs, sharing_paths_tests.rs # contract probes
├── src/image_generation/
│   ├── shared.rs                        # the local_ai ShareableKind adapter (new)
│   ├── admission.rs                     # shareId branch → sharing::admission
│   ├── worker_routes.rs                 # try_claim: D1 clause 2, queue::pick, deadline at claim
│   ├── sweep.rs                         # D8 not-claimed rule, queue limit, lapses
│   ├── jobs.rs                          # JobRow columns, DECLINED/LAPSED
│   ├── graphql.rs                       # status.generators, input.shareId, job.sharedRequest
│   ├── provenance.rs                    # sharedBy, workerName for the sharer only
│   └── metrics.rs                       # outcome/refusal lists
├── src/connection_refusals.rs           # limit excludes share.* paths (D3)
├── src/mcp/reach.rs                     # ConnectionShare, SharedRequest, OwnConnection
├── src/mcp/scopes.rs                    # images:share
├── src/settings/features.rs             # feature.connection_sharing
├── src/telemetry/instruments.rs         # two counters
└── .sqlx/                               # regenerated

apps/thunderforge/schema.graphql         # regenerated

apps/web/src/
├── api/connectionSharing.ts             # queries/mutations (new)
├── api/imageGeneration.ts               # shareId, generators, sharedRequest
├── api/featureFlags.ts                  # FEATURE_CONNECTION_SHARING
├── pages/user/connections/
│   ├── kinds.ts                         # `shareable` declaration on local-ai
│   ├── LocalAiSuitesSection.tsx         # share button + shares list
│   ├── ShareConnectionDialog.tsx        # (new, lazy)
│   ├── ConnectionSharesList.tsx         # (new)
│   └── WaitingForYouSection.tsx         # (new)
├── pages/world/connections/
│   ├── WorldConnectionsSection.tsx      # open to members; shared section
│   └── SharedGeneratorsCard.tsx         # (new, lazy)
├── components/images/
│   ├── GenerateImageDialog.tsx          # generator choice, OD1 line, approval states
│   └── GeneratorChoice.tsx              # (new)
└── hooks/useImageGeneration.ts          # shareId, remembered choice

apps/web/e2e/shared-connections-*.spec.ts
scripts/e2e/slices.json                  # slice `shared-connections`
package.json                             # e2e:shared-connections(:integration)
docs/adrs/<date>-<next>-shared_generators.md
docs/guides/local-ai-suite.md            # "Sharing your generator with a world"
docs/guides/telemetry.md                 # two counters
```

**Structure Decision**: the facility is a module of the existing server
crate (`src/sharing/`) beside `image_generation/`, which supplies the one
adapter; pure rules live in their own files so they are tested without a
database. Web additions sit beside the existing Connections and Generate
components, each new panel lazy-loaded.

**Slice**: `scripts/e2e/slices.json` gains `shared-connections` (own
prefix `shared-connections-`, the neighbours above with their seams,
`paths` covering `src/sharing/**`, the new web files and the image
generation files changed here), and the root `package.json` gains
`e2e:shared-connections` and `e2e:shared-connections:integration`.

## Complexity Tracking

| Choice | Why needed | Simpler alternative rejected because |
|---|---|---|
| Database triggers end shares (D5) | Key revocation, disabling, account deletion and member removal each have several code paths; FR-020 must hold on all | Call sites only: spec 124 R7 already found a missed path; a missed ending here would leave a player's job claimable after the share ended |
| A generic `shared_requests` table beside the job (D4) | US6: a later kind reuses approval, caps and ending without a migration | Approval columns on `image_generation_jobs`: the next kind would rebuild them |
