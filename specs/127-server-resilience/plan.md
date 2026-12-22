# Implementation Plan: Server Resilience: One Bad Request Never Takes the Server Down

**Branch**: `127-server-resilience` (planned on `127-plan`) | **Date**: 2026-12-22 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/127-server-resilience/spec.md`

## Summary

Turn every class of defect the 2026-12-22 audit found from an outage into
an error. The server's release build unwinds; a new `resilience` module in
the server crate contains panics per surface (HTTP, GraphQL, WebSocket,
MCP, background, blocking), logs and counts them with fixed labels, and
supervises every background loop with restart, backoff and heartbeats that
feed liveness. Requests get budgets enforced as tower layers and a GraphQL
extension: body caps that actually reach the GraphQL extractor (they do
not today, research R2), depth/complexity/field/alias limits per endpoint,
a pre-parse cap on literal nesting (R1), WebSocket message and
subscription caps, a request timeout, and load shedding. CPU-heavy work
(image decode, Argon2) moves off the async workers behind semaphores.
Database sessions get statement, idle-in-transaction and lock timeouts.
PDF, markdown and other recursive walks over caller input get depth caps
(R3, R4, R7). Startup waits for the database; shutdown closes sockets with
1012 and exits inside 20 s. The Discord companion exits non-zero when its
gateway closes, bounds interactions and serves a health check. Each fix is
proven tests-first by sending the bad input, killing the task or
exhausting the pool, and asserting the server keeps serving; the panic
proofs also run against a release-profile build.

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024, workspace), Node 26 for the
repo's check scripts and Playwright.

**Primary Dependencies**: axum 0.8.9, tower 0.5.3 (adds features `limit`,
`load-shed`, `util`, `timeout`), tower-http 0.7.0 (adds `catch-panic`,
`limit`, `timeout`), async-graphql 7.2.1 (+ `async-graphql-axum`), sqlx
(Postgres), image 0.25.10, lopdf 0.34.0, comrak 0.54.0, twilight (companion).
No new crates; only features on existing ones.

**Storage**: PostgreSQL via sqlx. **No migration**: nothing is persisted
(data-model.md). Session budgets are connection startup parameters.

**Testing**: `cargo test -p thunderforge-server` (test DB `thunderforge_test`,
own stack per checkout, `CARGO_INCREMENTAL=0` under the memory watchdog),
`cargo test -p thunderforge-pdf`, `-p thunderforge-pg`,
`-p thunderforge-discord`; tower `oneshot` router tests for layers; a
release-profile probe (`scripts/resilience-probe.mjs`) that builds
`--profile release-probe --features panic-probe` and drives the real
binary; Playwright slice `e2e:resilience`.

**Target Platform**: Linux container (Kubernetes, one replica, 2 GiB on
vtt-dev); the wasm engine is untouched except for confirming it still
aborts.

**Project Type**: web service (Axum + GraphQL + WebSocket + MCP) and a
Discord companion daemon.

**Performance Goals**: excess request refused in < 100 ms under saturation;
probes < 1 s; ordinary query within 2x idle latency while 10 max-size
decodes and 20 sign-ins run (SC-004, SC-005).

**Constraints**: every shipped web operation and MCP tool passes the
signed-in budgets (0 false refusals); budgets never apply to probes;
shutdown ≤ 20 s; startup wait ≈ 60 s; memory for decodes ≤ 2 x 256 MiB.

**Scale/Scope**: ~30 touched server files, 1 new server module
(`resilience/`), 1 config file, 3 scripts, companion changes in 2 files,
docs (`AGENTS.md`, `docs/guides/telemetry.md`, `docs/CONTRIBUTING.md`).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Constitution 1.10.0.

- **I. ECS owns simulation**: untouched; no engine or canvas state moves.
  The engine's wasm build keeps abort (R8). PASS.
- **II. Plugin-modular engine**: no engine change. PASS.
- **III. Ownership at the data boundary**: unchanged; budgets apply before
  resolvers, so no authorization check is bypassed or reordered; the
  anonymous endpoint becomes stricter, never looser. No new table, so no
  provenance columns. PASS.
- **IV. ADRs and specs before divergent implementation**: this spec is the
  record; the cross-cutting choices (unwind in the server, supervision
  feeding liveness, budgets per endpoint) are architecturally significant,
  so tasks include ADR-128 "Server resilience: unwind, contain, supervise,
  budget" in the same change set. PASS with that task.
- **V. Verify before claiming done**: native `cargo check`/`clippy` for the
  server, companion and pdf crates; `cargo check --target
  wasm32-unknown-unknown` for the engine after the profile change (R8);
  the release-profile probe for the panic claims. PASS.
- **VI. Every feature is proven by its own slice**: new slice
  **`resilience`** (`pnpm e2e:resilience`, running
  `e2e:resilience:integration` = `scripts/e2e-parallel.mjs --shards=1
  --slice=resilience`). Own specs: `resilience-*.spec.ts` (refusals on
  both GraphQL endpoints and bodies; the server still serving afterwards;
  sockets reconnect after 1012; readiness/liveness). Neighbours and seams:
  `live-sync.spec.ts` (live sockets survive another request's panic and
  reconnect after shutdown's 1012), `auth-providers.spec.ts` (sign-in
  through off-thread Argon2 and the new 503 path),
  `canvas-authoring-map-import.spec.ts` (uploads under the 50 MB class,
  image decode off-thread with limits), `dmca-takedown.spec.ts` (the
  anonymous endpoint's real operation inside the public budget). No
  standalone half: every claim needs the server. **Cross-cutting**: the
  change wraps every request, the GraphQL validation of every operation,
  and auth paths, so per this principle its release proof is the full
  suite (run once by the main session at batch end), and the slice gates
  iteration. PASS.
- **VII. Telemetry**: three new counters with fixed labels only
  (contracts/telemetry.md), added to the policy allow-list and the
  disclosure; panic messages go through the existing redaction before the
  project's collector. Tests and e2e keep `TELEMETRY=false`. PASS.
- **VIII. Assistants and the app do the same things**: no capability is
  added or removed on either side; MCP tool calls get the same signed-in
  GraphQL budgets as the app (contracts/budgets.md), so an assistant gets
  neither more nor less. The `panic-probe` route exists only in a test
  build and is not a capability. PASS, no exception needed.
- **DMCA guardrail**: not engaged (nothing exposes content beyond a
  world). PASS.

Post-design re-check (after research.md, data-model.md, contracts/): all
gates still pass; no Complexity Tracking entries.

## Project Structure

### Documentation (this feature)

```text
specs/127-server-resilience/
├── spec.md
├── plan.md              # this file
├── research.md          # R1-R13, audit item status table
├── data-model.md        # in-process types; no migration
├── quickstart.md        # how to prove each story
├── contracts/
│   ├── refusals.md      # every refusal's shape and fixed reason
│   ├── budgets.md       # every budget's starting value and env override
│   ├── probes.md        # healthz/readyz, startup, shutdown, companion health
│   └── telemetry.md     # three new instruments and labels
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                   # [profile.release] panic = "unwind"; [profile.release-probe]
config/graphql-budgets.json                  # NEW: one source for GraphQL budgets (server + JS check)
config/graphql-budgets.fixtures.json         # NEW: shared counting fixtures (Rust and JS tests agree)
apps/thunderforge/
├── Cargo.toml                               # feature panic-probe; tower/tower-http features
└── src/
    ├── main.rs                              # layer stack via resilience::router; startup wait; shutdown sequence
    ├── migrate.rs                           # waits for the database before migrating
    └── mcp_mount.rs                         # Contained(Mcp) layer on the MCP router
