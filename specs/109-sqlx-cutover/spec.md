# Feature Specification: One Cutover from Diesel to sqlx

**Feature Branch**: `109-sqlx-cutover`

**Created**: 2026-12-15

**Status**: Draft

**Input**: The owner, 2026-12-15: "we're using diesel right now but sqlx has
been on my radar as an alternative and it gets us away from sql macro
generation", and, on how: "don't stage it in pieces, I want a big cut over
for it."

The server reaches PostgreSQL through Diesel 2.3: synchronous calls on a
pooled connection, wrapped in blocking tasks so they do not stall the async
runtime; a 2,692-line generated schema file that has to be regenerated after
every migration and is regenerated again by the end-to-end harness; Postgres
enums mapped by a derive crate; and migrations applied by a pinned
command-line tool at container start. At the time of writing that is 464
source files across 11 crates (the server library, the server binary, the
authorisation crate, the real-time delivery crate and both game systems'
server crates among them), 141 tables, 173 migrations, 569 blocking-task
sites and 73 transactions.

This spec replaces all of it with sqlx in a single change: every query, every
transaction, the connection pool, the enum mappings, the migration runner and
the tooling around them move together, and Diesel leaves the repository in
the same change. Nothing a player, a Game Master, an operator or an assistant
sees changes.

## Why one cutover

A staged migration would run two database drivers side by side for weeks.
That means two pools, and, worse, transactions that cannot span both drivers:
each of the 73 transactions would decide how the work had to be split rather
than the other way round. The owner chose to pay the cost once, on one
branch, and land it whole.

The cost of that choice is drift: main keeps moving while the branch is
open. This spec answers it with a planned final catch-up from main before
landing (FR-016), not a long freeze.

## User Scenarios & Testing *(mandatory)*

The people this spec serves are the project's contributors and its operator.
Players and Game Masters are served by its main promise: nothing changes for
them.

### User Story 1 - Everything works exactly as before (Priority: P1)

A Game Master runs a session on an instance that has just been upgraded to
the cut-over server. They open their world, move tokens, edit lore, run
combat, hand out rewards; their players join, roll and chat; an assistant
connected over MCP reads and writes as it did yesterday. Nobody can tell the
database layer changed.

**Why this priority**: The cutover is only worth landing if it is invisible.
Every other story is a benefit to contributors; this one is the condition
for shipping at all.

**Independent Test**: The full Rust test suite and the full end-to-end suite
pass on the cut-over branch, and the published GraphQL schema is
byte-identical to main's.

**Acceptance Scenarios**:

1. **Given** the cut-over server, **When** the full end-to-end suite runs,
   **Then** it passes with no more skips than main's last full run.
2. **Given** the cut-over server, **When** the GraphQL contract check runs,
   **Then** the schema is unchanged and every client operation still
   validates.
3. **Given** a request that main refuses (a player editing a Game Master's
   entry, a write past a limit), **When** it reaches the cut-over server,
   **Then** it is refused with the same message.
4. **Given** two writes that main applies atomically (a transaction),
   **When** the second fails on the cut-over server, **Then** neither is
   kept, as before.

---

### User Story 2 - An existing instance upgrades in place (Priority: P1)

The operator deploys the cut-over image to vtt-dev, whose database already
holds every migration up to the last one Diesel applied. The new server
starts, recognises that schema as already current, and serves. No migration
runs twice, no row changes, and the old migration history is not lost.

**Why this priority**: An upgrade that re-runs or refuses 173 migrations on
a live database is an outage. This has to be right the first time on every
existing database: developers' local stacks, the per-checkout e2e stacks and
vtt-dev.

**Independent Test**: Take a database built by main's migrations, start the
cut-over server against it, and compare the database's schema and data
before and after: identical, and the server reports itself up to date.

**Acceptance Scenarios**:

1. **Given** a database migrated to main's latest by Diesel, **When** the
   cut-over server starts, **Then** it records every existing migration as
   applied without running any, and serves.
