# Contracts: One Cutover from Diesel to sqlx

The GraphQL schema is a contract this spec must *not* change (FR-003): the
existing `scripts/check-graphql-contract.mjs` is its test, and
`apps/thunderforge/schema.graphql` must be byte-identical before and after.

What follows are the operational interfaces that do change.

## 1. Server start

```
thunderforge [--ip-address …] [--port …] [--data-path …]
```

Before it binds, the server:

1. connects to `DATABASE_URL`;
2. runs the baseline (data-model.md, "State transitions");
3. runs the embedded migrator;
4. serves.

| Situation | Outcome |
|---|---|
| empty database | all migrations applied, serves |
| Diesel-migrated, up to date | baseline written, 0 migrations run, 0 rows changed, serves |
| Diesel-migrated, behind | baseline written, missing migrations applied, serves |
| already baselined | nothing written, serves |
| Diesel version with no shipped file | exits non-zero: `migration <version> is recorded by Diesel but not shipped` |
| checksum mismatch / failed row | exits non-zero, naming the version (migrator's message) |

Log lines (stderr, one each): `migrations: baselined <n> from Diesel`,
`migrations: applied <n>`, `migrations: up to date`.

## 2. `thunderforge migrate`

```
thunderforge migrate            # baseline + migrate, then exit 0
thunderforge migrate --check    # exit 0 if nothing pending, 1 otherwise; writes nothing
```

Same steps 1–3 as server start; used by `scripts/test-db.mjs`,
`scripts/journeys.mjs`, the e2e stack setup and the container entrypoint
(which then `exec`s the server, or lets the server do it: one of the two,
decided in the entrypoint task, never both).

## 3. Make targets

| Target | Does | Needs a database |
|---|---|---|
| `make sqlx-prepare` | migrates a scratch database, runs `cargo check --workspace --all-targets` with `SQLX_OFFLINE_DIR=.sqlx`, removes stale metadata | yes (the checkout's e2e stack) |
| `make check-sqlx` | `SQLX_OFFLINE=true cargo check --workspace --all-targets`, then the stale-file check | no |
| `make ci` | includes `check-sqlx` | no |
| `make lint`, `make test-rust` | unchanged names; build with `SQLX_OFFLINE=true` | `test-rust` yes, as today |

## 4. Container

- Build stage: cargo-chef as today, with `.sqlx/` copied in and
  `SQLX_OFFLINE=true`. No `diesel_cli`, no `DIESEL_CLI_VERSION`.
- Runtime stage: the binary and the static assets; the migrations are
  embedded in the binary, so the `migrate/` directory is no longer copied.
- Entrypoint: no `diesel migration run`.

## 5. Notification (US5, after the cutover)

Channel `world_events_channel`, payload the event id as decimal text,
exactly as the trigger sends today. One listening connection per server
process.
