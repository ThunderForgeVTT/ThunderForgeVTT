# Data Model: One Cutover from Diesel to sqlx

The cutover changes no application table (FR-004). What it adds or
retires is bookkeeping.

## Migration history (new: `_sqlx_migrations`)

Created and owned by the sqlx migrator; this project only writes it once,
in the baseline.

| Column | Type | Notes |
|---|---|---|
| `version` | `bigint` PK | the migration's digits, e.g. `202612141000040000`; `0` for the initial setup (file `00000000000000_diesel_initial_setup.*`) |
| `description` | `text` | from the file name, underscores as spaces |
| `installed_on` | `timestamptz` | the baseline's time for baselined rows |
| `success` | `boolean` | `true` for every baselined row |
| `checksum` | `bytea` | the migrator's checksum of the `up.sql` as shipped |
| `execution_time` | `bigint` | `-1` for baselined rows: sqlx's own mark for a migration recorded without running |

**Rules**

- A row exists for every migration the database has (FR-008/FR-009).
- Baselined rows are written in one transaction, or none are.
- A row whose checksum no longer matches its file refuses start (FR-010).

## Migration history (kept: `__diesel_schema_migrations`)

Diesel's table: `version varchar(50) PK`, `run_on timestamp`. Read once by
the baseline; never written, never dropped (FR-011), so the previous image
can still start. Its `version` is the same digits as the new table's, as
text.

## Migration files

| | Before | After |
|---|---|---|
| layout | `migrations/<YYYY-MM-DD-HHMMSS-NNNN>_<name>/up.sql`, `down.sql` | `migrations/<YYYYMMDDHHMMSSNNNN>_<name>.up.sql`, `.down.sql`; one-way `<V>_<name>.sql` where there was no `down.sql` (1 migration) |
| version | the digits of the directory name | the same digits, as `i64` |
| SQL | — | byte-identical (FR-007) |
| count | 173 | 173, plus whatever main adds before landing |

## Committed query metadata (new: `.sqlx/`)

One `query-<hash>.json` per checked query, at the workspace root. Written
only by `make sqlx-prepare`; read by every build with `SQLX_OFFLINE=true`.
A file with no matching query is stale and fails CI (R2).

## State transitions: an existing database's first start

```
Diesel-migrated database
  │ cut-over server starts
  ├─ _sqlx_migrations exists? ── yes ──► migrator runs as normal
  │                no
  ├─ __diesel_schema_migrations exists? ── no ──► empty DB: migrator builds all
  │                yes
  ├─ every Diesel version has a shipped migration? ── no ──► refuse, name it
  │                yes
  ├─ create _sqlx_migrations, insert baseline rows (one transaction)
  └─ migrator runs: applies only versions Diesel did not have
```
