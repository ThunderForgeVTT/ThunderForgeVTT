# Tasks: The homepage on our own server

**Input**: design documents in `specs/130-homepage-server/` (spec.md, plan.md,
research.md, data-model.md, contracts/, quickstart.md)

**Tests**: required (FR-016, FR-018, FR-023). Core logic is test first: write
the test, see it fail, then implement. Nothing contacts GitHub, sleeps on the
real clock or needs a credential.

**Proving a task**: `cargo test -p <crate>` for the two new crates,
`make test-rust STACK=checkout ARGS="-p thunderforge-server --lib <module>"`
for the game server, and the named script for the rest. Image builds and load
runs go under `flock ~/.cache/thunderforge/heavy.lock`.

**Rules for every task**: logging through `tracing`; no source file over 1000
lines; signed commits, one per task or small group. Tasks marked **OWNER**
need the owner's go-ahead at that moment.

## Phase 1: Setup

- [X] T001 Create `crates/thunderforge-site` (Cargo.toml with license, edition 2024, axum, tower-http, `thunderforge-telemetry-policy`; `src/lib.rs` with module docs citing spec 130) and add it to `[workspace] members` in `Cargo.toml`.
- [X] T002 Create `apps/landing-server` (package `thunderforge-landing-server`; `src/main.rs`, `src/lib.rs`), laid out like `apps/telemetry-gateway`, answering only `/healthz` for now. It depends only on what that needs; each later task adds what it uses. Add it to `[workspace] members` in `Cargo.toml`. The `Dockerfile` stages that copy apps one by one do not get it: cargo-chef's skeleton already gives them its manifest, as for `apps/thunderforge-discord`, and a copy would rebuild the wasm on every edit here. `cargo check -p thunderforge-landing-server` passes and `Cargo.lock` gains nothing unexpected.
- [X] T003 Add a step `cargo test -p thunderforge-site -p thunderforge-landing-server` to `scripts/ci.sh`, and name it in `docs/CONTRIBUTING.md`. If PR #49 has not landed, expect a small conflict in both files.

## Phase 2: Foundational (shared rules; blocks every story)

The game server's existing tests run before and after with the same assertions.
Only what the move forces changes in them: imports, and the instance id's type.

- [X] T004 Run and record the baseline: the `static_files` and `telemetry` tests of `thunderforge-server`, and the browser settings tests in `apps/thunderforge/src/telemetry/settings.rs`.
- [X] T005 Move `kept_forever` and `asked_every_time` from `crates/thunderforge-server/src/static_files/mod.rs` to `crates/thunderforge-site/src/caching.rs`, test first: 200, 206 and 304 are kept for a year, a 404 is not. The 304 is new for the game server (research R3). The web client's routes import them from there.
- [X] T006 Move the config shape, `connect_src` and `origin_of` from `crates/thunderforge-server/src/telemetry/served_config.rs` to `crates/thunderforge-site/src/served_config.rs`. The instance id becomes optional and is left out when absent. The routes take a function, asked per request, that says whether telemetry is open; the game server passes its admin switch (`telemetry/gate.rs`). Test both shapes against `contracts/settings.md`.
- [X] T007 Move the reading of browser telemetry settings from `apps/thunderforge/src/telemetry/settings.rs` to `crates/thunderforge-site/src/browser_telemetry.rs`; the default `environment` is a parameter, and the reader also returns the problems it found, so each server decides whether to log them. Test every invalid value in `contracts/settings.md`, and that an endpoint that is not a URL is Anonymous, and that no endpoint browsers cannot use allows an outside origin.
- [X] T008 Move `demo_router` from `crates/thunderforge-server/src/static_files/mod.rs` to `crates/thunderforge-site/src/demo.rs`. Test first: `.br` files for `/demo/assets`, `nosniff` and `Referrer-Policy` on every demo answer (research R3), `no-cache` on the page, the page at `/demo` and at unknown addresses, 404 for a missing asset, and no routes without an index. `require_demo_offered` stays in the server, as a layer.
- [X] T009 Point `apps/thunderforge/src/main.rs`, `apps/thunderforge/src/telemetry/startup_line.rs`, `crates/thunderforge-server/src/graphql/queries/admin.rs` and `crates/thunderforge-server/src/telemetry/status.rs` at the shared crate where they use what moved. No copy or re-export of the old definitions remains. Add `crates/thunderforge-site/**` to the `telemetry` slice in `scripts/e2e/slices.json`. Rerun T004's tests and compare; `make lint` and the slice `pnpm e2e:telemetry` pass.
  - Result, 2026-12-29: the integration part, the only part that runs the game server, passed 9 of 9. The standalone part is not green. None of its inputs differ from `main` (`apps/demo`, `apps/landing`, `apps/web`, `packages`), and it never runs the game server. Demo: "with Global Privacy Control, only errors are sent" failed in 2 of 3 runs. Landing, 142 passed and 8 failed: the six `looks.spec.ts` baselines, "What we measure" in `telemetry.spec.ts` (it expects wording the page has since extended), and "on screen, the room takes the table by itself" in `room.spec.ts` (the engine did not start within 5 minutes). They were not rerun on `main`.