2. **Given** the same database started a second time, **When** the server
   starts, **Then** it does nothing further.
3. **Given** a database that is behind main (missing the newest migrations),
   **When** the cut-over server starts, **Then** it applies only the missing
   ones and records them.
4. **Given** an empty database, **When** the cut-over server starts,
   **Then** it builds the whole schema from the migrations, and the result
   matches a database built by main's migrations.
5. **Given** a database whose recorded history disagrees with the
   migrations shipped (a migration edited after being applied), **When** the
   server starts, **Then** it refuses to start and says which migration
   differs, rather than guessing.

---

### User Story 3 - A contributor changes the schema without a generated file (Priority: P2)

A contributor adds a column. They write the migration, use the column in a
query, and build. If the query names a column that does not exist, or reads
it as the wrong type, the build fails and says so. There is no generated
schema file to regenerate, no matching command-line version to install, and
no harness that rewrites a committed file behind their back.

**Why this priority**: This is what the owner asked for: "away from SQL
macro generation". The generated schema file has cost real time: a
regenerated copy dropped a join relationship and broke a query, two-way
foreign keys get no join declaration at all, and a command-line tool one
minor version ahead rewrites the file and breaks the next build.

**Independent Test**: Add a migration and a query that uses it on a scratch
branch; the build passes. Misspell the column; the build fails naming it.

**Acceptance Scenarios**:

1. **Given** a query naming a column that no migration creates, **When** the
   project builds, **Then** the build fails and names the column.
2. **Given** a query reading a nullable column as if it were never null,
   **When** the project builds, **Then** the build fails.
3. **Given** a machine with no database running (CI, the container build),
   **When** the project builds, **Then** it builds from the committed query
   metadata and needs no database.
4. **Given** a query changed without its committed metadata being refreshed,
   **When** CI runs, **Then** CI fails and says to refresh it.
5. **Given** the end-to-end harness, **When** it prepares its database,
   **Then** it changes no committed file.

---

### User Story 4 - The server builds lighter (Priority: P2)

A contributor runs the lint gate on the shared development machine while a
long routing job runs beside it. The build fits in less memory than it does
today and finishes sooner, so the memory watchdog stops killing it.

**Why this priority**: The machine is shared and has 31 GB. The server's
lint run peaks around 6.5 GB today, and this week the watchdog killed runs
three times. A lighter build is a stated goal, but the cutover does not
stand or fall on it; it is measured, not promised.

**Independent Test**: Measure peak memory and wall time of a clean server
build and a clean lint run on main and on the cut-over branch, same machine,
same settings, and record both.

**Acceptance Scenarios**:

1. **Given** the same machine and settings, **When** the server's lint run
   is measured on main and on the branch, **Then** both numbers are
   recorded in the ADR, and the branch's peak memory is not higher.
2. **Given** the measurements, **When** the branch is reviewed, **Then** a
   regression in build time beyond 10% is explained or fixed before landing.

---

### User Story 5 - Live updates wake on commit, not on a timer (Priority: P3, after the cutover)

Today a change reaches other players within about a tenth of a second,
because the server checks for new events on a 100 ms timer; the dedicated
listening connection it once had was removed because it never read what it
received. With the new driver's own listener, the server can be woken the
moment an event is committed, and keep the timer only as the safety net
that catches anything a wake missed.

**Why this priority**: It is a real latency win and the new driver makes it
cheap, but it changes delivery behaviour, and the cutover promises none.
It lands as its own change after the cutover, so a regression in either can
be told apart.

**Independent Test**: With the wake in place, the time from a committed
event to its arrival at a connected client drops below the timer's floor,
and stopping the listener's connection still delivers every event through
the timer.

**Acceptance Scenarios**:

1. **Given** the wake, **When** an event commits, **Then** connected clients
   receive it sooner than the 100 ms timer would deliver it.
2. **Given** the listening connection drops, **When** events commit,
   **Then** every one is still delivered (by the timer), and the listener
   reconnects.
