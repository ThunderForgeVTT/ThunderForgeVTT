# Spec 109: build cost, before and after

SC-004 compares these. Both runs: a clean target directory, sccache off
(`CARGO_BUILD_RUSTC_WRAPPER=""`), `CARGO_BUILD_JOBS=2`,
`CARGO_INCREMENTAL=0`, rustc 1.100.1 (20ddd0171 2026-11-25), mold linker,
on the shared 31 GB box. Measured with `/usr/bin/time -v`.

## Before: Diesel (main `bd603f5c`, 2026-12-15)

| Step | Wall time | Peak memory (max RSS) |
|---|---|---|
| `cargo build -p thunderforge` | 5m 26s | 6.85 GB |
| `cargo clippy -p thunderforge-server -p thunderforge --all-targets -- -D warnings` | 5m 20s | 6.51 GB |

Lowest free memory on the box during both: 13.1 GB.

## After: sqlx

Branch `540a2f1a` plus the scene-links fix, 2026-12-16 (T041). Clean target
directory, the build first, then clippy in the same target, as before.

| Step | Wall time | Peak memory (max RSS) | Change |
|---|---|---|---|
| `cargo build -p thunderforge` | 4m 32s | 5.19 GB | −17% time, −1.66 GB |
| `cargo clippy -p thunderforge-server -p thunderforge --all-targets -- -D warnings` | 2m 45s | 5.90 GB | −48% time, −0.61 GB |

Lowest free memory on the box during both: 13.3 GB. SC-006 holds: peak
memory is lower in both steps, and neither is slower. Re-measure before
landing only if main brings in new server code.

## Schema parity (SC-004), 2026-12-15

- A fresh database migrated by Diesel from main (`90352a4a`) and one
  migrated by `thunderforge migrate` from this branch dump identically:
  10,701 lines, bookkeeping tables excluded
  (`node scripts/sqlx-schema-dump.mjs <url> <out>`).
- The test database, which Diesel had migrated and `test_support` then
  baselined, dumps identically to both.
- Upgrade in place: the Diesel-migrated copy reported
  `migrations: baselined 173 from Diesel` / `up to date`, a second start
  `up to date`; `_sqlx_migrations` holds 173 rows (`execution_time = -1`),
  `__diesel_schema_migrations` still 173. `migrate --check` exits 0 on both.
