# Quickstart: Proving Server Resilience (spec 127)

How to prove each story once it is built. Values are in
[contracts/budgets.md](contracts/budgets.md); refusal shapes in
[contracts/refusals.md](contracts/refusals.md); probes and shutdown in
[contracts/probes.md](contracts/probes.md).

## Prerequisites

- This checkout's own stack: `make e2e-stacks` (spec 089), the test
  database `thunderforge_test`, and the RustFS bucket
  `thunderforge-canvas-assets` (storage tests need it).
- `CARGO_INCREMENTAL=0` for the server's test builds while the memory
  watchdog runs; at most 2 test workers when another heavy job is running.
- `TELEMETRY=false` (the test and e2e stacks set it).

## 1. Unit and integration tests, per story

```sh
CARGO_INCREMENTAL=0 cargo test -p thunderforge-server resilience::   # US1, US3, US5, US6, US7 layers
CARGO_INCREMENTAL=0 cargo test -p thunderforge-server auth::          # US2 pool exhaustion, lint holds
CARGO_INCREMENTAL=0 cargo test -p thunderforge-server graphql::websocket  # US3 socket caps, US7 1012
cargo test -p thunderforge-pdf                                        # US4 PDF nesting and cycles
cargo test -p thunderforge-pg delivery                                # US6 error logging
cargo test -p thunderforge-discord                                    # US8
```

Each test named in tasks.md was first run red and its log kept under
`specs/127-server-resilience/logs/` (`<task>-red.log`), then green.

## 2. The release-profile proof (US1)

```sh
pnpm resilience:probe        # node scripts/resilience-probe.mjs
```

Builds `cargo build --profile release-probe -p thunderforge --features
panic-probe` (release's panic strategy, without LTO), starts it on a free
port against this checkout's stack, then:

1. opens a GraphQL WebSocket and subscribes to `probePanic`'s sibling, a
   normal subscription;
2. `GET /api/__probe/panic` → 500 `internal_error`;
3. a `_probePanic` GraphQL query → 500; an MCP call that panics → tool error;
4. a `probePanic` subscription on a second socket → that socket closes;
5. asserts: the process is alive, `/api/readyz` 200, an ordinary query
   answers, the first socket still receives events, and the log has one
   `panic contained` line per panic with its surface.

Expected: `resilience probe: 4 panics contained, server still serving`.
The same script with the profile flipped back to abort must fail (done once,
red, by T021; log kept).

## 3. CI checks

```sh
node scripts/check-panic-profile.mjs      # release profile unwinds; no image names panic-probe
node scripts/check-graphql-contract.mjs   # every web operation within the signed-in budgets
make lint                                 # clippy: expect_used/unwrap_used denied in auth/ (non-test)
```

## 4. The e2e slice

```sh
pnpm e2e:resilience
```

Own specs (`apps/web/e2e/resilience-*.spec.ts`) send, as a signed-out
caller and a signed-in player: an over-deep query, an alias bomb, a
literal nested 5 000 deep, a 2 MiB JSON body, a 40 MiB map image upload
(accepted), and confirm each refusal's shape while a second page keeps
playing; then restart the server under test and confirm the page's socket
reconnects after close code 1012 and catches up. Neighbours
(`live-sync`, `auth-providers`, `canvas-authoring-map-import`,
`dmca-takedown`) run unchanged.

## 5. Manual checks against a running dev instance (optional)

- Pool exhaustion is proven by the `auth::` tests above (they hold every
  pool connection, then sign in); there is no manual switch for it.
- Startup wait: stop Postgres, start the server, start Postgres within 60 s
  → the server serves; leave it down → exit non-zero after ~60 s.
- Shutdown: open the board in two tabs, `kill -TERM <pid>` → both tabs show
  reconnecting, the process exits in < 20 s.
- Liveness: there is no switch to stall a loop on a running instance; a
  stall is proven only by the supervisor tests (US6).

## 6. Batch end (main session only)

`make ci` locally (paws), then the full e2e suite once, because this
change is cross-cutting (plan, Constitution VI). Record both results in
tasks.md's proof task.
