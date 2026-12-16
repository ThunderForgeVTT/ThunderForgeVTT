# Quickstart: proving the cutover

Run from the branch's worktree. Heavy runs go under the memory watchdog
with `CARGO_INCREMENTAL=0` (see the project's notes on the shared machine).

## 0. Baseline numbers (on main, before any conversion)

Record clean build and lint wall time and peak RSS with `/usr/bin/time -v`
(research R14). Keep the output; the ADR quotes it.

## 1. Parity of the schema (SC-004)

```sh
# A database built by main's Diesel migrations
diesel migration run --database-url "$A"        # on main
pg_dump --schema-only --no-owner "$A" > a.sql
# A database built by the cut-over server
thunderforge migrate                            # DATABASE_URL=$B, on the branch
pg_dump --schema-only --no-owner "$B" > b.sql
diff <(grep -v _sqlx_migrations a.sql) <(grep -v -e _sqlx_migrations -e __diesel b.sql)
```

Expected: no difference apart from the two bookkeeping tables.

## 2. Upgrade in place (SC-003, FR-018)

```sh
pg_dump "$A" > before.dump            # schema and data
thunderforge migrate                  # DATABASE_URL=$A
pg_dump "$A" > after.dump
```

Expected: `migrations: baselined 173 from Diesel`, `migrations: up to date`;
the dumps differ only by `_sqlx_migrations`. Run it again: nothing written.
Do the same on a restored copy of vtt-dev's database before deploying
there (FR-018).

## 3. Refusals (FR-010)

On a scratch copy: delete one shipped migration file and start → refuses
naming it. Edit one applied migration's SQL and start → refuses naming it.

## 4. Offline build (SC-005, FR-013)

```sh
make check-sqlx                       # no database running
docker build .                        # no database reachable
```

## 5. Behaviour (SC-001, SC-002)

```sh
node scripts/check-graphql-contract.mjs          # schema byte-identical
make test-rust STACK=checkout                    # full Rust suite
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs   # full e2e
```

Expected: all green, skips no more than main's last full run.

## 6. No Diesel left (SC-005)

```sh
git grep -il diesel -- ':!docs/adrs' ':!specs' ':!CHANGELOG*' ':!crates/thunderforge-server/migrations'
```

Expected: nothing. (Migration SQL keeps the name `diesel_manage_updated_at`:
existing triggers call that function, and FR-007 keeps the SQL unchanged.)
