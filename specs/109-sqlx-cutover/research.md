# Research: One Cutover from Diesel to sqlx

Measured on main at `bd603f5c` (2026-12-15). Counts are grep counts over
`crates/`, `packs/` and `apps/`; they size the work, they are not exact
call-site totals.

| Measure | Count |
|---|---|
| `.rs` files naming diesel | 464 (server library 400+, app 4, Genie 12, Roll for Shoes 9) |
| `spawn_blocking` sites | 625 |
| `.transaction(` blocks | 80 (1 `build_transaction`) |
| `.for_update()` | 33 |
| `into_boxed` (dynamic queries) | 39 |
| `sql_query` (raw SQL) | 71 |
| `on_conflict` (upserts) | 61 |
| joins | 85 |
| `Queryable` / `Insertable` / `AsChangeset` derives | 138 / 137 / 15 |
| `diesel::dsl` / `sql::<>` | 87 |
| typed DB errors matched (`NotFound`; unique / FK / check violations) | 107; 8 |
| Postgres enums via `diesel-derive-enum` | 6 files, 14 mentions |
| `table!` declarations | 149 (141 in `schema.rs`, the rest in Genie) |
| migrations | 173 (one, `00000000000000_diesel_initial_setup`, is Diesel's own) |

Files per area in the server library (top): `graphql` 136, `auth` 39 (+17
`two_factor`), `graphql/queries` 33, `combat` 29, `mcp` 18 (+5 `oauth`),
`lore_sync` 14, `sheet_import` 13, `collections` 10, `play_pause` 9,
`objectives` 9, `compendium` 8, then a long tail of 1–7.

---

## R1. Which sqlx

**Decision**: sqlx **0.9.1** (T001, 2026-12-15: the latest on crates.io;
MSRV 1.94, we build with 1.100), with features `runtime-tokio`,
`tls-rustls-ring`, `postgres`, `macros`, `migrate`, `chrono`, `uuid`,
`json`. Default features off. `ring` is already in `Cargo.lock` (as is
`aws-lc-rs`), so the TLS backend adds no new crypto library.

**Rationale**: The owner's global default is Axum + sqlx. 0.9 is the current
line; 0.8 is the previous one. Rustls rather than native-tls, as the rest of
the workspace does.

**Alternatives**: `diesel-async` keeps the DSL and generated schema, the two
things the owner wants gone. `tokio-postgres` alone has no build-time checks
and no migrator. SeaORM is an ORM on top of sqlx: more abstraction, not less.

## R2. Checked queries, and building with no database

**Decision**: `query!` / `query_as!` / `query_scalar!` for every static
query. Offline metadata committed at the workspace root in `.sqlx/`, built
with `SQLX_OFFLINE=true` everywhere except `make sqlx-prepare`.

`make sqlx-prepare` runs `cargo check --workspace --all-targets` with
`DATABASE_URL` pointing at a freshly migrated database and `SQLX_OFFLINE_DIR`
set to `.sqlx/`; the macros write one JSON file per query. No `sqlx-cli` is
needed for this, so there is no second command-line pin to keep in step
(the old `diesel_cli` pin was a known way to break builds). A check script
(`scripts/check-sqlx-offline.mjs`) fails CI when a query has no metadata
(`SQLX_OFFLINE=true cargo check` does that by itself) and when metadata
files no longer match any query (stale files left behind).

**Rationale**: FR-012/FR-013. The checks give back what Diesel's types give
today: a wrong column or type fails the build. Offline metadata keeps CI and
the cargo-chef Docker build database-free.

**Alternatives**: unchecked `query_as::<_, T>()` everywhere (no build-time
safety; typos become runtime errors); `sqlx-cli prepare` (a pinned tool,
the problem we are leaving).

**Verified in T001** (sqlx-macros-core 0.9.1, `src/query/mod.rs`): when a
macro describes a query against a live `DATABASE_URL`, it saves the query's
metadata into `SQLX_OFFLINE_DIR` if set; offline, it looks in
`SQLX_OFFLINE_DIR`, then the crate's `.sqlx/`, then the workspace's. So
`make sqlx-prepare` needs no `sqlx-cli`.

## R3. Dynamic queries

**Decision**: The 39 `into_boxed` queries (filters chosen at run time:
search, admin lists, library filters) move to `sqlx::QueryBuilder` with
pushed binds, mapped through `FromRow`. They are unchecked at build time;
each keeps or gains a test that runs every filter branch once against the
test database.

**Rationale**: The checked macros need the SQL text at compile time. A
`QueryBuilder` with binds is the sqlx idiom and keeps values out of the
string.

**Alternative**: one checked query per filter combination. Explodes
combinatorially for search.

## R4. Raw SQL already in the code

**Decision**: The 71 `sql_query` calls become `query!` (checked) where the
SQL is static, `query_as` with `FromRow` where it is assembled.
`pg_advisory_*` calls (4) and `FOR UPDATE` (33) are plain SQL in the
checked macros.

## R5. Pool, and keeping the pool's telemetry

**Decision**: `sqlx::PgPool` replaces `r2d2::Pool<ConnectionManager>`.
`thunderforge-pg`'s sizing rules stay and feed `PgPoolOptions`
(`max_connections`, `min_connections`, `acquire_timeout`, `idle_timeout`)
with the same numbers. The test pool keeps its lazy, small pool
(`min_connections(0)`, `max_connections(4)`).

The r2d2 event handler that reports checkout wait and timeouts
(`telemetry/pool_events.rs`, R18/FR-013 of its spec) has no sqlx
equivalent. It is replaced by timing the server's one acquire helper
(`db::acquire`) and counting `sqlx::Error::PoolTimedOut`; connection counts
come from `pool.size()` and `pool.num_idle()` at collection time, as they
come from `pool.state()` today. The metric names stay, so dashboards do not
change.

**Sizing note**: today nearly every database access holds a connection for
the life of a blocking task. Async access holds it only while a query runs,
so the same pool size serves more concurrent requests. Sizes are kept as
they are for the cutover (parity), and revisited only with measurements.

## R6. The `blocking` pattern, and the shape of a query function

**Decision**: Every `fn x_sync(conn: &mut PgConnection, …)` becomes
`async fn x(conn: &mut PgConnection, …)` (sqlx's `PgConnection`), called
with `&mut *tx` inside a transaction and with `&mut *pool.acquire().await?`
(through `db::acquire`) outside one. Resolvers drop
`blocking(state, move |conn| …)` and `spawn_blocking`, and await the
function. The nine `blocking` helpers are deleted.

**Rationale**: FR-005. One shape for every query function means a
function can be called inside or outside a transaction without change, as
today, and tests keep calling the same functions directly.

**Alternative**: functions generic over `impl Executor`. An executor is
consumed by one query, so a function issuing two queries cannot take one;
`&mut PgConnection` has no such trap.

## R7. Transactions

**Decision**: `conn.transaction(|conn| { … })` becomes
`let mut tx = pool.begin().await?; …; tx.commit().await?`, with the early
returns kept (a dropped `Transaction` rolls back). The one
`build_transaction()` keeps its isolation level with an explicit
`SET TRANSACTION ISOLATION LEVEL …` as its first statement. Nested
`transaction` calls (Diesel uses savepoints) become `tx.begin()` (sqlx also
uses savepoints).

Each of the 80 is converted together with every function it calls, so no
transaction is ever split between drivers, even inside the branch (R12).

## R8. Types

| Postgres | Diesel today | sqlx |
|---|---|---|
| `timestamp` | `NaiveDateTime` | `NaiveDateTime` (same) |
| `timestamptz` (61 uses) | `DateTime<Utc>` | `DateTime<Utc>` (same) |
| `uuid` | `Uuid` | `Uuid` |
| `jsonb` (42 uses) | `serde_json::Value` | `serde_json::Value`; typed columns as `sqlx::types::Json<T>` |
| `text[]` | `Vec<String>` | `Vec<String>` |
| `real` / `double precision` | `f32` / `f64` | same |
| `date` | `NaiveDate` | `NaiveDate` |
| `bytea` / `interval` / `inet` (12 mentions) | per site | per site, each checked by a round-trip test |
| Postgres enums (6) | `#[derive(DbEnum)]` | `#[derive(sqlx::Type)] #[sqlx(type_name = "…", rename_all = "snake_case")]` |

Nullability follows the column: the checked macros infer it, and the
`!`/`?` overrides are used only where a join or expression hides it, each
with a one-line reason.

**Verify** (edge cases in the spec): a round-trip test per enum, per
timestamp kind (to the microsecond) and per JSON column family, written
first against Diesel on main so it proves parity when it passes on sqlx.

## R9. Errors

**Decision**: one `db::Error` mapping in the server library: `RowNotFound`
→ the "not found" errors the 107 `NotFound` matches produce today;
database errors with SQLSTATE `23505`/`23503`/`23514` → the unique /
foreign-key / check messages the 8 typed matches produce today. Every
user-visible message stays word for word (FR-001); the existing tests that
assert messages are the check.

## R10. Migrations: names, baseline, runner

**Decision**:

1. **Rename, don't rewrite.** Each `migrations/<diesel-name>/up.sql` and
   `down.sql` becomes `migrations/<V>_<description>.up.sql` /
   `.down.sql`, where `<V>` is the Diesel name's digits:
   `2026-12-14-100004-0000_lore_kinds` → `202612141000040000_lore_kinds`.
   This is exactly the version Diesel records in
   `__diesel_schema_migrations` (verified: the test database records
   `202612141000040000`). Eighteen digits fit sqlx's `i64` version; the
   three timestamp collisions on main (`2026-08-23-030129`,
   `2026-08-24-194440`, `2026-08-24-200000`) differ in their last four
   digits, so every version stays unique and the order is unchanged.
   `00000000000000_diesel_initial_setup` keeps its name and is version `0`; it defines the
   `diesel_manage_updated_at` trigger helpers, which existing tables use, so
   its SQL stays as it is.
2. **Baseline (FR-008).** Before running the migrator, the server checks:
   if `_sqlx_migrations` does not exist and `__diesel_schema_migrations`
   does, it creates `_sqlx_migrations` (the migrator's own DDL) and, in one
   transaction, inserts a row for every shipped migration whose version
   Diesel recorded: `success = true`, the migrator's checksum of the file,
   `execution_time = 0`, `description` from the name. Then the migrator
   runs as normal and applies only what Diesel had not (FR-009).
3. **Refusals (FR-010).** A Diesel-recorded version with no shipped
   migration refuses to start, naming it. The migrator itself refuses on a
   checksum mismatch or a failed row, naming the version.
4. **Left alone (FR-011).** `__diesel_schema_migrations` is never written or
   dropped, so the previous image (which runs `diesel migration run`) still
   starts after a rollback.
5. **Transactions.** Diesel ran every migration in a transaction unless a
   `metadata.toml` said otherwise; there are none on main. sqlx also runs
   each in a transaction; a migration that must not be gets
   `-- no-transaction` as its first line.
6. **Runner.** The server binary embeds the migrations (`migrate!`) and
   runs baseline + migrator at start (FR-006); the container entrypoint
   drops `diesel migration run`. A `thunderforge migrate` subcommand does
   the same and exits, for `scripts/test-db.mjs`, `scripts/journeys.mjs`
   and the e2e stacks. `test_support` builds a `Migrator` from the
   directory at run time, so a new migration still needs no rebuild of the
   test binaries (as its comment requires today).

**Alternatives**: keep Diesel's directory layout and write our own runner
(reinventing the migrator); squash the 173 into one baseline file (loses
history, and every existing database would still need the mapping);
`sqlx-cli` in the image (a pin, and FR-006 forbids it).

## R11. The genie and roll_for_shoes server crates

Genie declares its own `table!`s (`session/schema.rs`) and both crates take
connections from the server library. They move with the server library in
the same phase, against the same `PgConnection` type. Their migrations
already live in the server's migrations directory, so the rename covers
them.

## R12. One cutover, done in parts inside the branch

**Decision**: Main never sees two drivers (the owner's decision). Inside the
branch, both drivers are present until the last phase: `AppState` carries
the r2d2 pool and the `PgPool` side by side, areas are converted one at a
time, each area's own tests and e2e slice pass before the next, and the
final phase deletes Diesel and the r2d2 pool together. This lets the work
be checked as it goes and divided between parallel agents, while landing
once.

The only rule this needs: a transaction and every function it calls move
in the same area. Areas are drawn so that holds (plan.md, Phases).

**Alternative**: convert everything before the first compile. Months of
code that cannot be tested; rejected.

## R13. Catching up with main (FR-016)

**Decision**: the branch merges main (not rebases: hundreds of files would
conflict commit by commit) at the end of each area, and once more before
landing. A migration main added meanwhile is renamed by
`scripts/sqlx-rename-migrations.mjs`, the same script that renames the
original 173, so the rename is mechanical; a query main added is converted
by hand. Landing is a fast-forward of main to the merged branch after the
final gate.

**Fallback**: if main adds more than a handful of schema changes during the
last week, the owner calls a short freeze on server schema changes.

## R14. Measuring the build (US4)

**Decision**: before the first conversion, on main, record: clean
`cargo build -p thunderforge` and `cargo clippy -p thunderforge-server -p
thunderforge --all-targets` wall time and peak RSS (`/usr/bin/time -v`),
`CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, same machine; repeat on the
branch before landing. Both go in the ADR. A higher peak blocks landing
(SC-006); a build-time regression above 10% must be explained.

## R15. The listener (US5, after the cutover)

**Decision**: a later change adds one `sqlx::postgres::PgListener` on
`world_events_channel`, whose notifications wake the existing poll loop
early. The 100 ms timer stays as the net; the payload stays the event id;
the listener reconnects on drop (PgListener does), and a reconnect forces
one poll so nothing that arrived meanwhile waits. Measured against the
timer for SC-008. It is tasked separately, after the cutover lands.
