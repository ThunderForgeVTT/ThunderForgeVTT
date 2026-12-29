# Implementation Plan: The homepage on our own server

**Branch**: `130-homepage-server` | **Date**: 2026-12-29 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/130-homepage-server/spec.md`

## Summary

thunderforge.dev moves from nginx to `apps/landing-server`, a small Axum and
Tower app. The rules it shares with the game server (how the demo is served,
the shape of the served telemetry config) move into a new crate,
`crates/thunderforge-site`, that both use; the tier rule already lives in
`thunderforge-telemetry-policy`. The GitHub window, its cache and the App
token renewal become tested Rust. Visitors see no change.

One set of checks runs against the nginx image and the new one. Dashboards
and alerts read both before the switch. nginx stays buildable until the owner
accepts the new image in production.

The design leaves room for the follow-up the owner wants, a homepage that
feels more like the real ThunderForge: each feature is its own set of routes,
and rules crates such as `thunderforge-dice` can be added without a database
or the game server. None of that is built here.

Decision record: [ADR-130](../../docs/adrs/20261229-130-homepage_server.md).
Reasons for each choice: [research.md](./research.md).

## Technical Context

**Language/Version**: Rust, edition 2024, latest stable; Node for the check scripts

**Primary Dependencies**: axum 0.8, tower 0.5, tower-http 0.7, tokio,
reqwest 0.13 (rustls), clap 4, tracing: the versions already in the
workspace. New here: `mbr-metrics-text` from mbround18-shared, by git tag

**Storage**: none. Built pages are files; the GitHub cache is in memory

**Testing**: `cargo test` for both crates, with a fake GitHub on loopback and
an injected clock; Node serving checks against both images; the existing
Playwright specs of the landing and the demo

**Target Platform**: Linux x86-64 container, `gcr.io/distroless/cc-debian13:nonroot`

**Project Type**: web service (thin binary over a library)

**Performance Goals**: no slower than nginx at p50 and p95 under the same
load (SC-007)

**Constraints**: at most 64 MB of memory under that load; image no larger
than today's (222 MB as last built locally); no visitor data in logs; no
credential outside requests to GitHub; same setting and secret names

**Scale/Scope**: one site, one or two copies, three GitHub addresses, at most
101 cached answers

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I–III (server authority, engine, persisted data)**: not touched. No world
  state, engine code or stored data changes.
- **IV. ADR before divergent implementation**: ADR-130 is written and indexed
  with this plan, before any code. **Pass.**
- **V. Verify before done**: every requirement maps to a check in
  [quickstart.md](./quickstart.md). The switch waits for the checks to pass on
  both images. **Pass.**
- **VI. Every feature is proven by its own slice**: new slice
  `homepage-server`, run as `pnpm e2e:homepage-server`.
  - Own specs: the serving checks and the window checks. They need no game
    server, so the standalone half is the whole proof
    (`e2e:homepage-server:standalone`).
  - Neighbours: `landing` (its browser specs, run against the new server) and
    `telemetry` (served config and restrictions). The game server's demo
    routes are covered by the `static_files` unit tests and `telemetry`'s
    integration half.
  - Cross-cutting: no. `pnpm e2e:which --diff` confirms it for each phase.
  - **Pass.**
- **VII. Telemetry**: on by default, anonymous, redirectable, off with
  `TELEMETRY=false`, all through the shared tier rule; tested off, default,
  redirected and invalid. The server sends nothing itself. Its metrics are
  only read from inside the cluster, and its log names no visitor.
  `docs/guides/telemetry.md` is updated where it names nginx. **Pass.**
- **VIII. Assistant and app parity**: does not apply. Nothing here is an
  action a player or an assistant can take.

**After design**: checked again against the contracts; no change. **Pass.**

## Project Structure

### Documentation (this feature)

```text
specs/130-homepage-server/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── serving.md
│   ├── github-window.md
│   ├── settings.md
│   └── log-and-metrics.md
├── checklists/requirements.md
└── tasks.md                    # from /speckit-tasks, not part of this step
```

### Source Code (repository root)

```text
crates/thunderforge-site/       # NEW, shared by both servers
└── src/
    ├── lib.rs
    ├── demo.rs                 # demo routes, moved from static_files/mod.rs
    ├── caching.rs              # kept_forever, asked_every_time
    ├── served_config.rs        # config shape and connect-src, moved
    └── browser_telemetry.rs    # reading switch, endpoint and sample rate