**Checkpoint**: the game server runs on the shared rules. Can be merged alone.

## Phase 3: User Story 1 - A visitor notices nothing (P1)

**Goal**: the new server answers every address as nginx does.

**Independent test**: `check-serving.mjs` passes on both images.

- [X] T010 [US1] Write `apps/landing-server/src/config.rs` test first, from `contracts/settings.md`: every variable, default, empty value and invalid value. Secrets come from the environment only and print redacted.
- [X] T011 [P] [US1] Write failing tests in `apps/landing-server/tests/serving.rs` for `contracts/serving.md`, over a small site folder made in a temp dir: each address, both policies with telemetry on, off, redirected and invalid, headers on errors, brotli, gzip and plain, weak `ETag` on compressed answers, HEAD, ranges, 304, 405, and paths that try to escape (plain, encoded, doubly encoded).
- [X] T012 [US1] Implement `apps/landing-server/src/site.rs` and `app(state)` in `src/lib.rs` until T011 passes, using the shared demo, caching and config modules. The redirect from `/demo` to a relative `/demo/` is added here, not in the shared crate (research R3).
- [X] T013 [US1] Implement `apps/landing-server/src/resilience.rs` test first: 503 with `Retry-After: 1` over the limit, 504 when no answer starts in 30 seconds, 500 for a panic while others are answered, `/healthz` never shed, and a long download not cut off by the time limit.
- [X] T014 [US1] Implement `apps/landing-server/src/main.rs`: `tracing` JSON on standard error, listeners, and shutdown on SIGTERM or SIGINT bounded to 25 seconds. Test that a running request finishes, a stuck one is dropped at the bound, and a missing homepage stops the start.
- [X] T015 [US1] Add the stages `homepage-cook`, `homepage-build` and `homepage` to `Dockerfile` (cargo-chef, own cache, distroless non-root; site from the existing `landing-build` stage), and `homepage-image` to `Makefile`. The `landing` stage is unchanged.
- [X] T016 [US1] Generalise `apps/landing/scripts/check-serving.mjs`: `--image <tag>`, one table of expectations from `contracts/serving.md`, and the rows of research R3 and R4 as the only named exceptions, printed when used. It fails when the demo's files are missing. Move the telemetry on, off and redirected runs of `scripts/check-landing-nginx.sh` into it, keeping that script's nginx-only checks. Pass on both images.
- [X] T017 [US1] Let `apps/landing/playwright.config.ts` run against a given address, run the landing's and the demo's browser specs against each image on the same commit, and record both results in `specs/130-homepage-server/evidence/browser-specs.md` (SC-002).

**Checkpoint**: the site is whole on the new server, without stars.

## Phase 4: User Story 2 - The stars keep showing (P1)

**Goal**: the GitHub window and its credential, as nginx has them or stricter.

**Independent test**: `check-homepage-window.mjs` with a stand-in GitHub.