3. **Given** a notification, **When** it is sent, **Then** it carries only
   the event's id, never the event.

---

### Edge Cases

- **A migration renamed for the new runner**: the baseline must recognise
  every existing migration by its new name and record it as applied without
  running it, on every database that already has it.
- **A database that Diesel left half-applied** (a failed migration): the
  server refuses to start and names the migration, as Diesel would have
  stopped; it does not mark it applied.
- **Migrations that cannot run inside a transaction** (index builds that
  must run concurrently, enum values added): they keep working on a fresh
  database.
- **Postgres enums**: every enum value round-trips unchanged; a value the
  database holds that the server does not know fails loudly, as today.
- **Timestamps and time zones**: values written by the old driver read back
  identically through the new one, to the microsecond, with the same
  time-zone treatment.
- **Numbers at the edges** (counts, money, very large ids, floating-point
  coordinates): every value reads back exactly as stored.
- **JSON columns**: documents read back with the same structure and key
  order the API exposes today.
- **Long-running and streaming reads** (exports, bulk imports, map imports):
  memory use stays bounded; nothing that streams today buffers whole.
- **Pool exhaustion**: under load the server sheds or waits as today; it
  does not deadlock because a request holds one connection while waiting
  for a second.
- **Tests that share a database**: the Rust test suite still runs beside the
  end-to-end suite on its own test database, with the same parallelism.
- **Main moves while the branch is open**: migrations and queries added on
  main during the cutover are carried across in the final catch-up (FR-016),
  not lost.
- **The game systems' server crates**: Roll for Shoes and Genie move in the
  same change; no system is left on the old driver.

## Requirements *(mandatory)*

### Functional Requirements

**Parity**

- **FR-001**: Every database read and write the server performs today MUST
  be performed by the new driver, with the same results, the same
  authorisation checks and the same error messages.
- **FR-002**: Every transaction today MUST remain a transaction, with the
  same boundaries: what commits together still commits together, and what
  rolls back together still rolls back together.
- **FR-003**: The GraphQL schema the server publishes MUST be unchanged, and
  every client operation in the repository MUST still validate against it.
- **FR-004**: The database schema MUST be unchanged: no table, column,
  index, constraint, trigger or enum added, removed or altered by the
  cutover itself.
- **FR-005**: Database work MUST no longer occupy a blocking thread: the
  blocking-task wrappers that exist only to call the old driver MUST be
  gone.

**Migrations**

- **FR-006**: The server MUST apply pending migrations at start, as the
  container does today, without a separate command-line tool installed in
  the image.
- **FR-007**: Every existing migration MUST carry over with its SQL
  unchanged, and MUST still have a working reverse where it has one today.
- **FR-008**: On a database that main's migrations have already brought up
  to date, the first start of the cut-over server MUST record every
  existing migration as applied without running any of them (the baseline),
  and MUST change no row.
- **FR-009**: On a database that is behind, the server MUST apply only what
  is missing; on an empty database, it MUST build the full schema.
- **FR-010**: The server MUST refuse to start, naming the migration, when a
  database's recorded history disagrees with the migrations it ships or a
  migration is recorded as failed.
- **FR-011**: The old migration bookkeeping MUST be left in place on
  existing databases, untouched, so a rollback to the previous image can
  still start.

**Contributor experience**

- **FR-012**: Queries MUST be checked against the schema at build time: a
  wrong column, table or type MUST fail the build and name what is wrong.
- **FR-013**: The project MUST build with no database available (CI, the
  container build), from committed query metadata; CI MUST fail when that
  metadata is stale.
- **FR-014**: The migrations MUST be the only description of the schema:
  there MUST be no generated schema file to keep in step with them. The
  committed query metadata (FR-013) is refreshed by a contributor on
  purpose and checked by CI; no test harness or build step MUST rewrite it
  or any other committed file.
- **FR-015**: Diesel and everything that existed only to serve it MUST
  leave the repository: its crates, the generated schema file, the derive
  crate, the command-line pin in the container build, and the harness steps
  that ran it.

