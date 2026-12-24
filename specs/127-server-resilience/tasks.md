# Tasks: Server Resilience: One Bad Request Never Takes the Server Down

**Input**: design documents in `specs/127-server-resilience/` (spec.md,
plan.md, research.md, data-model.md, contracts/refusals.md,
contracts/budgets.md, contracts/probes.md, contracts/telemetry.md,
quickstart.md)

**Tests**: required, tests first. The owner's proof standard: each fix is
proven by a test that sends the bad input, kills the task or exhausts the
pool, and asserts the server keeps serving other requests. Every "test
first" task: write the test, **run it red, keep the log** at
`specs/127-server-resilience/red/<task id>-red.log` (a compile failure
against a not-yet-written API is an acceptable red; so is a test binary
killed by a stack overflow, since that is the bug), then implement until
it passes and keep `<task id>-green.log` beside it. A test that is
already green before its fix means the finding was wrong: say so in the
commit and in research.md.

**Proving a task**: `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib <module>"`
(with `CARGO_INCREMENTAL=0` while the memory watchdog runs; at most 2 test
workers beside other heavy jobs), `cargo test -p <crate>` for the small
crates, `pnpm test:scripts` for the scripts. Never the full suite while
iterating.

## Phase 1: Setup

- [X] T001 Enable features on existing dependencies (no new crates): `tower` `limit`, `load-shed`, `timeout`, `util`; `tower-http` `catch-panic`, `limit`, `timeout`; in `crates/thunderforge-server/Cargo.toml` and `apps/thunderforge/Cargo.toml`. Add feature `panic-probe = []` to `crates/thunderforge-server/Cargo.toml` and `panic-probe = ["thunderforge-server/panic-probe"]` to `apps/thunderforge/Cargo.toml`, default off. `cargo check -p thunderforge` passes.
- [X] T002 Create `crates/thunderforge-server/src/resilience/mod.rs` declaring `panic`, `refusal`, `budgets`, `supervisor`, `blocking`, `shutdown`, and `#[cfg(feature = "panic-probe")] probe` (empty files with module docs citing spec 127), and register `pub mod resilience;` in `crates/thunderforge-server/src/lib.rs`.
- [X] T003 [P] Create `config/graphql-budgets.json` with the signed-in and anonymous values from contracts/budgets.md (`literal_nesting`, `depth`, `complexity`, `fields`, `aliases`, `subscriptions`); create `config/graphql-budgets.fixtures.json` (about ten operation documents, including fragments spread many times, aliases, introspection and a deep literal, each with its expected `depth`, `fields`, `aliases` and `literal_nesting`), the shared fixture T029 and T032 both assert; and `specs/127-server-resilience/red/README.md` saying what the red/green logs are and how they are named.
- [X] T004 [P] Add `thunderforge.panics` (`{panic}`), `thunderforge.refusals` (`{refusal}`) and `thunderforge.loop.restarts` (`{restart}`) to `INSTRUMENTS`, and label keys `surface` and `loop` to `SERVER_METRIC_ATTRIBUTES`, in `crates/thunderforge-telemetry-policy/src/lists.rs` (contracts/telemetry.md); add the three counters to `Recorders` in `crates/thunderforge-server/src/telemetry/instruments.rs`. Run the policy crate's and `telemetry::instruments` tests.

## Phase 2: Foundational (blocks every story)

- [X] T005 [P] Test first in `crates/thunderforge-server/src/resilience/refusal_tests.rs` (register under `#[cfg(test)]` in `resilience/mod.rs`): `RefusalReason`'s strings are exactly the fixed list in contracts/refusals.md; each renders its HTTP status, `Retry-After` and JSON body; the GraphQL rendering carries `extensions.code = "BUDGET_EXCEEDED"`, `budget` and `limit`; rendering increments `refusals{reason}`. Run it red, keep the log.
- [X] T006 Implement `crates/thunderforge-server/src/resilience/refusal.rs` (`RefusalReason`, `Refusal { reason, limit }`, `into_response()`, `graphql_error()`, `count()`) until T005 is green.
- [X] T007 [P] Test first in `crates/thunderforge-server/src/resilience/panic_tests.rs`: inside `Contained::new(Surface::Graphql, fut)` a panic yields `Err(Contained)` and the hook emits exactly one `tracing` error event carrying the surface and `file:line` (captured with a test subscriber); with no wrapper the surface is `other`; a panic whose payload is not a string logs a fixed message; the message passes through `telemetry::redact`; `panics{surface}` rises by one per panic; the hook itself never panics on a payload whose `Display` panics. Run it red, keep the log.
- [X] T008 Implement `crates/thunderforge-server/src/resilience/panic.rs`: `Surface` (data-model.md), the thread-local current surface, `Contained` future wrapper, `ContainLayer` (sets the surface around each poll and wraps tower-http `CatchPanicLayer` with a handler answering 500 `{"error":"internal_error"}`), and `install_hook()` (chains to nothing; logs and counts once) until T007 is green.
- [X] T009 [P] Test first in `crates/thunderforge-server/src/resilience/blocking_tests.rs`: `blocking::run(&SEM, f)` returns `Err` for a panicking `f` and counts `panics{blocking}`; with a semaphore of 2 and 6 jobs, at most 2 run at once (max-concurrency counter); `blocking::run_with_stack(8 MiB, f)` survives a recursion that overflows tokio's 2 MiB blocking stack. Run it red, keep the log.
- [X] T010 Implement `crates/thunderforge-server/src/resilience/blocking.rs` (`run`, `run_with_stack`, named semaphores `IMAGE_DECODES` from `THUNDERFORGE_IMAGE_DECODES` default 2 and `ARGON2` sized to `available_parallelism`) until T009 is green.