apps/landing-server/            # NEW
├── src/
│   ├── main.rs                 # settings, logging, listen, shut down
│   ├── lib.rs                  # app(state): the whole router, for tests
│   ├── config.rs
│   ├── site.rs                 # homepage routes and headers
│   ├── github/                 # window.rs, cache.rs, credential.rs, upstream.rs
│   ├── access_log.rs
│   ├── metrics.rs              # private listener, connection counting
│   └── resilience.rs           # time limit, load shedding, contained panics
└── tests/                      # against a fake GitHub on loopback

apps/landing/
├── nginx.conf.template         # kept until accepted (FR-025)
├── github-auth.sh              # same
└── scripts/check-serving.mjs   # runs against either image

crates/thunderforge-server/src/static_files/   # uses thunderforge-site
crates/thunderforge-server/src/telemetry/      # same; keeps the admin switch
apps/thunderforge/src/telemetry/settings.rs    # same

Dockerfile                      # new build and final stages; nginx stage stays
Makefile, scripts/ci.sh, Cargo.toml
scripts/check-homepage-window.mjs              # NEW, with a stand-in GitHub
scripts/check-observability.mjs
scripts/e2e/slices.json, package.json
deploy/k8s/observability/       # dashboard, both alerts, pod monitor
docs/adrs/20261229-130-homepage_server.md
```

**Structure Decision**: an app and a library crate, as the repository already
splits them. `apps/landing-server` follows `apps/telemetry-gateway`. Rules
both servers follow go in `crates/thunderforge-site`, because no app may
import another and the homepage must not pull in the game server.

**Slice**: `scripts/e2e/slices.json` gains `homepage-server`, with a
`standalone` command, no integration half, and paths for
`apps/landing-server/**`, `crates/thunderforge-site/**` and the check scripts.
`crates/thunderforge-site/**` is added to `telemetry` with phase 1, as the
crate lands, so that slice proves the move. The root
`package.json` scripts come from `node scripts/check-e2e-slices.mjs --fix`.

## Phases

Each phase can be merged alone and leaves `main` shippable.

1. **Shared crate.** Create `thunderforge-site` and move the game server onto
   it. Its behaviour changes only where the kept rule differs from its own, listed
   in [research R3](./research.md#r3-where-the-two-demo-servers-differ-fr-019).
2. **The app.** Serving, GitHub window, token renewal, log, metrics and
   limits, with their tests. CI gains a `cargo test` step for the two crates:
   it runs no Rust tests today, only clippy. An app that only answers its
   health check comes with phase 1, so the build and CI wiring land once.
3. **Image and checks.** Add the image stage. Generalise the serving checks,
   run them on both images, and compare speed, memory and size.
4. **Monitoring for both.** Dashboard, alerts, pod monitor and
   `check-observability.mjs` accept either image. Rehearse both alerts.
5. **Switch.** Needs the owner's go-ahead, and a change in the owner's
   infrastructure repository: new image, no exporter sidecar, new metrics
   port. Going back is reverting that one change.
6. **Remove nginx.** Only after the owner accepts the new image in production.

## Risks

| Risk | What limits it |
|------|----------------|
| Our cache has a bug nginx's did not | Clock-driven tests for every state in [data-model.md](./data-model.md); a stand-in GitHub that fails on demand |
| A leaked token can write to the repository | Fixed outgoing requests, no redirects followed, redacted types, a test that searches every output for the token |
| The switch silences an alert | Both images are supported first; both alerts are rehearsed |
| Moving code changes the game server | Its existing tests run unchanged before and after the move |
| Compressing the engine for browsers without brotli costs processor time | Same as today; measured in T034 |

## Complexity Tracking

No violations.
