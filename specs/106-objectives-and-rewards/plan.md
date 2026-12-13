# Implementation Plan: Objectives, Rewards and Where Things Came From

**Branch**: `spec-106-objectives` (from `main` at `cdf788ba`; lands signed, story by story) | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/106-objectives-and-rewards/spec.md`

## Summary

The Game Master writes objectives with sub-tasks, shows them with spec
105's reveals, settles their progress, and grants rewards. The server
applies each reward to the characters and records it. An activity log
and inventory movements make every step and every arrival traceable.
Objectives join the link model.

Technically:
- **Storage:** two additive migrations (objectives with the log; rewards
  with inventory movements), plus new targets on `world_reveals` and new
  sources and a target on `world_lore_links`.
- **Visibility:** one `ObjectiveSight` per read, built from reveals.
- **Rewards:** a new `rewards` block in the system manifest says where a
  system keeps its currency and advancement. Granting and revoking are one
  transaction each.
- **Live updates:** event code 44 carries a nudge with no ids. Clients
  refetch their own filtered view.

Research decisions are R1–R13 in [research.md](research.md); the API is
in [contracts/graphql.md](contracts/graphql.md); the tables are in
[data-model.md](data-model.md).

## Technical Context

**Language/Version**: Rust (edition 2024, stable), TypeScript 5 / React 19

**Primary Dependencies**:
- Axum + async-graphql + Diesel (server)
- React Router, `@thunderforge/ui`
- No new dependency.

**Storage**: PostgreSQL (Diesel migrations; diesel CLI 2.3.13, matching the Dockerfile pin)

**Testing**:
- `cargo test -p thunderforge-server` (via `make test-rust STACK=checkout`)
- `cargo test -p thunderforge-pack-system-spec`
- vitest (web units)
- Playwright: the `objectives-*` specs

**Target Platform**: Chromium; 320–2560 px

**Project Type**: Web application (Rust server + React SPA) + system packs

**Performance Goals**:
- A change reaches every client that may see it within 2 s (SC-002). The event poll is 100 ms; one refetch follows.
- The log pages 50 entries at a time and filters in SQL (US5 scenario 5).

**Constraints**:
- **Visibility** is decided on the server for every read, log and live update (FR-010, SC-003). Event payloads carry nothing (R4).
- **No system names in shared code** (system registry check): units come from manifests (R6).
- **File length** ≤ 1000 lines: `markdown/links.rs` (980) is split (R10). New server modules are split by concern: objectives, rewards, log, tracing.
- **Signing.** Signed commits through gitops; no pushes from this session.
- **Shared box.** One build job; cargo and e2e under the memory watchdog; e2e on one shard.

**Scale/Scope**:
- Up to about 100 objectives per world, 1,000+ log entries.
- 2 migrations, about 20 resolvers, 4 new web pages or panels, and 4 changed ones.

## Constitution Check

| Principle | Status |
|---|---|
| I. ECS owns simulation | Pass. No board change (board markers are a later spec); the play dock is React chrome. |
| II. Plugin-modular engine | N/A. No engine change. |
| III. Authorization at the data boundary | Pass, and central. Every mutation is checked against the world's runner role on the server, and every read goes through `ObjectiveSight`. New tables carry `created_by`/`updated_by`. A reward is applied and recorded by the server in one transaction (R7). |
| IV. ADRs and specs first | Spec 106 exists. **ADR owed**: "System-declared rewards" (the manifest block, R6), landing with US4. The visibility rules extend spec 105's ADR on reveals; an amendment note is added there. |
| V. Verify before done | Server tests per story; `tsc`, eslint and vitest for web; each story's e2e spec run green before its tasks are marked. |
| VI. Own slice | Slice **`objectives`** (`pnpm e2e:objectives`), owning `objectives-*`. Its neighbours are listed in research R12. No standalone half: every story needs the server. That is stated in the slice, as `world-views` does for its routes. |
| VII. Telemetry | No new telemetry. Event code 44 is counted by the existing per-code counter. |

Gate result: **pass**, with one ADR owed in US4. Re-checked after design,
still pass.

## Project Structure

### Documentation (this feature)

```text
specs/106-objectives-and-rewards/
├── spec.md
├── plan.md            # this file
├── research.md        # R1–R13
├── data-model.md
├── contracts/graphql.md
├── quickstart.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code