**Landing**

- **FR-016**: Before landing, the branch MUST take in every change main has
  made since it was cut, migrations and queries included, and MUST pass
  again after that catch-up.
- **FR-017**: The branch MUST land only after the full Rust test suite, the
  full end-to-end suite, the lint gate and the CI gate pass on it.
- **FR-018**: The baseline (FR-008) MUST be proven on a copy of vtt-dev's
  database before the image is deployed there.
- **FR-019**: An ADR MUST record the decision, its reasons and the measured
  build numbers (US4), and the project's constitution, AGENTS.md and
  CONTRIBUTING.md MUST stop describing Diesel, all in the same change.

**After the cutover (US5)**

- **FR-020**: A listener MAY wake event delivery on commit. If it does, the
  timer MUST stay as the safety net, a notification MUST carry only an
  event's id, and one listening connection MUST serve the whole server, not
  one per client.

### Key Entities

- **Migration history**: the record, kept in the database, of which
  migrations have run. Today Diesel keeps its own; after the cutover the
  new runner keeps another. The baseline fills the new one from the old one
  once.
- **Committed query metadata**: what the build checks queries against when
  no database is available. It is derived from the migrations and committed
  so every build sees the same thing.
- **Connection pool**: the server's shared set of database connections,
  replaced like for like (same size, same timeouts).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of the Rust test suite and the full end-to-end suite pass
  on the cut-over branch, with no more skipped tests than main's last full
  run.
- **SC-002**: The published GraphQL schema is byte-identical before and
  after the cutover.
- **SC-003**: On a database migrated by main, the first start of the
  cut-over server runs zero migrations and changes zero rows; a schema dump
  taken before and after is identical.
- **SC-004**: A fresh database built by the cut-over server and one built by
  main's migrations produce identical schema dumps.
- **SC-005**: Zero references to Diesel remain in the repository's source,
  build files, scripts and container build after landing (history, ADRs
  and the migrations' unchanged SQL excepted: existing triggers call a
  function whose name contains it).
- **SC-006**: The server's lint run peaks at no more memory than on main,
  measured on the same machine; the measurement is recorded.
- **SC-007**: vtt-dev runs the cut-over image with no downtime beyond a
  normal deploy and no restore from backup.
- **SC-008** (US5, if built): with the wake in place, the median time from
  commit to a client receiving the event is below 100 ms.

## Assumptions

- **Final catch-up, not a freeze.** Main keeps moving while the branch is
  open; the branch takes in main's changes at the end (FR-016). If main adds
  many migrations meanwhile, a short freeze on server schema changes for the
  last days is the fallback, agreed with the owner at the time.
- **Checked queries with committed metadata.** The owner prefers sqlx, and
  its build-time query checks (with metadata committed for offline builds)
  keep the guarantee Diesel's typed queries give today. Queries the checks
  cannot express (dynamic filters built at run time) use the unchecked form
  and are covered by tests.
- **Migration files are renamed, not rewritten.** The new runner names
  migrations differently; each existing migration keeps its SQL and is
  renamed to the new scheme, and the baseline maps old names to new.
- **Real-time delivery stays a timer for the cutover.** The server has no
  live listening connection today (it was removed because it never read its
  notifications); the cutover keeps the timer exactly as it is, and the
  wake (US5) follows as its own change.
- **No new database features.** The cutover adds no table, index or column,
  even where one would help; any such change is its own spec.
- **The real-time delivery crate and the authorisation crate stay free of
  database I/O**, as they are by design today; their Diesel mentions are
  documentation and change with it.
- **The work is large.** It is planned as weeks of work on one branch,
  measured and divided in `plan.md` by area so it can be parallelised
  inside the branch, but it lands once.
- **Rollback is the previous image.** Because the old migration bookkeeping
  is left in place (FR-011), redeploying the previous image restores
  service; a schema change made after the cutover would need its own
  reverse.