crates/thunderforge-server/
├── Cargo.toml                               # features: panic-probe; tower/tower-http features
└── src/
    ├── resilience/                          # NEW module
    │   ├── mod.rs                           # route classes (body cap + timeout per class, never nested), layer assembly
    │   ├── panic.rs                         # Surface, Contained, panic hook, counter
    │   ├── budgets.rs                       # GraphQL Budgets extension (literal pre-scan, depth/complexity/fields/aliases)
    │   ├── refusal.rs                       # RefusalReason, HTTP/GraphQL renderings, counter
    │   ├── supervisor.rs                    # LoopName, SupervisedLoop, restart/backoff/heartbeat, liveness
    │   ├── blocking.rs                      # spawn_blocking helpers behind semaphores (images, Argon2)
    │   ├── shutdown.rs                      # ShutdownToken, startup DB wait
    │   └── probe.rs                         # #[cfg(feature = "panic-probe")] test-only routes/fields
    ├── background.rs                        # spawn_periodic delegates to supervisor
    ├── db/mod.rs                            # session budgets as startup parameters
    ├── auth/**                              # 33 expects → errors; cfg(not(test)) deny expect_used/unwrap_used; Argon2 off-thread
    ├── graphql/websocket.rs                 # message cap, subscription cap, 1012 forwarder, Contained(Websocket)
    ├── play_field.rs, peer_signaling/registry.rs   # recover from poisoned locks
    ├── storage/transcode.rs (+ 7 callers)   # explicit Limits, off-thread, semaphore
    ├── markdown/mod.rs                      # input + block-quote caps
    ├── sheet_import/apply.rs                # PDF pre-scan, 8 MiB parse thread
    ├── network/listener.rs                  # delivery/adjudicator/presence under supervisor
    ├── dndbeyond/worker.rs, discord/requests.rs, storage/backfill.rs, telemetry/gate.rs
    └── telemetry/instruments.rs             # panics, refusals, loop.restarts
crates/thunderforge-pg/src/delivery.rs       # log errors at a bounded rate
crates/thunderforge-pdf/src/{lib,form,content}.rs   # nesting pre-scan, depth-capped walks, visited set
crates/thunderforge-telemetry-policy/src/lists.rs   # instruments + label keys
crates/thunderforge-discord/src/relay.rs     # RelayEnd, interaction semaphore, busy reply
apps/thunderforge-discord/src/main.rs        # exit status, health listener
scripts/
├── check-panic-profile.mjs                  # NEW, run by verify.mjs
├── resilience-probe.mjs                     # NEW, release-profile proof
├── check-graphql-contract.mjs               # also checks every operation against config/graphql-budgets.json
└── e2e/slices.json                          # NEW slice "resilience"
apps/web/e2e/resilience-*.spec.ts            # NEW
package.json                                 # e2e:resilience, e2e:resilience:integration, resilience:probe
AGENTS.md                                    # load shedding section describes what is installed
docs/adrs/20261222-128-server_resilience.md  # NEW ADR
docs/guides/telemetry.md                     # the three counters
docs/CONTRIBUTING.md                         # budgets, supervision, the probe
```

**Structure Decision**: all server-side machinery lives in one library
module, `crates/thunderforge-server/src/resilience/`, so `main.rs` only
composes it (constitution layout rule: apps are thin). Its layer assembly
takes the routers by class (probes, ordinary, uploads, long-lived) so tests
in the crate build the same stack around stub handlers. The companion's
changes stay in its own crate and app.

**Slice**: `scripts/e2e/slices.json` gains `resilience` (own prefix
`resilience-`; neighbours `live-sync.spec.ts`, `auth-providers.spec.ts`,
`canvas-authoring-map-import.spec.ts`, `dmca-takedown.spec.ts` with the
seams above; `paths`: `crates/thunderforge-server/src/resilience/**`,
`config/graphql-budgets.json`, `scripts/resilience-probe.mjs`,
`scripts/check-panic-profile.mjs`), and the root `package.json` gains
`e2e:resilience` and `e2e:resilience:integration`. Paths already owned by
another slice (`play_field.rs` and `markdown/**` belong to `companion`)
stay there; that slice runs too when they change (`pnpm e2e:which --diff`).

## Design notes by story

- **US1 Panics** (R8): profile, hook, `Contained`, poison recovery, CI
  check, release-probe. Order matters: catchers and the hook land before
  the profile flips, so the first unwinding build already logs and counts.
- **US2 Database** (R9, audit 3): a `db_unavailable` mapping helper in
  `auth/` (`sqlx::Error::PoolTimedOut` → 503) replaces each `expect`; the
  lint makes it stick; session budgets with `SET LOCAL` for the four long
  jobs.
- **US3 Budgets** (R1, R2): `config/graphql-budgets.json` read by both
  sides; the `Budgets` extension; handler-level body caps for `/graphql`
  and a `RequestBodyLimitLayer` for everything else; WebSocket caps in
  `serve_upgraded` and a subscription counter in the extension's
  `subscribe` hook.
- **US4 Content** (R3, R4, R6, R7): pre-scans and depth-capped walks;
  image `Limits`. Dice: reference `fix-dice-limits`; the US4 proof task
  checks whether it has landed.
- **US5 Load** (R6, R11): route classes, timeout, concurrency + shed,
  blocking helpers for decode and Argon2.
- **US6 Supervision** (R10): supervisor, `spawn_periodic` delegation,
  explicit registration of the woken loops, liveness, delivery error log.
- **US7 Lifecycle** (R5): startup wait, shutdown token, 1012 forwarder,
  20 s deadline.
- **US8 Companion** (R12).

## Complexity Tracking

No constitution violations to justify.