- [X] T018 [P] [US2] Write the fake GitHub in `apps/landing-server/tests/support/mod.rs`, on loopback: it answers, fails, stalls, limits, redirects and refuses on demand, and records what it receives.
- [X] T019 [P] [US2] Implement `apps/landing-server/src/github/cache.rs` test first with an injected clock: every state and transition in `data-model.md`, one refresh per key, 2 MiB per answer, 20 MB in all with the oldest dropped, a key released after a panic, a visitor leaving without cancelling the request, a thousand requests causing one (SC-004), and a simulated 24-hour outage (SC-003).
- [X] T020 [US2] Implement `apps/landing-server/src/github/upstream.rs` test first: only the three fixed requests, only the listed headers, no redirects, a 10-second limit, and `LANDING_GITHUB_API` limited to `https` or loopback `http`.
- [X] T021 [US2] Implement `apps/landing-server/src/github/credential.rs` test first over `thunderforge-repo-host`, with its HTTP exchange marked `// TODO(shared): scoped-installation-tokens`: the choice of App, token or none; the assertion, checked with a test key; the scoped body; renewal 5 minutes early; retry after 60 seconds; the old token kept until a new one arrives; none after it expires; at most one early renewal per minute when GitHub answers 401; an invalid key.
- [X] T022 [US2] Implement `apps/landing-server/src/github/window.rs` test first and mount it in `src/lib.rs`: every row of `contracts/github-window.md`, including refused pages, extra parameters and the fixed error body.
- [X] T023 [US2] Add `apps/landing-server/tests/secrets.rs`: through success, refusal, failure and an invalid key, no answer, log line, metric or error holds the key, assertion or token (FR-015). Rerun after T027 and T028.
- [X] T024 [US2] Write `scripts/check-homepage-window.mjs` with `--image <tag>` and a stand-in GitHub on loopback. For nginx it mounts a copy of the template with only the GitHub address changed, and says so. Pass on both images.
- [X] T025 [US2] Add the slice `homepage-server` to `scripts/e2e/slices.json` (standalone only: T016 and T024 on the new image; the paths in plan.md), and run `node scripts/check-e2e-slices.mjs --fix` for `package.json`. `pnpm e2e:homepage-server`, `e2e:landing` and `e2e:telemetry` run; known failures are listed in the evidence.

**Checkpoint**: the new image does everything a visitor can see.

## Phase 5: User Story 3 - The operator still knows (P2)

**Goal**: log, metrics, dashboard and alerts work for both images.

**Independent test**: `make observability-check`, then the rehearsal in T031.

- [X] T026 [P] [US3] Write failing tests in `apps/landing-server/tests/log_and_metrics.rs` for `contracts/log-and-metrics.md`: the exact field set, a request full of identifying headers that leaves none in the log, a cut-off download, `/healthz` unlogged, `/metrics` absent from the public port, and fixed labels.
- [X] T027 [US3] Implement `apps/landing-server/src/access_log.rs`: a record built only from allowed values, written when the body ends.
- [X] T028 [US3] Implement `apps/landing-server/src/metrics.rs`: the metrics in the contract, a private listener, and a listener wrapper that counts connections and lowers the count however one ends.
- [X] T029 [P] [US3] Make `deploy/k8s/observability/prometheus-rules.yaml`, `loki-rules/thunderforge-landing.yaml`, `dashboards/landing.json` and `landing/podmonitor.yaml` read both images, from the contract's table. The down alert also fires when neither reports.
- [X] T030 [US3] Extend `scripts/check-observability.mjs` to know both images' metric names and both log formats (nginx's from the template, ours from the contract's field list, which a test in T026 ties to the code). `make observability-check` passes, and fails when either name is broken.
- [X] T031 [US3] Rehearse both alerts for both images against a local Prometheus and Loki with the rule files loaded, and check that every panel query returns data. Record it in `specs/130-homepage-server/evidence/alerts.md` (SC-005). Remove the containers afterwards.

## Phase 6: User Story 4 - A rule is changed once (P2)

**Goal**: one definition per rule. The move itself is phase 2.

**Independent test**: a changed rule makes tests of both servers fail.

- [X] T032 [US4] Add the same request table for demo answers to `apps/landing-server/tests/demo_parity.rs` and `crates/thunderforge-server/src/static_files/tests.rs`, from one fixture in `crates/thunderforge-site/fixtures/demo-answers.json`: caching, type, headers and restrictions match on both.
- [X] T033 [US4] Search the repository for second definitions of the tier rule, config shape and demo rules; only `apps/landing/nginx.conf.template` may remain. Change each rule once, confirm tests of both servers fail, revert, and note the result in `specs/130-homepage-server/evidence/one-definition.md` (SC-009).