```text
crates/thunderforge-pack-system-spec/src/rewards.rs (+ _tests)       # manifest block (R6)
packs/systems/{dnd5e,roll_for_shoes,blades_in_the_dark}/system.json  # their rewards blocks
packs/systems/README.md                                              # documents the block
crates/thunderforge-server/
├── migrations/2026-12-13-100000-0000_objectives/{up,down}.sql
├── migrations/2026-12-13-100001-0000_rewards/{up,down}.sql
└── src/
    ├── auth/objective_visibility.rs (+ _tests)       # ObjectiveSight (R2)
    ├── auth/reveals.rs                               # + Objective, ObjectiveTask
    ├── objectives/{mod,store,log,rewards,grant,tracing,manifest}.rs   # domain, sync fns
    ├── graphql/objectives.rs, objectives_types.rs (+ _tests)          # queries/mutations, types
    ├── graphql/rewards.rs (+ _tests), graphql/objective_log.rs, graphql/tracing.rs
    ├── graphql/reveals.rs                            # new targets
    ├── graphql/backlinks.rs                          # LinkKind::Objective, giver/place
    ├── graphql/mutations_inventory.rs, mutations_pickup.rs   # movement reasons
    ├── markdown/{links,link_reader}.rs               # split; objective source/target
    └── world_events.rs                               # EVENT_CODE_OBJECTIVES_CHANGED
apps/web/src/
├── api/{objectives,rewards,objectiveLog,tracing}.ts, types/objectives.ts
├── pages/world/objectives/{ObjectivesPage,ObjectiveDetailPage,ObjectiveEditor,TaskList,
│     RewardsCard,GrantDialog,ObjectiveLogPage,ObjectiveLogList,objectiveFilters}.tsx
├── components/world/PlayDock/ObjectivesPanel.tsx  # + useDockSections
├── pages/world/home/PlayerObjectivesSection.tsx   # "What we're after"
├── pages/world/actor/{InventoryOrigin,ActorLogCard}.tsx, pages/world/item/ItemReceipts.tsx
├── hooks/useObjectivesNudge.ts                    # refetch on code 44
├── layouts/world-frame/worldAreas.ts, routes/AppRoutes.tsx, routes/pageLoaders.ts
apps/demo/src/backend/handlers/objectives.ts       # reads answered empty or from demo state
apps/web/e2e/objectives-{write,show,progress,rewards,log,trace,links}.spec.ts
scripts/e2e/slices.json, package.json              # objectives slice + scripts
docs/adrs/20261213-1xx-system-declared-rewards.md
docs/guides/objectives.md                          # GM and player guide
```

**Structure Decision**: the existing web application layout. Domain logic
(visibility, settling, granting, splitting, revoking) lives in plain sync
functions under `objectives/`, tested without GraphQL. The GraphQL layer
only checks who is asking and calls them.

## Phases

1. **Foundation.** Migrations, schema, models, `ObjectiveSight`, reveal
   targets, event code. Server tests.
2. **US1** Write and organise (server and web), destination page, frame area.
3. **US2** Show: reveals UI on objectives and sub-tasks, play dock panel,
   player home section, nudge refetch.
4. **US3** Progress: settle and status mutations and controls.
5. **US4** Rewards: manifest block, planned rewards, grant and revoke, the ADR.
6. **US5** Log: the log query, its page, and the character's log card.
7. **US6** Tracing: movements on every arrival, origins, item receipts.
8. **US7** Links: the link model split and extension, backlinks.
9. **Polish.** Guide, demo handlers, layout coverage, the slice run.

## Complexity Tracking

None.