**Checkpoint**: refusals, panic containment and blocking helpers exist and are tested.

## Phase 3: User Story 1 - A crash in one request stays in that request (P1) 🎯 MVP

**Goal**: any panic ends only its request or socket, is logged once with location and surface, and counted; the release build unwinds.

**Independent test**: `pnpm resilience:probe` (release-probe build) reports four contained panics and a server still serving; `node scripts/check-panic-profile.mjs` fails on an abort profile.

### Tests first

- [X] T011 [P] [US1] In `crates/thunderforge-server/src/resilience/router_tests.rs`: build the stack with `resilience::layers` around stub routes: a panicking axum handler answers 500 `internal_error` while a concurrent ordinary request answers 200; a test schema with a panicking resolver behind the GraphQL route layer counts `panics{graphql}`; a panicking route on a router wrapped like `mcp_mount` counts `panics{mcp}`. Run it red, keep the log.
- [X] T012 [P] [US1] In `crates/thunderforge-server/src/graphql/websocket_tests.rs` (new; register in `graphql/mod.rs`): two sockets served through `serve` over channels with a test schema; a subscription that panics closes socket A only; socket B keeps receiving; `panics{websocket}` +1; `OpenSocket`'s count returns to 1. Run it red, keep the log.
- [X] T013 [P] [US1] In `crates/thunderforge-server/src/play_field.rs` tests and `crates/thunderforge-server/src/peer_signaling/registry.rs` tests: poison each registry's mutex (panic in a thread while holding it), then claim / signal / release: each works, no panic. Run it red, keep the log.
- [X] T014 [P] [US1] In `scripts/__tests__/check-panic-profile.test.mjs`: on fixture trees, an `abort` release profile fails naming `[profile.release] panic`; `unwind` (or no `panic` key) passes; a `Dockerfile`, `Makefile` or `scripts/ci.sh` that names `panic-probe` fails. Run it red (`pnpm test:scripts`), keep the log.

### Implementation

- [X] T015 [US1] In `crates/thunderforge-server/src/resilience/mod.rs`: `layers(router)` applies `ContainLayer(Surface::Http)` outermost; expose `graphql_layer()` (`Surface::Graphql`) and `mcp_layer()` (`Surface::Mcp`). In `apps/thunderforge/src/main.rs`: call `resilience::panic::install_hook()` right after telemetry is installed; route-layer `graphql_layer()` on `graphql_router` and `public_graphql_router` (`main.rs:725-757`); apply `layers` to `app` (`main.rs:822-876`). In `apps/thunderforge/src/mcp_mount.rs`: wrap the MCP router in `mcp_layer()`. T011 green.
- [X] T016 [US1] In `crates/thunderforge-server/src/graphql/websocket.rs` `serve_upgraded`/`serve` (`:30-66`): run the connection inside `Contained::new(Surface::Websocket, ..)`. T012 green.
- [X] T017 [P] [US1] In `crates/thunderforge-server/src/play_field.rs` (`:107,132,146,175,187`) and `crates/thunderforge-server/src/peer_signaling/registry.rs` (`:116,136,151,168,189,203,209`): replace each poison `expect` with `unwrap_or_else(PoisonError::into_inner)` as `play_pause/live_play.rs:46` does, with a comment why the state stays consistent. T013 green.
- [X] T018 [US1] Write `crates/thunderforge-server/src/resilience/probe.rs` (`#[cfg(feature = "panic-probe")]` only): route `GET /api/__probe/panic`, query field `_probePanic` marked for MCP, subscription `probePanic`, each panicking; mount them in `apps/thunderforge/src/main.rs` and the schema roots only under the feature. `cargo check -p thunderforge` and `cargo check -p thunderforge --features panic-probe` both pass; the committed `apps/thunderforge/schema.graphql` is unchanged.
- [X] T019 [US1] Write `scripts/check-panic-profile.mjs` (reads root `Cargo.toml` `[profile.release]`; greps `Dockerfile`, `Makefile`, `scripts/ci.sh` for `panic-probe`) and run it from `scripts/verify.mjs`. T014 green.
- [X] T020 [US1] In root `Cargo.toml` (`:119-121`): `panic = "unwind"` with a comment naming spec 127 and that the wasm engine still aborts by its target's default; add `[profile.release-probe]` (`inherits = "release"`, `lto = false`, `codegen-units = 16`). Confirm the engine: `cargo build -v -p thunderforge-engine --target wasm32-unknown-unknown` passes no `-C panic=unwind` and `rustc --print cfg --target wasm32-unknown-unknown` prints `panic="abort"`; keep the output in `red/T020-engine-abort.log`. `cargo check --target wasm32-unknown-unknown -p thunderforge-engine` passes.
- [X] T021 [US1] Write `scripts/resilience-probe.mjs` and root `package.json` script `resilience:probe`: build `cargo build --profile release-probe -p thunderforge --features panic-probe`, start the binary on a free port against this checkout's stack (`make e2e-stacks`), then run quickstart §2 steps 1-5 (HTTP route, `_probePanic`, the MCP tool for `_probePanic`, `probePanic` subscription), asserting the process lives, `/api/readyz` is 200, an ordinary query answers, the first socket still receives events, and the log has one contained-panic line per panic with its surface. Also send the release-probe binary quickstart §4's hostile requests (over-deep, alias bomb, 5 000-deep literal, 2 MiB JSON) once US3 has landed and assert each is refused and the server still serves (SC-001 in the release build). Run green, keep `red/T021-green.log`; then set `panic = 'abort'` temporarily, run red, keep `red/T021-abort-red.log`, and restore the profile with `mcp__gitops__restore`. **Done 2026-12-22** (release-probe build of main 7d02662f + spec 127, 11 min): the four surfaces contained (http, graphql, mcp, websocket closed 1013), the process alive, readyz 200, the watching socket still ticking, one contained-panic line per surface; the four hostile requests refused (depth 8, aliases 10, literal_nesting 16 in 2 ms, 413 body_size) and the server serving after. The 2 MiB body goes through curl: the server answers 413 on the declared length and closes without reading the body, and Node's fetch fails its write with EPIPE and drops the answer. Red with `panic = 'abort'`: the first panic (http) ended the process after the hook's line. Logs: `red/T021-green.log`, `red/T021-abort-red.log`.