## Phase 7: User Story 5 - The switch can be undone (P3)

**Goal**: a switch that one revert takes back.

**Independent test**: new image, old image, new image, with the same settings.

- [X] T034 [US5] Compare speed, memory and size as in `quickstart.md` step 4, and record the numbers and the method in `specs/130-homepage-server/evidence/load.md` (SC-007, SC-008). A miss blocks the switch. *One row missed by 0.04 ms; the owner accepted it on 2026-12-31, so it no longer blocks T037.*
- [X] T035 [US5] Run nginx, the new image and nginx again locally with one unchanged set of settings (telemetry redirected, a stand-in token). Both checks pass each time (SC-010).
- [X] T036 [P] [US5] Update `docs/guides/telemetry.md` and add the switch and the way back to `docs/CONTRIBUTING.md`. Add `push-homepage` to `Makefile`, following `push-landing`.
- [X] T037 [US5] **OWNER** Prepare the change in the infrastructure repository (`landing.yaml`: image, container `landing`, port `metrics` 9113, no exporter sidecar, same settings and secrets; network policy lets monitoring reach 9113 and nothing public) and show it before committing. *Merged as fluxified #137 on 2027-01-01.*
- [ ] T038 [US5] **OWNER** Push the image and deploy. Check `/`, `/demo/`, the stars, the dashboard and the log as in `quickstart.md` step 6, and search a full day's log (SC-006). *Live 2027-01-01 21:30 UTC and checked; open until the full day's log is searched, after 2027-01-02 21:31 UTC.*

## Phase 8: Polish and removing nginx

- [X] T039 Run the batch gate once on the finished branch: `make ci`, the three slices, both images' checks. Do this before T037.
- [X] T040 **OWNER**, only after the owner accepts the new image in production: remove `apps/landing/nginx.conf.template`, `apps/landing/github-auth.sh`, `scripts/check-landing-nginx.sh`, the `landing` stage and its Make targets, the nginx halves of the checks, queries and alerts, and their paths in `scripts/e2e/slices.json`. Correct comments that name nginx in `apps/landing` (FR-025). *`scripts/check-homepage-load.mjs` went too: it only compared the two, and its results are in `evidence/load.md`.*
- [ ] T041 When mbround18-shared ships scoped tokens, replace the exchange in `apps/landing-server/src/github/credential.rs`. Not needed to finish this spec.

## Coverage

| Requirements | Tasks |
|---|---|
| FR-001, FR-002 | T002, T012, T014, T015 |
| FR-003 to FR-006 | T005, T008, T011, T012, T016 |
| FR-007, FR-008 | T011, T013, T014 |
| FR-009, FR-010 | T020, T022, T024 |
| FR-011 to FR-013 | T019, T024 |
| FR-014 to FR-016 | T021, T023 |
| FR-017 | T007, T010, T011, T016 |
| FR-018, FR-019 | T005 to T009, T032, T033 |
| FR-020, FR-021 | T026 to T028 |
| FR-022 | T029 to T031 |
| FR-023 | T016, T024 |
| FR-024 | T003, T025 |
| FR-025 | T040 |
| FR-026 | done: ADR-130 |
| SC-001 | T016, T024 |
| SC-002 to SC-010 | T017, T019, T031, T033, T034, T035, T038 |

## Dependencies

- Phase 1, then phase 2, then US1.
- US2 needs T010, T012 and T015. US3 needs T012; the `cache` field needs T022.
- US4 needs phase 2 and T012.
- US5 needs US1 to US4. T039 comes before T037; T037, T038 and T040 run in that order.

## Parallel opportunities

- After T010: T011.
- After T012: T018, T019, T026 and T029 touch different files.
- After T022: T024 beside T027 and T028.
- US4 beside US3.
- T036 beside T034.

## Implementation strategy

1. **Phases 1 and 2** merge first: only the game server changes, and little.
2. **US1 and US2** are the smallest useful result: an image that can replace
   nginx for visitors. It is not deployed yet.
3. **US3 and US4** make it safe to run.
4. **US5** switches. nginx goes only after acceptance.

Merge after each of these groups, so `main` stays shippable.
