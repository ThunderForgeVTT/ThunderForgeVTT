# Research: the homepage on our own server

What nginx does today was read from `apps/landing/nginx.conf.template`,
`apps/landing/github-auth.sh` and the two check scripts. Items marked
**measure** are settled by a check (T034), not by this document.

## R1. Server and layout

**Decision**: `apps/landing-server`, Axum and Tower, laid out like
`apps/telemetry-gateway`: settings through clap with environment fallbacks,
and `app(state)` in a library so tests drive the whole router.

**Rationale**: it is the stack and layout the project already maintains, and
it can use the game's own crates.

**Alternatives considered**: staying on nginx (rules written twice, signing in
untested shell); Caddy (a third stack, still no shared code); routes in the
game server (the homepage would go down with it, and need its database).

## R2. What is shared, and where

**Decision**: `crates/thunderforge-site` holds the demo's routes, the two
caching rules, the served telemetry config and the reading of browser
telemetry settings. Two things stay with the game server and are passed in:
the admin switch, as a function asked per request, and the "demo offered"
feature flag, as a layer around the routes. The instance id becomes optional.

**Rationale**: both depend on the game server's database. Passing them in
keeps the crate free of it.

**Alternatives considered**: adding this to `thunderforge-telemetry-policy`
(it would bring HTTP serving into a pure rules crate that others use).

## R3. Where the two demo servers differ (FR-019)

| Difference | nginx | Game server | Kept |
|---|---|---|---|
| Caching of the demo's page | says nothing | `no-cache` | `no-cache`, on both |
| Precompressed `.br` for `/demo/assets` | yes | no | yes, on both |
| `nosniff` and `Referrer-Policy` on demo answers | sent | not set by the demo routes | sent, on both |
| A hashed file's 304 answer ("you have it already") | kept for a year | says nothing | kept for a year, on both |
| `/demo` without the slash | 301 to `/demo/` | the demo's page | each keeps its own; the homepage adds its redirect itself |
| Instance id in the served config | absent | present | each keeps its own: the homepage has no instance |
| `environment` in the served config | `production` | `self-hosted` by default | each keeps its own default |
| Sample rate that is not a number | broken JSON | falls back to 1.0 | falls back to 1.0 |
| Admin switch and feature flag | none | both | game server only |

The second, third and fourth rows change what a game server sends. They are
improvements, and each gets a test. The fourth also reaches the web client's
bundle, which follows the same caching rule.

## R4. Other accepted differences from nginx

| Difference | Why it is accepted |
|---|---|
| JavaScript is typed `text/javascript`, not `application/javascript` | same meaning; the current standard name |
| The pages, and JSON and SVG outside `assets/`, go out as brotli; nginx gzips them | smaller, and made at build time; source maps, which nginx sends uncompressed, too |
| `ETag` values have another form | browsers treat them as opaque; each file is fetched once more |
| A GitHub answer that is neither good nor listed in nginx's stale rule (401, 404) no longer replaces the last good one | FR-011 wants the last good answer kept |
| A failed GitHub request without a last good answer gives a short fixed JSON body, with no text from GitHub | FR-015; the page reads only whether it succeeded |
| The last good answer expires a week after it was fetched, not a week after it was last asked for | what FR-011 says |
| The security headers are on every answer; nginx leaves some off hashed files, served configs, `engine.json` and the redirect | the serving contract asks for them everywhere; found by T016 |
| A folder's address (`/room/`) is 404, not 403 | the contract's "anything else"; nothing links to one; found by T016 |
| `/telemetry.json`, `/demo` and `/healthz` refuse methods other than GET and HEAD with 405; nginx answers them | the contract is GET and HEAD only; found by T016 |
| GitHub's `ETag`, request id and own `Cache-Control` are not passed on; nginx hides only the headers it was told to | the window contract; found by T024 |
| The visitor's `Referer`, `X-Forwarded-For` and other headers are not sent to GitHub; nginx replaces only the ones it was told to | the window contract, and better for the visitor; found by T024 |
| A redirect or a 500 from GitHub is answered with 502; nginx passes it on | the window contract; found by T024 |
| The 400 for a bad page number is `no-store`; nginx lets it be kept for five minutes | the window contract; found by T024 |
| A GitHub that does not answer gives 504 after 10 seconds; nginx waits 60 | the window contract; found by T024 |

T024 also found that nginx passed `POST`, `PUT`, `PATCH` and `DELETE` on
`/gh/*` to GitHub with our token. That is not accepted: the template now
answers them with 405, as our server does.

The serving checks hold this list. Any other difference fails them.

## R5. Files, compression and revalidation

**Decision**: tower-http's `ServeDir` with `precompressed_br`, for the hashed
folders at first and for the whole site since 2026-12-31, and `CompressionLayer` (gzip, level 6) for other compressible
answers. A small layer weakens the `ETag` of any answer compressed on the way
out.

**Rationale**: `ServeDir` 0.7.1 already handles ranges, HEAD, 304, `Vary` for
precompressed files, original types and paths that try to escape.
`CompressionLayer` leaves the `ETag` untouched, so without the extra layer
two different bodies would share a strong tag.

**Alternatives considered**: `mbr-spa` (one-hour caching where we need
`no-cache`, and an index page where we need 404); gzip copies at build time
(a larger image to speed up the few browsers without brotli; revisit only if
**measure** shows a need).