**Checkpoint**: US1 done; any panic is an error, never an outage.

## Phase 4: User Story 2 - Database trouble is an error, not a crash (P1)

**Goal**: no request path panics on a database failure; sessions carry statement, idle-in-transaction and lock budgets.

**Independent test**: with the pool exhausted, every sign-in path answers 503 `db_unavailable`, then succeeds when released; a long query is cancelled and its slot reused.

### Tests first

- [X] T022 [P] [US2] In `crates/thunderforge-server/src/auth/pool_exhaustion_tests.rs` (new; register under `#[cfg(test)]` in `auth/mod.rs`): an `AppState` whose pool has one connection with a 1 s acquire timeout, that connection held: password sign-in (`sessions.rs`), OAuth start and callback (`oauth.rs`), 2FA verify and consume (`two_factor/verification.rs`), enrolment (`two_factor/enrolment.rs`), first-run setup status and steps (`admin_setup.rs`), bootstrap (`admin_bootstrap.rs`), recovery (`two_factor/recovery.rs`), requirement and policy (`two_factor/requirement.rs`, `two_factor/policy.rs`) each answer 503 with code `db_unavailable` within 2 s and the test process is intact; after release, sign-in answers 200. Run it red (today each panics), keep the log.
- [X] T023 [P] [US2] In `crates/thunderforge-server/src/db/session_budget_tests.rs` (new; register in `db/mod.rs`): a pool built by `pool_options` with budgets overridden to 1 s: `pg_sleep(3)` fails with SQLSTATE 57014 and the next query on the pool succeeds; a transaction idle 2 s is ended (25P03/57P01 on next use) and its row lock released; a statement waiting on a held row lock fails with 55P03 after 1 s; inside `db::long_job(&mut tx)` the same `pg_sleep(3)` succeeds. Run it red, keep the log.

### Implementation

