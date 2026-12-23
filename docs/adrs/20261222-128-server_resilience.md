# ADR-128: Server Resilience — Unwind, Contain, Supervise, Budget

**Date:** 2026-12-22
**Status:** Proposed (spec 127; the owner accepts it when the spec lands)
**Participants:** ThunderForgeVTT Team
**Related:** spec 127 (server resilience; research R1–R9, contracts/refusals.md,
contracts/budgets.md, contracts/probes.md, contracts/telemetry.md), spec 109
(sqlx, the pool and the event delivery loop), spec 123 (the Discord companion)

---

## Problem Statement

A resilience audit of the server found 18 ways one request, one socket or
one database hiccup could end or wedge the whole instance for every table
on it. The release profile aborted on any panic, so one `expect` on a
request path ended the process; the GraphQL endpoints had no depth,
complexity or alias limits, so one query could cost unbounded CPU; request
bodies and socket messages had no caps below the 50 MiB upload limit;
image decodes and Argon2 ran on the async workers; background loops died
silently on a panic and nothing noticed; and the liveness probe answered
200 whatever was dead behind it.

## Decision

1. **The server unwinds.** `[profile.release] panic = "unwind"`, kept so by
   `scripts/check-panic-profile.mjs` in `verify`. The wasm engine still
   aborts (its target's default). A `release-probe` profile (release
   without LTO) is what `pnpm resilience:probe` builds and attacks.
2. **Contain per surface.** A panic is caught where it happens: the HTTP
   request (`CatchPanicLayer`), the GraphQL operation, the socket (closed
   1011 alone), the MCP call, the loop pass and the blocking task. Each
   is logged once with its surface and counted
   (`thunderforge.panics{surface}`); nothing else is touched. Locks
   recover from poisoning instead of propagating it.
3. **Supervise background loops into liveness.** Every long-running loop is
   registered by a fixed `LoopName`, restarted with backoff when it ends
   or panics, and beats a heartbeat. `/api/healthz` answers 503 naming the
   loops that stopped beating; `/api/readyz` asks the database.
4. **Budgets per endpoint, before execution.** Depth, complexity, fields,
   aliases, literal nesting and subscriptions per socket, with one set for
   signed-in callers and a tighter one for the anonymous endpoint, in
   `config/graphql-budgets.json`, shared by the server and the contract
   check so a web operation over budget fails CI, not a player. The
   literal-nesting scan runs on the raw text before the parser recurses.
5. **Caps at the layer, by route class.** Ordinary routes: 1 MiB, 30 s.
   Uploads: 50 MiB, 300 s. Sockets and MCP: 1 MiB per message. One
   shared in-flight limit sheds overload with 503 and `Retry-After`
   instead of queueing. Probes sit outside every limit.
6. **CPU-heavy work off the workers.** Image decodes and Argon2 run on
   blocking threads behind semaphores (`resilience::blocking`).
7. **The database is a dependency that can be away.** Session budgets
   (`statement_timeout`, `lock_timeout`,
   `idle_in_transaction_session_timeout`) on every connection, raised
   only inside named long jobs; pool exhaustion and an unreachable
   database are a 503 `db_unavailable`, never a panic; the startup
   waits for the database with backoff, and shutdown closes sockets with
   1012 and exits within 20 s.
8. **Every refusal has a fixed reason and shape** (contracts/refusals.md)
   and is counted by that reason alone.

## Consequences

- One bad request costs that request. The instance, its sockets and its
  loops carry on, and the counts say how often it happened.
- Unwinding costs a little binary size and none of the hot path.
- A new background loop needs a `LoopName`; a new GraphQL operation in
  the web app must fit the budgets or raise them with a measurement.
- Follow-up outside this repository: the Kubernetes probe timings for
  `/api/healthz` and `/api/readyz`, and a health port for the Discord
  companion, in the deployment configuration (spec 127 quickstart).