**Added after measuring** (T034, `evidence/load.md`): a memory in front of
both (`src/memory.rs`). Reading each file through the blocking pool and
compressing the homepage anew for every visitor made ours two to three times
slower than nginx. It keeps whole answers, compressed as sent, up to 20 MiB
in all and 8 MiB each, drops the one asked for longest ago, and answers a
returning visitor's tag. Only addresses that are files at start are kept, so
made-up addresses take no room; the folder in an image never changes.
Ranges, dates and weighted encodings still go to `ServeDir`.

**zstd, measured 2026-12-31 and not added**: every browser that accepts zstd
also accepts brotli, and at its highest level zstd came out 4 to 12 % larger
than our brotli copies on each of the demo's ten largest files (the engine:
5.55 MB against 5.23 MB).

## R6. The GitHub cache

**Decision**: our own small cache: a fixed set of keys (repository,
contributors, stargazers 1 to 99), one refresh at a time per key, an injected
clock. States and times are in [data-model.md](./data-model.md). One answer
may be at most 2 MiB and all of them 20 MB; the oldest is dropped first.

An expired answer is served at once while one background refresh runs. Only a
request with nothing cached waits, for at most 10 seconds.

**Rationale**: serving stale on failure and refreshing in the background is
the whole behaviour we need, and the general cache crates provide eviction
but not that. A panic during a refresh must release the key, so the refresh
runs in its own task with a guard.

**Alternatives considered**: `moka` (no stale-on-error); Redis (a second
service for 101 answers); caching on disk (losing it on restart is accepted
in the spec).

## R7. Signing in to GitHub

**Decision**: `thunderforge-repo-host` for signing, parsing and redaction,
plus a small local exchange over HTTP, marked
`// TODO(shared): scoped-installation-tokens`. A proposal goes to
mbround18-shared.

**Rationale**: the shared `mbr-github-app` (v0.6.7) was preferred and read
first. It does not fit yet:

- it posts an empty body, so a token cannot be limited to one repository and
  chosen permissions, which FR-014 requires;
- it finds installations by organisation or user, not by repository;
- it takes a numeric app id, and our setting holds a client id.

`thunderforge-repo-host` accepts a client id and leaves the request body to
the caller.

A background task renews the token 5 minutes before its stated expiry and
retries every 60 seconds after a failure. The old token stays in use until a
new one is in hand. If GitHub answers 401, one early renewal is asked for, at
most once a minute.

**Alternatives considered**: keeping the shell script beside the new server
(untested, and needs a shell in the image).

## R8. Requests to GitHub

**Decision**: reqwest with rustls, redirects off, a 10-second limit, and URLs
built only from the fixed keys. The API address can be changed for tests, to
`https` or to loopback `http` only.

**Rationale**: following a redirect could carry the token elsewhere. reqwest
looks the name up for each new connection; idle connections close after 60
seconds, so an address change is noticed, which nginx needed a `resolver` for.

## R9. Limits and failures

**Decision**: a Tower stack around the public routes: contained panics (500),
load shedding (503 with `Retry-After: 1`), at most 512 requests in flight and
30 seconds until an answer starts. The health check is outside it. Only GET
and HEAD are accepted.

**Rationale**: the limits cover the time to the start of an answer, not the
download, so a slow phone fetching the engine is not cut off. The workspace's
release profile already unwinds on panic (ADR-128).

**Alternatives considered**: reusing `thunderforge_server::resilience` (part
of the game server crate, which the homepage must not depend on).

## R10. Shutdown

**Decision**: Axum's graceful shutdown with a 25-second bound, inside
Kubernetes' default of 30.

**Alternatives considered**: `mbr-server` (its telemetry, health and TLS
features cover more than this app needs, and its health routes have other
names).

## R11. Access log

**Decision**: one JSON object per line on standard output, with nginx's field
names, written by a layer that builds a record from allowed values only. The
server's own messages go through `tracing` as JSON on standard error.

**Rationale**: keeping the names lets the dashboard's queries work on both
images. Building the record from an allow list means a new header cannot leak
into it. Both streams reach Loki, so own messages carry a `level` and no
`status`, and panels select on `status`.

## R12. Metrics

**Decision**: `mbr-metrics-text` on a second port, 9113, that is not part of
the public service. Names are in
[log-and-metrics.md](./contracts/log-and-metrics.md). Connections are counted
by wrapping the listener.

**Rationale**: the site may only reach GitHub, so it cannot push to a
collector; today's metrics are read from it as well. Port 9113 is the
exporter's port, already open to the monitoring system.

**Alternatives considered**: OpenTelemetry push (blocked by the network
policy, and that policy is worth keeping). This departs from the project's
OpenTelemetry default for that reason, and ADR-130 records it.

## R13. Monitoring during the change

**Decision**: every panel and alert query reads both sets of names (`or` for
metrics, `container=~"nginx|landing"` for logs). The "down" alert also fires
when neither image reports at all, which today's does not.

**Rationale**: after a rollback, the old names return without another change.

## R14. Image

**Decision**: cargo-chef build stages with their own cache, then distroless
with the binary, the built site and the demo, as a non-root user. The nginx
image keeps its Dockerfile stage; the new one gets its own stage and tag
prefix until the switch.

**Rationale**: the stock nginx image is 102 MB before our files, so staying
under today's size is expected. **Measure.**

## R15. Checks on both images

**Decision**: `check-serving.mjs` takes an image and runs one table of
expectations, with R3 and R4 as the only named exceptions. The window checks
use a stand-in GitHub. For nginx, whose GitHub address is fixed in the
template, the check starts the image with a copy of the template that points
at the stand-in. Both images run on the host's network for this check, so the
stand-in stays on loopback.

**Rationale**: FR-023 asks for the same checks on both. The changed address is
the only edit to the nginx template, and the check says so in its output.