- [X] T024 [US2] Add `crates/thunderforge-server/src/auth/db_errors.rs`: `db_unavailable(&sqlx::Error) -> Response` mapping `PoolTimedOut` (and connection errors) to 503 `auth_session_error(.., "db_unavailable", "The service is busy. Try again in a moment.")` with `Retry-After: 1` and `refusals{db_unavailable}`, else 500; register in `auth/mod.rs`.
- [X] T025 [US2] Replace the 33 `expect`s with `?`/early returns through T024's mapping: `auth/sessions.rs:445,454`; `auth/oauth.rs:18,25,85,583,588,652,657`; `auth/two_factor/verification.rs:92,102,173,181`; `auth/two_factor/enrolment.rs:84,105,151,158,220`; `auth/admin_setup.rs:109,127,501,692,720,757`; `auth/admin_bootstrap.rs:354,359`; `auth/two_factor/requirement.rs:256,307`; `auth/two_factor/recovery.rs:504,512`; `auth/two_factor/policy.rs:25,79`; `auth/oauth_store.rs:110` (hashing error → 500). T022 green.
- [X] T026 [US2] In `crates/thunderforge-server/src/auth/mod.rs` add `#![cfg_attr(not(test), deny(clippy::expect_used, clippy::unwrap_used))]`; move `auth/provider_wiring.rs:123,129,170` test helpers under `#[cfg(test)]`; fix anything else clippy reports. `cargo clippy -p thunderforge-server -- -D warnings` passes; keep the log. **Done**: `provider_wiring` was already registered under `#[cfg(test)]` (`auth/mod.rs:126`), so nothing moved; clippy clean, `red/T026-green.log`.
- [X] T027 [US2] In `crates/thunderforge-server/src/db/mod.rs` (`pool_options`, `:22-28`): set `statement_timeout`, `idle_in_transaction_session_timeout`, `lock_timeout` as connect-option startup parameters from `THUNDERFORGE_DB_STATEMENT_TIMEOUT_SECS` (30), `THUNDERFORGE_DB_IDLE_TX_TIMEOUT_SECS` (60), `THUNDERFORGE_DB_LOCK_TIMEOUT_SECS` (10); add `long_job(&mut tx)` (`SET LOCAL statement_timeout = '300s'`). Use it in account deletion (`users/deletion_pg.rs`), world deletion (`graphql/mutations_worlds.rs`), user export (`users::export_router`'s handler in `users/mod.rs`) and the backfill (`storage/backfill.rs`). Confirm `db::baseline::migrate_url` uses its own connection (unaffected). T023 green.
- [X] T028 [US2] Run `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib"` once with the budgets on; grep the log for `57014`/`55P03`/`25P03`; any legitimate query over budget gets `long_job` or a named reason in research.md R9. Keep `red/T028-budgets-on.log`. **Done 2026-12-22**: 3 062 passed, 0 failed, on main 7d02662f with test pools carrying the same session budgets (`test_support::budgeted_test_options`); no `57014`, `55P03` or `25P03` anywhere in the log, so no query needed `long_job`.

**Checkpoint**: US2 done.

## Phase 5: User Story 3 - Oversized and expensive requests are refused cleanly (P1)

**Goal**: GraphQL depth/complexity/field/alias/literal budgets per endpoint, body caps that reach the GraphQL extractor, WebSocket message and subscription caps; no real operation refused.

**Independent test**: quickstart §4's hostile requests are each refused with their named budget while a parallel ordinary request succeeds; every shipped web operation and MCP tool passes.

### Tests first

- [X] T029 [P] [US3] In `crates/thunderforge-server/src/resilience/budgets_tests.rs`: against a test schema with the `Budgets` extension: a literal nested 5 000 deep (in a JSON-scalar argument) is refused `literal_nesting` in < 100 ms with no stack growth (run on a 256 KiB thread to prove it never recurses); depth 17 / 9 refused signed-in / anonymous; 51 / 11 aliases refused; complexity and fields over budget refused with fragments expanded (one fragment spread 200 times counts 200x); the standard introspection query passes signed-in; a request with no `Budget` in its data gets the anonymous budget; each refusal is `BUDGET_EXCEEDED` with its budget and limit. Also assert the numbers in `config/graphql-budgets.fixtures.json` (depth, fields, aliases per fixture document). Run it red, keep the log.
- [X] T030 [P] [US3] In `crates/thunderforge-server/src/resilience/body_limit_tests.rs`: through the real layer stack: `/api/graphql` and `/api/graphql/public` with a 2 MiB JSON body → 413 `body_size`; the same 2 MiB chunked without `Content-Length` → refused, never parsed; multipart 40 MiB → accepted; multipart 60 MiB → 413; 9 files → refused; `/api/authentication/login` 2 MiB → 413; an upload route (`map_import`) 40 MiB → accepted. Run it red, keep the log.
- [X] T031 [P] [US3] In `crates/thunderforge-server/src/graphql/websocket_tests.rs`: a 2 MiB frame closes that socket with 1009 while a second socket keeps receiving; the 65th concurrent subscription on one socket gets a graphql-ws `error` with `BUDGET_EXCEEDED`/`subscriptions` and the socket stays open; completing one frees a slot. Run it red, keep the log.
- [X] T032 [P] [US3] In `scripts/__tests__/graphql-budgets.test.mjs`: the JS budget counter in `scripts/check-graphql-contract.mjs` gives the same depth, fields and aliases as `config/graphql-budgets.fixtures.json` (the file T029 also asserts), and fails an operation over budget naming it. Run it red, keep the log.
- [X] T033 [P] [US3] In `crates/thunderforge-server/src/mcp/budget_tests.rs` (new; register in `mcp/mod.rs`): every tool `mcp::mount::tool_names(&schema.sdl())` yields, executed through the MCP executor's operation builder, passes the signed-in budget (list any that fail with their numbers). Run it red, keep the log.

### Implementation

- [X] T034 [US3] Implement `crates/thunderforge-server/src/resilience/budgets.rs`: `Budget` loaded from `config/graphql-budgets.json` via `include_str!`; extension whose `parse_query` pre-scans the raw text (string- and comment-aware bracket depth) before calling `next`, then walks the parsed document (fragments expanded) for depth, complexity, fields and aliases; `subscribe` counts per-connection subscriptions from a counter in the connection's `Data`; refusals through `refusal.rs`. In `apps/thunderforge/src/main.rs:604-621` and `apps/thunderforge/src/mcp_mount.rs:61,76`: add the extension and `.limit_depth`/`.limit_complexity` at the signed-in values; `graphql_handler` inserts `Budget::SIGNED_IN`, `graphql_public_handler` (`main.rs:110-127`) `Budget::ANONYMOUS`, the MCP executor `Budget::SIGNED_IN`. T029, T033 green.
- [X] T035 [US3] Body caps, applied **per route class, never nested** (a 1 MiB layer outside a 50 MiB one caps uploads at 1 MiB, since the outer `Limited` wins): introduce in `crates/thunderforge-server/src/resilience/mod.rs` the route classes `Probe`, `Ordinary`, `Upload`, `LongLived` and `resilience::assemble(classes)`, which puts `RequestBodyLimitLayer` 1 MiB (`THUNDERFORGE_MAX_BODY_BYTES`) on `Ordinary` and `LongLived`, 50 MiB on `Upload` (`map_import::router`, `assets_serve::{canvas,lore,actor,feedback}::router`, `sheet_import::route::router`, `image_upload_tickets::router`, `image_generation::worker_routes::router`, and `/graphql`), none on `Probe`; regroup `api_router` in `apps/thunderforge/src/main.rs` into those classes. Replace the `GraphQLRequest` extractor in both GraphQL handlers with `resilience::graphql_body` (cap by content type: 1 MiB JSON, 50 MiB multipart; `MultipartOptions { max_file_size: MAX_UPLOAD_BYTES, max_num_files: 8 }` into `async_graphql::http::receive_body`), so `/graphql` JSON stays at 1 MiB inside the `Upload` class; keep existing per-route `DefaultBodyLimit`s that opted-in extractors rely on (map import) and remove only the ineffective one at `main.rs:736`. T030 green.
- [X] T036 [US3] WebSocket caps: in `graphql_ws_handler` (`main.rs:129-142`) set `max_message_size` and `max_frame_size` to 1 MiB and record `refusals{ws_message}` on the 1009 close; insert the per-socket subscription counter in `on_connection_init` (`graphql/websocket.rs:59-63`). T031 green.
- [X] T037 [US3] Extend `scripts/check-graphql-contract.mjs` to count depth, fields, aliases and literal nesting per rendered operation and fail any over `config/graphql-budgets.json`'s signed-in budget (public operations, `submitTakedownNotice`, `sharedCollection`, `sharedAbility`, `sharedItem`, `sharedActor`, also against the anonymous one); print the maximum per budget. T032 green. Record the measured maxima in a "measured" column in `specs/127-server-resilience/contracts/budgets.md`; raise a budget rather than narrow an operation.

**Checkpoint**: US3 done.

## Phase 6: User Story 4 - Pathological content is refused (P1)

**Goal**: PDF, markdown, image and other recursive input bounded; each proven by a pathological regression test.

**Independent test**: each test in T038-T041 completes in bounded time with a clear refusal, and the next request is served.

### Tests first

- [X] T038 [P] [US4] In `crates/thunderforge-pdf/src/nesting_tests.rs` (new; register in `lib.rs`), with PDFs built in the test: 10 000 nested arrays → `from_bytes_bounded` refuses with a nesting error in < 1 s; a form field whose value is `5 0 obj [5 0 R]` → `form::text_of` terminates (visited set); a content stream operand nested 10 000 arrays → `content::operand_of` bounded. Run it red (an overflowed test binary or a hang under `timeout 30` is the red), keep the log.
- [X] T039 [P] [US4] In `crates/thunderforge-server/src/sheet_import/nesting_tests.rs` (new; register in `sheet_import/mod.rs`): importing T038's nested PDF through `apply.rs` returns the sheet-import error "This PDF nests deeper than 64 levels and can't be read." and counts `refusals{nesting}`; a following ordinary import succeeds. Run it red, keep the log. **Done 2026-12-22**: the test reads through `sheet_import::read::read_off_runtime`, the seam both apply.rs and the D&D Beyond worker call (the full `apply_sheet_import_impl` path needs storage and a seeded actor, and adds nothing to the parse). Red: the refusal read right, nothing counted it.
- [X] T040 [P] [US4] In `crates/thunderforge-server/src/markdown/nesting_tests.rs` (new; register in `markdown/mod.rs`): 50 000 nested `>`; 50 000 nested list items; 100 000 `[`; a 300 KiB document: each is refused or flattened within 2 s; the lore assistant text path (`graphql/lore_assistant_text.rs`) handles the same inputs. Run it red, keep the log.
- [X] T041 [P] [US4] In `crates/thunderforge-server/src/storage/transcode_limits_tests.rs` (new; register in `storage/mod.rs`): a valid PNG header claiming 100 000 x 100 000 (a few hundred bytes) → refused `image_limits` with no large allocation (peak RSS delta < 64 MiB); 20 000 x 10 → refused by dimension; `examples/maps/little-fish-academy.dd2vtt`'s 6144 x 3456 image → accepted. Run it red, keep the log.
- [X] T042 [US4] Dice: check `git log main..fix-dice-limits`. If it has landed on `main`, confirm its regression tests cover a 10 000-deep expression and a huge repeat count and note the commit here; if not, record "pending on fix-dice-limits" in this task and in the proof (T077). Do not duplicate the fix. **Done 2026-12-22**: landed on `main` as ad8f9bab (parser: length 1 000, depth 32, iterative drop; counts past u32 → `DiceCountExceeded`, sides over 10 000 → `DieTooLarge`) and 95304437 (`rollDice`/`validateDiceFormula` check length before any database work). `crates/thunderforge-dice/src/limits_tests.rs` covers a 1 MiB run of `(`, 499-deep chains on a small stack and `4294967297d6`.

### Implementation

- [X] T043 [US4] In `crates/thunderforge-pdf/src/lib.rs` (`from_bytes_bounded`, `:103-110`): a linear nesting pre-scan (`[` and `<<` outside literal strings and declared stream lengths, cap 64) before `load_mem`; in `src/form.rs:163-176` `text_of` add a depth argument (cap 32) and a visited set of object ids; in `src/content.rs:40-47` `operand_of` a depth cap. T038 green.
- [X] T044 [US4] In `crates/thunderforge-server/src/sheet_import/apply.rs:212-216` and `crates/thunderforge-server/src/dndbeyond/worker.rs:206`: parse through `resilience::blocking::run_with_stack(8 MiB, ..)`; map the nesting error to the sheet-import refusal with `refusals{nesting}`. T039 green. **Done 2026-12-22**: both sites call `read_off_runtime` (new `sheet_import/read.rs`, split from apply.rs at the file-length cap): 8 MiB stack via `run_with_stack`, panic contained, `refusals{nesting}` counted. Also `image_generation/candidate.rs` now checks with `decode_bounded`.
  **Follow-up 2026-12-23 (owner-approved, `flate2` added to `thunderforge-pdf`)**: the gap the T044 stack was headroom for is closed. Compressed object streams, the repair path's header search and cross-reference entries pointing into skipped stream bodies all reached lopdf's recursion unscanned; each is now scanned before lopdf parses it (`nesting::file_verdict`, `object_streams.rs`; research.md R3). Tests: `crates/thunderforge-pdf/src/object_stream_tests.rs` (100 000 arrays in a FlateDecode ObjStm, an index offset into a string, the repair and xref paths, an inflate bomb, the stream-count cap, LZW and predictor refusals, an ordinary ObjStm still opening), red on an 8 MiB child-process stack, then green.
- [X] T045 [US4] In `crates/thunderforge-server/src/markdown/mod.rs:29-46`: refuse input over 256 KiB and flatten block-quote nesting past 32 with a linear pre-scan; apply the same entry in `graphql/lore_assistant_text.rs:130-160`. T040 green.
- [X] T046 [US4] In `crates/thunderforge-server/src/storage/transcode.rs:42-50,134,334`: decode through `ImageReader` with explicit `Limits` (16 384 px per side, `max_alloc` from `THUNDERFORGE_IMAGE_MAX_ALLOC_MB` default 256), returning the upload's error "This image is too large to process (max 16384 px per side, 256 MiB decoded)." and `refusals{image_limits}`. T041 green.
- [X] T047 [US4] Recursion review: re-run a direct- and mutual-recursion scan over `crates/` and `packs/` code reachable from caller input (GraphQL arguments, uploads, MCP arguments, imports); append what it finds, bounded or not, to research.md R7, and add a test-first task here for each unbounded one found.

**Checkpoint**: US4 done.

## Phase 7: User Story 5 - Slow work cannot starve everyone else (P2)

**Goal**: request timeouts by route class, load shedding with probes exempt, image decode and Argon2 off the async workers behind semaphores.

**Independent test**: T048 and T049 green; `AGENTS.md` describes what is installed.

### Tests first

- [X] T048 [P] [US5] In `crates/thunderforge-server/src/resilience/load_tests.rs`: with test values (in-flight 4, ordinary timeout 200 ms, upload 1 s): four held requests, the fifth answers 503 `busy` with `Retry-After: 1` in < 100 ms; `/api/healthz` and `/api/readyz` still answer 200; a handler sleeping 300 ms on an ordinary route → 503 `timeout`, on an upload route → 200; an `/api/ws` upgrade is not timed out. Run it red, keep the log.
- [X] T049 [P] [US5] In `crates/thunderforge-server/src/resilience/blocking_load_tests.rs` (multi-thread runtime, 2 workers): while 10 decodes of a 8192 x 8192 PNG and 20 Argon2 hashes run through the production entry points, an ordinary handler's latency stays within 2x its idle latency (SC-005). Run it red, keep the log.

### Implementation

- [X] T050 [US5] In `crates/thunderforge-server/src/resilience/mod.rs`, on T035's route classes: `TimeoutLayer` per class (`THUNDERFORGE_REQUEST_TIMEOUT_SECS` 30, `THUNDERFORGE_UPLOAD_TIMEOUT_SECS` 300, none for long-lived), and `ConcurrencyLimitLayer` + `LoadShedLayer` (`THUNDERFORGE_MAX_IN_FLIGHT` 256) with `HandleErrorLayer` → `refusal.rs`. Move `users::export_router` and the resumable downloads into `Upload` for their time budget (their bodies are small); probes stay outside every limit; `/ws` and `/mcp` stay `LongLived`. T048 green.
- [X] T051 [US5] Route every image decode through `resilience::blocking::run(&IMAGE_DECODES, ..)`: `graphql/mutations_assets.rs:151`, `graphql/mutations_lore_images.rs:111`, `graphql/mutations_actor_images.rs:156`, `graphql/mutations_world_images.rs:250`, `map_import/image.rs:96,139`, `feedback/graphql.rs:543` (and its caller `:443`).
- [X] T052 [US5] Argon2 off the workers: add `hash_password_off_thread`/`verify_off_thread` in `crates/thunderforge-server/src/auth/sessions.rs` using `blocking::run(&ARGON2, ..)`, and use them at `sessions.rs:472`, `account_creation.rs:36`, `password_change.rs:179`, `admin_setup.rs:487`, `admin_bootstrap.rs:111,338,489`, `oauth_store.rs:109`. T049 green.
- [X] T053 [US5] Rewrite `AGENTS.md` §3 "Load Shedding Middleware" to describe the installed stack (route classes, budgets, where the code lives), replacing the uninstalled example.

**Checkpoint**: US5 done.

## Phase 8: User Story 6 - Background work heals itself (P2)

**Goal**: every loop supervised (contained passes, restart with backoff, log once, heartbeats); liveness fails only for a loop dead or stalled past its threshold; delivery errors logged.

**Independent test**: T054-T056 green.

### Tests first

- [X] T054 [P] [US6] In `crates/thunderforge-server/src/resilience/supervisor_tests.rs` (`start_paused`): a pass that panics → counted `panics{background}`, next pass runs on time; a task that ends → restarted after 1 s, 2 s, 4 s … capped at 60 s, one "stopped" log and one "recovered" log (test subscriber), `loop.restarts{loop}` per restart; a loop without a heartbeat past `stall_after` → `liveness()` names it; a loop inside its backoff before `stall_after` → liveness passes; a finite loop at `Done` never fails liveness; after shutdown no restart happens. Run it red, keep the log.
- [X] T055 [P] [US6] In `crates/thunderforge-server/src/resilience/probe_route_tests.rs`: `/api/healthz` answers 503 `{"stalled":[...]}` for a stalled loop and 200 otherwise, and 200 with the pool closed; `/api/readyz` answers 503 with the pool closed and 200 with it open, whatever the loops. Run it red, keep the log.
- [X] T056 [P] [US6] In `crates/thunderforge-pg/src/delivery.rs` tests: a poll that errors 100 times in a minute logs the message once, then one summary line per minute with the suppressed count; `metrics.errors` still counts all 100. Run it red, keep the log.

### Implementation

- [X] T057 [US6] Implement `crates/thunderforge-server/src/resilience/supervisor.rs` (data-model.md `LoopName`, `SupervisedLoop`, backoff, heartbeat, `liveness()`, `stop_all()`). T054 green.
- [X] T058 [US6] Make `crates/thunderforge-server/src/background.rs` `spawn_periodic` take a `LoopName` and run under the supervisor; update its 8 callers: `session.rs:53`, `lore_sync/schedule.rs:120`, `feedback/schedule.rs:196`, `moderation/standing.rs:600`, `image_generation/sweep.rs:27`, `dndbeyond/sweep.rs:15`, `mcp/ending.rs:91`, `mail/schedule.rs:210`.
- [X] T059 [US6] Register the other loops with heartbeats: the presence sweep (`apps/thunderforge/src/main.rs:500`), the Discord adjudicator (`discord/requests.rs:336`), the D&D Beyond worker (`dndbeyond/worker.rs:38`, heartbeat on each claim or idle timeout), delivery (`network/listener.rs:278`, heartbeat per pass), the telemetry gate (`telemetry/gate.rs:45`), and the content-hash backfill (`storage/backfill.rs:174`, finite).
- [X] T060 [US6] `liveness_handler` (`apps/thunderforge/src/main.rs:146`) reads `supervisor::liveness()` per contracts/probes.md; `readiness_handler` unchanged. T055 green.
- [X] T061 [US6] In `crates/thunderforge-pg/src/delivery.rs:219-221`: log the poll error's message with `tracing::warn!`, at most once per minute plus a suppressed count. T056 green.

**Checkpoint**: US6 done.

## Phase 9: User Story 7 - Starting and stopping are graceful (P3)

**Goal**: startup waits ~60 s for the database; shutdown closes sockets with 1012 and exits within 20 s.

**Independent test**: T062-T064 green.

### Tests first

- [X] T062 [P] [US7] In `crates/thunderforge-server/src/resilience/shutdown_tests.rs` (`start_paused`): `wait_for_database` with a connect function failing 3 times then succeeding returns Ok with backoff 0.5, 1, 2 s; always failing returns Err after the 60 s window with the last error; cancelling the `ShutdownToken` during the wait returns at once. Run it red, keep the log.
- [X] T063 [P] [US7] In `crates/thunderforge-server/src/graphql/websocket_tests.rs`: three served sockets; cancel the `ShutdownToken`: each client half receives `Close(1012, "server restarting")`, and `OpenSocket`'s count reaches 0 within 1 s. Run it red, keep the log.
- [X] T064 [US7] Extend `scripts/resilience-probe.mjs` with a lifecycle phase: start the binary with `DATABASE_URL` pointing at a TCP forwarder that opens after 10 s (`THUNDERFORGE_DB_STARTUP_WAIT_SECS` default 60) → it serves; with the forwarder never opening and the wait set to 5 s → exits non-zero naming the cause; with three sockets and a slow request, `SIGTERM` → each socket gets 1012 and the process exits in < 20 s. Run it red, keep the log. **Done 2026-12-22**: waits for a database that opens after 10 s and serves (13.1 s); with none and a 5 s wait exits 1 naming the database; SIGTERM with three sockets exits in 101 ms, each closed 1012. Gap: the probe holds sockets, not a slow request, during SIGTERM, so an in-flight HTTP request finishing inside the window (axum graceful shutdown) is not asserted by any test. Log: `red/T064-green.log`.

### Implementation

- [X] T065 [US7] Implement `crates/thunderforge-server/src/resilience/shutdown.rs` (`ShutdownToken`, `wait_for_database`); call it in `apps/thunderforge/src/migrate.rs::before_serving` before migrating; turn the startup `expect`s at `apps/thunderforge/src/main.rs:623-643` into a logged error and non-zero exit. T062 green.
- [X] T066 [US7] In `crates/thunderforge-server/src/graphql/websocket.rs`: give `GraphQLWebSocket` an mpsc sink and forward to the real sink; on `ShutdownToken` cancel, send `Close(1012, "server restarting")` and end. In `apps/thunderforge/src/main.rs:870-909`: `shutdown_signal` cancels the token; after `axum::serve` returns, wait for `OpenSocket` = 0, `supervisor::stop_all()`, flush telemetry, all under a 20 s `timeout`. T063, T064 green.
- [X] T067 [P] [US7] In `apps/web/src/engine/world/sync/__tests__/socketKeepAlive.test.ts` (or a new sibling test): a socket closed with 1012 is retried by the client built in `subscriptionClient.ts` (`retryAttempts: Infinity`) and the catch-up query runs. Run it red if it fails, keep the log either way.

**Checkpoint**: US7 done.

## Phase 10: User Story 8 - The Discord companion fails loudly and boundedly (P3)

**Goal**: non-zero exit on gateway close, bounded interactions, a health endpoint.

**Independent test**: T068-T069 green.

### Tests first

- [X] T068 [P] [US8] In `crates/thunderforge-discord/src/relay_tests.rs`: with the fake gateway (`fake.rs`), a gateway that ends yields `RelayEnd::GatewayClosed`, a stop yields `Stopped`; 100 interactions at once with a bound of 32 run at most 32 concurrently, and one still waiting after 2 s gets the busy reply; none is dropped without a reply. Run it red, keep the log.
- [X] T069 [P] [US8] In `apps/thunderforge-discord/src/main.rs` tests: `exit_code(RelayEnd::GatewayClosed)` is failure, `Stopped` success; the health router answers 200 `{"gateway":true,"database":true}` and 503 when either is false. Run it red, keep the log.

### Implementation

- [X] T070 [US8] In `crates/thunderforge-discord/src/relay.rs` (`:690-713`): `run` returns `RelayEnd`; interactions behind a 32-permit semaphore with a 2 s wait then a busy reply; expose gateway-connected state. T068 green.
- [X] T071 [US8] In `apps/thunderforge-discord/src/main.rs` (`:174-189`): exit with failure on `GatewayClosed`; serve `/healthz` on `--health-port`/`DISCORD_HEALTH_PORT` (default 8081) per contracts/probes.md. T069 green.

**Checkpoint**: US8 done.

## Phase 11: Polish & Cross-Cutting

- [X] T072 [P] Add the three counters to "Counts" in `docs/guides/telemetry.md` (panics by where they were contained, refusals by fixed reason, background loop restarts by loop name; never a message, path or input), per contracts/telemetry.md.
- [X] T073 [P] Write `docs/adrs/20261222-128-server_resilience.md` (unwind in the server, contain per surface, supervise loops into liveness, budgets per endpoint, body caps at the layer) and add it to `docs/adrs/README.md`; link it from spec.md's Context.
- [X] T074 [P] In `docs/CONTRIBUTING.md`: a "Resilience" section: the budgets and where they live (`config/graphql-budgets.json`, contracts/budgets.md), how to register a background loop (`LoopName`), never `expect` on I/O in request paths, the `panic-probe` feature and `pnpm resilience:probe`.
- [X] T075 Add slice `resilience` to `scripts/e2e/slices.json` (own prefix `resilience-`; neighbours `live-sync.spec.ts`, `auth-providers.spec.ts`, `canvas-authoring-map-import.spec.ts`, `dmca-takedown.spec.ts` with the seams in plan.md; paths `crates/thunderforge-server/src/resilience/**`, `config/graphql-budgets.json`, `config/graphql-budgets.fixtures.json`, `scripts/resilience-probe.mjs`, `scripts/check-panic-profile.mjs`) and `e2e:resilience`, `e2e:resilience:integration` to root `package.json`; `node scripts/verify.mjs`'s e2e-slices check passes.
- [X] T076 Write `apps/web/e2e/resilience-refusals.spec.ts`: as a signed-out caller and a signed-in player, the quickstart §4 hostile requests (over-deep, alias bomb, literal nested 5 000 deep, 2 MiB JSON) are each refused with their contract shape, a 40 MiB map image upload is accepted, and a second page in a world keeps receiving a token move throughout. Run it red before US3 lands if sequencing allows, keep the log. **Done 2026-12-22**: three tests: the signed-out caller, the signed-in caller plus a 40 MiB map upload, and a second page of the same world receiving a token move after the hostile requests. No red was captured, because US3 had landed before the spec was written.
- [X] T077 Proof (US1-US8 slice): run `pnpm e2e:resilience` alone with `--record-durations`, grep the log for ✘, and record the result and wall time here; record `pnpm resilience:probe`'s result (both phases) and the dice status from T042. **Done 2026-12-22**: `pnpm e2e:resilience -- --record-durations` ran alone with one shard. 17 passed, 0 failed, 0 flaky, 0 skipped (the 3 resilience tests plus the auth-providers, dmca-takedown, live-sync and map-import neighbours). Wall time 780 s. No ✘ in `red/T077-e2e-resilience.log`. `pnpm resilience:probe`: every phase green (T021, T064). Dice: on main (T042), and the limit tests pass on mbr-dice 0.6.1 per spec 128.
- [ ] T078 Batch end (main session only): `make ci` locally, then the full e2e suite once (this change is cross-cutting: every request, every operation's validation, auth paths; Constitution VI); record both results here; run the project's `gc` target. **Branch gate 2026-12-23 (subagent; the full e2e suite is left for the main session)**: `make lint` 0 (235 s). `make ci` 0 (1 822 s): 1 370 web unit tests and the layout quick tier, 142 + 185 tests; the first attempt was killed by the memory watchdog while another session held 7 GB, and the re-run used `LAYOUT_WORKERS=4`. Server lib 3 062 / 0 failed. App bins 62 passed, with 2 failures that also fail at b2010e75 (`mcp_mount::tests::the_merged_schema_makes_the_read_tools` 199 vs 185; `mcp_reach_honesty_tests::no_tool_reaches_a_world_outside_the_grant` no entry for key). pdf/pg/sheet-import/discord/companion 212 / 0. `pnpm resilience:probe --all` green. Slices, one at a time with the rate-limit bypass: resilience 17/0, accounts 74/0, rules 21/0, combat 27/0, shared-connections 21/0, image-generation 29/0 (both re-run after `cargo build -p thunderforge-local-ai`; without the worker they skip 9 and 11), lore 19/0 (1 skipped), sheet-import 49/0, companion 13/0.

## Dependencies & Execution Order

- **Setup (T001-T004)** → **Foundational (T005-T010)** → stories.
- **US1 (T011-T021)** first: it is the MVP and every later story's
  "server keeps serving" assertion is only meaningful once panics are
  contained. Inside US1 the profile flip (T020) comes after the catchers
  (T015-T017) so the first unwinding build already logs and counts.
- **US2, US3, US4** depend only on Foundational and can run in parallel
  after US1 (different files, except `main.rs`: serialise T034, T035,
  T036 edits to it).
- **US5** after US3 (T050 regroups the routers T035 capped).
- **US6** after Foundational; T060 touches `main.rs` (serialise with US3/US5).
- **US7** after US6 (shutdown calls `supervisor::stop_all`).
- **US8** independent of the server stories.
- **Polish**: T075 after US3; T076 may be written before US3 to capture its red, and passes after US3; T077 after every story; T078 last.
- T021's hostile-request half runs after US3; its panic half does not wait.

## Parallel Examples

- Foundational: T005, T007, T009 (three test files) together; then T006, T008, T010.
- US1: T011, T012, T013, T014 together; then T015-T017 (T017 parallel to T015/T016).
- US3: T029-T033 together.
- US4: T038-T041 together; T043-T046 touch different crates and can run together.
- US6: T054-T056 together.
- US8: T068-T069 together, beside any server story.

## Implementation Strategy

1. Setup + Foundational, then US1 alone; stop and validate with
   `pnpm resilience:probe` (release-probe build). That alone turns every
   panic from an outage into an error.
2. US2, US3, US4 (the P1 hardening), each proven by its tests first.
3. US5, US6 (P2), then US7, US8 (P3).
4. Slice proof (T077), then the batch-end gate (T078) by the main session.
5. Commit after each task or tight group through `mcp__gitops__commit`
   with explicit paths (never `-A` with agents running); keep each red and
   green log in the same commit as its test or fix.
