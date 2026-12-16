# Implementation Plan: One Cutover from Diesel to sqlx

**Branch**: `109-sqlx-cutover` | **Date**: 2026-12-15 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/109-sqlx-cutover/spec.md`

## Summary

Replace Diesel 2.3 with sqlx 0.9 across the server library, the server
binary and both game systems' server crates, in one branch that lands once
(the owner's decision). Queries become build-time-checked sqlx macros with
offline metadata committed in `.sqlx/`; synchronous calls inside
`spawn_blocking` become awaited async calls; the r2d2 pool becomes a
`PgPool` sized by the same rules; the 173 migrations are renamed (SQL
unchanged) for the sqlx migrator, which the binary embeds and runs at
start; existing databases baseline their Diesel history into the
migrator's table on first start without running anything. Diesel, the
generated `schema.rs`, `diesel-derive-enum` and the `diesel_cli` pin leave
the repository in the last phase. Nothing users see changes. The NOTIFY
wake (US5) follows after landing.

Inside the branch both drivers coexist while areas are converted one at a
time and proven by their own tests and slices (research R12); main never
sees two drivers.

## Technical Context

**Language/Version**: Rust 1.100, edition 2024 (workspace as today)

**Primary Dependencies**: sqlx 0.9.x (`runtime-tokio`, `tls-rustls`,
`postgres`, `macros`, `migrate`, `chrono`, `uuid`, `json`); removed:
`diesel`, `diesel_migrations`, `diesel-derive-enum`, `r2d2`

**Storage**: PostgreSQL (unchanged schema; new `_sqlx_migrations`
bookkeeping table)

**Testing**: `cargo test` against the per-checkout test database
(`make test-rust STACK=checkout`); Playwright e2e slices, then the full
suite; the GraphQL contract check; new round-trip parity tests (R8) and
baseline tests (R10)

**Target Platform**: Linux server, container image built with cargo-chef

**Project Type**: web service (Axum + async-graphql), Cargo workspace

**Performance Goals**: no regression in request latency; build peak memory
not higher than main (SC-006)

**Constraints**: GraphQL schema byte-identical (FR-003); database schema
unchanged (FR-004); builds offline (FR-013); every existing database
upgrades in place (FR-008); shared 31 GB machine, heavy runs under the
watchdog with `CARGO_INCREMENTAL=0`

**Scale/Scope**: 464 files across 4 crates with queries (server library,
server binary, Genie, Roll for Shoes) plus doc mentions in 2 more; 625
`spawn_blocking`, 80 transactions, 39 dynamic queries, 71 raw SQL calls,
173 migrations (research table)

## Constitution Check

| Principle | Status |
|---|---|
| I. ECS owns simulation | Not touched: server-only change. |
| II. Plugin-modular engine | Not touched. |
| III. Ownership at the data boundary | **Must hold through the move.** Every authorisation check moves with its query unchanged (FR-001). Proven by the existing authorisation and leak tests (e.g. `lore_secret_leak_tests`, play-pause gated surface, MCP reach honesty) passing unchanged, plus the full e2e suite. |
| IV. ADRs before divergent implementation | **Required**: replacing an established dependency. ADR `docs/adrs/20261215-122-sqlx_cutover.md` lands in the same change (FR-019), with the R14 build measurements. |
| V. Verify before claiming done | Full Rust suite, full e2e suite, contract, lint, CI, and the vtt-dev baseline rehearsal (FR-017/FR-018). |
| VI. Every feature proven by its own slice | No new user surface, so no new slice. Each area phase is proven by the existing slices its code serves (Phase 3 table); landing by the full suite. Upgrade in place is not a browser journey: it is proven by `db/baseline.rs` tests and the quickstart rehearsal, recorded in the ADR. |
| VII. Telemetry | The pool's instruments keep their names (R5); dashboards unchanged. |
| Technology constraints | **Amendment (MINOR, 1.5.1 → 1.6.0)**: "Backend: Rust (Axum + async-graphql + Diesel/PostgreSQL)" becomes "…+ sqlx/PostgreSQL"; "Migrations: Diesel migrations under … one directory per change, with paired up.sql/down.sql" becomes "sqlx migrations under …, one pair of `<version>_<name>.up.sql`/`.down.sql` files per change". Sync Impact Report updated. |

Gate: **pass**, with the ADR and the amendment as deliverables of this
change. Re-checked after Phase 1 design: no new violation.

## Project Structure

### Documentation (this feature)

```text
specs/109-sqlx-cutover/
├── plan.md            # this file
├── research.md        # R1–R15: decisions and measurements
├── data-model.md      # migration history, files, metadata
├── quickstart.md      # how to prove each success criterion
├── contracts/
│   └── operations.md  # server start, `thunderforge migrate`, make targets, container
└── tasks.md           # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                  # workspace deps: sqlx in, diesel out
.sqlx/                                      # NEW: committed query metadata
crates/thunderforge-server/
├── migrations/<V>_<name>.{up,down}.sql     # RENAMED from <diesel-name>/{up,down}.sql
├── src/db/                                 # NEW: pool, acquire, error mapping, baseline
│   ├── mod.rs
│   ├── baseline.rs                         # Diesel history → _sqlx_migrations (R10)
│   └── errors.rs                           # RowNotFound / SQLSTATE → today's messages (R9)
├── src/schema.rs                           # DELETED (Phase 4)
├── src/models.rs                           # derives: FromRow / sqlx::Type
├── src/state.rs                            # DbPool = PgPool
├── src/test_support.rs                     # runtime Migrator, lazy small pool
├── src/telemetry/pool_events.rs            # timed acquire, PoolTimedOut count (R5)
└── src/**                                  # every query module, by area (phases)
crates/thunderforge-pg/                     # sizing rules → PgPoolOptions
apps/thunderforge/src/main.rs               # pool, baseline + migrator at start, `migrate` subcommand
packs/systems/genie/server/                 # own tables, converted with the library
packs/systems/roll_for_shoes/server/
Dockerfile, scripts/container-entrypoint.sh # no diesel_cli
scripts/sqlx-rename-migrations.mjs          # NEW: mechanical rename (also for main's later migrations)
scripts/check-sqlx-offline.mjs              # NEW: stale-metadata check
scripts/test-db.mjs, scripts/journeys.mjs, scripts/e2e/*  # `thunderforge migrate`, no schema regeneration
scripts/check-file-length.sh                # drop the schema.rs exemption
docs/adrs/20261215-122-sqlx_cutover.md      # NEW
.specify/memory/constitution.md, AGENTS.md, CONTRIBUTING.md
```

**Structure Decision**: no new crate. The `db` module lives in the server
library because every caller is there; `thunderforge-pg` keeps only the
sizing rules (as today, testable as rules).

**Slice**: none new; see Constitution Check VI.

## Phases

Each phase ends green on: the touched crates' tests, clippy with
`SQLX_OFFLINE=true`, and the slices listed. Areas in Phase 3 are
independent of each other once Phase 2 is in, so they can run as parallel
agents in their own worktrees off the branch, merged back one at a time.

### Phase 0: Measure and pin parity (before any conversion)

- R14 measurements on main; saved for the ADR.
- Parity tests written against **Diesel** on the branch: one round-trip per
  Postgres enum, per timestamp kind, per JSON column family, per
  `bytea`/`interval`/`inet` use (R8); one test per typed error message
  (R9). They pass on Diesel first, and must pass unchanged after.
- A schema-dump fixture of a database built by main's migrations (SC-004).

### Phase 1: Migrations and the runner (US2) — first, because everything tests against it

- `scripts/sqlx-rename-migrations.mjs`: rename all 173, SQL byte-identical,
  verified by a checksum list.
- `db/baseline.rs` and its tests: empty DB, up-to-date Diesel DB, behind
  DB, second start, unknown Diesel version, checksum mismatch (all six
  rows of contracts §1).
- Embedded migrator at start; `thunderforge migrate [--check]`;
  `test_support` on the runtime `Migrator`; `test-db.mjs`, `journeys.mjs`,
  e2e stack setup on `thunderforge migrate`; e2e harness stops
  regenerating `schema.rs`.
- Diesel still serves every query in this phase; only the migration path
  moves.

### Phase 2: Foundation for queries

- sqlx workspace dependency (R1); `PgPool` in `AppState` beside the r2d2
  pool; `db::acquire`, `db::errors`; pool telemetry on the timed acquire
  (R5); `thunderforge-pg` → `PgPoolOptions`.
- Postgres enums to `sqlx::Type` (both derives present until Phase 4).
- `make sqlx-prepare`, `make check-sqlx`, `scripts/check-sqlx-offline.mjs`,
  `.sqlx/`; `make ci` gains `check-sqlx`.
- One small area converted end to end as the reference (`settings`, 4
  files), so the patterns (R6 query shape, R7 transactions, R3 dynamic
  queries, R9 errors) are settled in code before the fan-out.

### Phase 3: Areas (parallel)

Each area converts its queries, transactions and `blocking` call sites
together (R12), deletes its `spawn_blocking` wrappers, refreshes `.sqlx/`,
and proves itself on the slices listed.

| Area | Server library modules (files) | Prove with |
|---|---|---|
| A. Identity | `auth` (39), `auth/two_factor` (17), `users` (6), `mcp/oauth` (5), `mail` (3), sessions | `accounts`, `instance` slices; OAuth/MCP app tests |
| B. Worlds and play | `graphql` world/scene/token/wall/light/actor/item modules, `play_pause` (9), `rolls` (3), `world_events`, `network/listener` | `worlds`, `scenes`, `tokens`, `actors`, `play-pause`, `rolls`, `world-cache` slices |
| C. Lore | `graphql/lore*`, `graphql/queries/lore*`, `markdown` (5), `lore_sync` (14), `auth/reveals` | `lore` slice |
| D. Combat and objectives | `combat` (29), `objectives` (9), `graphql` combat/objective/reward modules | `combat`, `objectives` slices |
| E. Content | `collections` (10), `compendium` (8), `staged_content` (7), `sheet_import` (13), `library/deltas` (7), `assets_serve` (7), `map_import` (6), `storage` (3) | `collections`, `compendium`, `sheet-import`, `book-import` slices |
| F. Operator | `moderation` (7), `feedback` (5), `settings` (from Phase 2), admin, telemetry readers | `instance`, `moderation`, `feedback`, `telemetry` slices |
| G. Assistants | `mcp` (18, not `oauth`) | `assistants` slice; MCP app tests, surface and reach tests |
| H. Game systems | `packs/systems/genie/server`, `packs/systems/roll_for_shoes/server` | each pack's tests; `game-systems`, `genie` slices |
| I. Remaining `graphql`, `graphql/queries` | what A–G leave | full Rust suite |

Exact file lists per area are drawn in `tasks.md` from the measured list,
checked so that no transaction crosses two areas; where one does, the
smaller area joins the larger.

Main is merged into the branch after each area (R13), with
`sqlx-rename-migrations.mjs` run on any migration main added.

### Phase 4: Remove Diesel

- Delete the r2d2 pool from `AppState`, `schema.rs`, `diesel`,
  `diesel_migrations`, `diesel-derive-enum`, `r2d2`, the `blocking`
  helpers, the Diesel derives; `check-file-length.sh` loses the
  `schema.rs` exemption.
- Dockerfile without `diesel_cli`/`DIESEL_CLI_VERSION`; entrypoint without
  `diesel migration run`; `.sqlx/` copied into the build stage.
- ADR 122, constitution 1.6.0, AGENTS.md (its Diesel examples become sqlx),
  CONTRIBUTING.md (schema changes: write the migration, `make
  sqlx-prepare`), memory note on the `diesel_cli` pin retired.
- SC-005 grep clean.

### Phase 5: Land

- Final merge of main (FR-016), R14 re-measured, full gate: full Rust
  suite, full e2e suite, contract, `make lint`, `make ci`.
- Rehearse the baseline on a restored copy of vtt-dev's database
  (quickstart §2, FR-018); record the log lines.
- Fast-forward main; deploy through Fluxified's SHA bump; watch the first
  start's log for `migrations: baselined …`.

### Phase 6 (after landing): the NOTIFY wake (US5)

Research R15; its own tasks, its own change, measured against SC-008.

## Risks

| Risk | Mitigation |
|---|---|
| The branch lives for weeks and main drifts | merge main after every area; mechanical migration rename; freeze fallback (R13) |
| A query's nullability inferred differently than Diesel declared | the checked macros fail the build; overrides only with a reason (R8) |
| A transaction split across areas during the branch | areas drawn by transaction reach in `tasks.md`; both drivers never share one transaction |
| Pool behaviour changes under load (async holds connections shorter) | same sizes for the cutover; e2e load paths; revisit only with measurements (R5) |
| Baseline wrong on vtt-dev | rehearsed on a restored copy first (FR-018); previous image still starts (FR-011) |
| Build memory gets worse, not better | measured both sides (R14); landing blocked on a higher peak (SC-006) |

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| Two drivers inside the branch until Phase 4 | lets each area be tested as it is converted and lets areas run in parallel | converting all 464 files before the first compile leaves weeks of untestable code (R12); main still never sees two drivers |
