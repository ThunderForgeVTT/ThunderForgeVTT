# Feature Specification: Server Resilience: One Bad Request Never Takes the Server Down

**Feature Branch**: `127-server-resilience`

**Created**: 2026-12-22

**Status**: Draft

**Input**: Project owner, 2026-12-22: "hammer down on making it more robust
so it can handle crashes gracefully." The instance is a development
instance (vtt-dev), so this is about robustness, not an emergency deploy.
Source material: a resilience audit of the server (18 findings, by
severity: kill, wedge, degraded), summarised in Context below.

## Clarifications

### Session 2026-12-22

Decided by the project owner (recorded as decisions, not open questions):

- **Panics unwind in the server.** Server binaries unwind on panic; abort
  stays only for the browser engine (wasm). A CI check proves the server's
  release build unwinds.
- **Readiness stays cheap; background health is a supervisor's job.**
  Readiness means "the database answers". Each background loop's panic is
  contained to one pass; a loop that ends is restarted with backoff and
  logged once; each loop keeps a heartbeat. Liveness fails only when a loop
  stays dead or stalled past a threshold, so the orchestrator restarts the
  instance, and never on a transient blip: with one replica, a failing
  readiness check is a full outage.
- **Startup waits for the database.** The server retries the database with
  backoff for about 60 seconds before exiting non-zero.
- **Shutdown is bounded.** Stop accepting, close live sockets with the
  "service restart" close code (1012) so clients reconnect, stop the
  background loops, exit within about 20 seconds.
- **GraphQL has budgets.** Depth, complexity, and alias and field-count
  limits. The anonymous endpoint gets tighter budgets than the signed-in
  one. Ordinary request bodies are capped at about 1 MB; multipart uploads
  keep 50 MB.
- **Recursion on caller-controlled input is capped** before it can
  overflow the stack: dice (being fixed separately on branch
  `fix-dice-limits`, referenced here, not respecified), markdown, PDF
  object nesting, and any other recursive walk found while planning. Each
  cap is proven by a regression test with pathological input.
- **Every refusal is a clear error, never a panic.** Panics are logged
  through the tracing pipeline (and so OpenTelemetry) and counted, under
  Constitution VII: counts only, with fixed reasons.

## Context

Decision record: [ADR-128](../../docs/adrs/20261222-128-server_resilience.md).

### What the audit found

Findings are grouped by what they do to a running instance. File references
are to `main` at 709eac75.

- **Kill** (the process ends):
  1. The release profile sets `panic = 'abort'` (`Cargo.toml:121`), and
     the image builds the server with that profile whenever
     `BUILD_PROFILE=release` (`Dockerfile:48,319`; `Makefile:240` picks
     release under CI); the Discord companion is always built release
     (`Dockerfile:408`). Any panic anywhere
     ends the process. Tests that prove containment, such as
     `a_panicking_poll_does_not_stop_delivery`
     (`crates/thunderforge-pg/src/delivery.rs:416`), run with unwinding
     and so prove behaviour the shipped binary does not have.
  2. Nothing catches a panic in a request (HTTP, GraphQL, WebSocket, MCP),
     and there is no panic hook (`apps/thunderforge/src/main.rs`, the layer
     stack at lines 822-876).
  3. 33 `.expect(..)` calls on database acquisition and queries sit on
     sign-in paths reachable without an account (`auth/sessions.rs:445,454`;
     `auth/oauth.rs:18,25,85,583,588,652,657`;
     `two_factor/verification.rs:92,102,173,181`;
     `two_factor/enrolment.rs:84,105,151,158,220`;
     `admin_setup.rs:109,127,501,692,720,757`;
     `admin_bootstrap.rs:354,359`; `two_factor/requirement.rs:256,307`;
     `two_factor/recovery.rs:504,512`; `two_factor/policy.rs:25,79`;
     `oauth_store.rs:110`). An exhausted pool turns each into a panic.
  4. GraphQL has no depth, complexity or alias limits (async-graphql's
     only default is a recursive-depth check of 32 on selections); the
     anonymous `/graphql/public` route serves the full schema
     (`main.rs:604-621`, `110-127`). Planning found it worse than the
     audit said: the `DefaultBodyLimit::max(50 MB)` on `/graphql`
     (`main.rs:736`) limits nothing, because the GraphQL extractor reads
     the body stream itself, so **request bodies on both GraphQL routes
     are unbounded**, and multipart parts have no size limit either
     (research.md R2). GraphQL argument literals (`[[[[...]]]]`) are
     parsed by unbounded recursion before any limit runs (R1).
  5. Images are decoded with the decoder's default limits, synchronously on
     the async workers (`storage/transcode.rs:48` and its callers): a small
     file that decodes to a huge image can exhaust the instance's 2 GiB,
     and a seconds-long decode blocks a worker.
  6. PDF object nesting: verified. The PDF parser recurses through nested
     arrays and dictionaries without a depth limit, and parses the whole
     file before our byte and page checks run
     (`crates/thunderforge-pdf/src/lib.rs:103-110`); it runs on a blocking
     thread with the default stack (`sheet_import/apply.rs:212-216`,
     `dndbeyond/worker.rs:206`). Our own `form.rs:163` `text_of` follows
     references without a depth bound or visited set, so a
     self-referencing array loops forever, and `content.rs:40`
     `operand_of` recurses unbounded (R3).
  7. Markdown nesting: refuted for the stack, found for CPU. The markdown
     library caps list nesting at 100 and renders iteratively, and our
     walks over its tree iterate (`markdown/mod.rs:29-46`;
     `graphql/lore_assistant_text.rs:130-160`); block-quote nesting is
     unbounded but iterative, costing quadratic CPU on a large input (R4).
     Dice expressions recurse without a bound on `main`
     (`thunderforge-dice/src/parser.rs:254`, `eval.rs:142`); the fix is
     on branch `fix-dice-limits` (R7).
- **Wedge** (the process lives but stops serving something):
  8. No request timeout, concurrency limit or load shedding is installed,
     though `AGENTS.md` describes load-shedding middleware.
  9. Database sessions have no statement, idle-in-transaction or lock
     timeouts (`db/mod.rs:24-28`): a stuck query holds a pool slot and a
     thread indefinitely.
  10. Two registries `.expect` on a poisoned lock (`play_field.rs:107,132,
      146,175,187`; `peer_signaling/registry.rs:116,136,151,168,189,203,
      209`): once panics unwind, one panic would disable play-field claims
      or peer signalling until restart.
  11. Background loops are unsupervised (`background.rs:23`
      `spawn_periodic`, used by 8 schedules; the presence sweep at
      `main.rs:500`; `discord/requests.rs:336`; `dndbeyond/worker.rs:38`):
      one that ends is gone for the life of the process, silently.
  12. Password hashing and verification (Argon2) run on the async workers
      (`auth/sessions.rs:472`; `account_creation.rs:36`, and the other
      `hash_password` callers).
- **Degraded**:
  13. Probes are shallow (`main.rs:146-157`): liveness always answers OK.
  14. Backplane delivery errors are counted but never logged
      (`crates/thunderforge-pg/src/delivery.rs:219-232`).
  15. Shutdown has no deadline, and upgraded sockets are not drained:
      the web framework detaches an upgraded socket from the connection
      it was served on, so graceful shutdown never waits for, or closes,
      a WebSocket; they die when the runtime drops (`main.rs:870-874,
      885-909`; R5).
  16. Startup exits at once if the database is down (`migrate.rs:24-29`;
      the `expect`s at `main.rs:625,632,643`).
  17. WebSocket limits are the framework defaults (64 MiB messages) and a
      socket may open any number of subscriptions
      (`graphql/websocket.rs:30-66`).
  18. The Discord companion exits successfully when the gateway closes,
      spawns a task per interaction without bound, and has no health
      endpoint (`apps/thunderforge-discord/src/main.rs:174-189`;
      `crates/thunderforge-discord/src/relay.rs:700`).

### What is already good, and stays

Backplane delivery contains a panicking or stuck poll; the wake listener
reconnects; worker threads have an 8 MiB stack; the pool's acquire has a
timeout; PDF imports cap bytes, pages and outline; SVG dimensions are
clamped; WebSockets close after a minute idle; JSON parsing keeps its
default depth limit; SIGTERM starts a graceful shutdown; Kubernetes probes
exist; RustFS and git being unavailable is not fatal at startup. Several
rate limiters (`mcp/rate.rs`, `share_rate_limit.rs`,
`feedback/rate_limit.rs`, `play_pause/*`) already recover from a poisoned
lock, and are the pattern the two registries above should follow.

## User Scenarios & Testing *(mandatory)*

The "user" of most stories is everyone at a table: the proof of each is
that a bad input, a dead task or an exhausted resource affects only the
request that caused it, and every other person keeps playing.

### User Story 1 - A crash in one request stays in that request (Priority: P1)

A defect anywhere in request handling (a resolver, a route, a WebSocket
subscription, an assistant's tool call) makes that one request fail with a
clear server error. The process keeps running; every other request,
socket and background loop carries on. The operator sees the panic in the
logs with its location, and a count of panics by where they happened.
Shared state a panic interrupted does not disable a feature for everyone
afterwards.

**Why this priority**: today any panic ends the process for every player
on the instance. This is the single change that turns every other defect
from an outage into an error.

**Independent Test**: build the server with the release profile, send a
request that panics, and assert the response is a 500 and that a second,
ordinary request (and an open WebSocket) still succeeds; repeat for a
panic inside a WebSocket subscription and an MCP call. A CI check fails if
the server's release profile stops unwinding.

**Acceptance Scenarios**:

1. **Given** the release build is running, **When** a GraphQL request
   panics in its resolver, **Then** that request gets a server error and a
   concurrent ordinary GraphQL request succeeds.
2. **Given** a person has a live WebSocket, **When** another person's
   request panics, **Then** the first person's socket stays open and keeps
   receiving events.
3. **Given** a subscription on one socket panics, **When** it does,
   **Then** only that socket closes; the client reconnects and catches up.
4. **Given** a panic happened while a play-field or peer-signalling
   registry was locked, **When** the next person claims a play field or
   signals a peer, **Then** the call works (or is refused with a clear
   error), never a second panic.
5. **Given** any panic, **When** it is caught, **Then** a log line names
   its location and the surface (HTTP, GraphQL, WebSocket, MCP, background,
   blocking work), and the panic counter for that surface rises by one.
6. **Given** someone edits the release profile back to abort for the
   server, **When** CI runs, **Then** the profile check fails and names
   the setting.

---

### User Story 2 - Database trouble is an error, not a crash (Priority: P1)

When the database is slow, saturated or briefly unreachable, a sign-in or
any other request fails with a clear "try again" error. Nothing on the
path panics. A query that hangs, or a transaction left open, is ended by
the database after a bounded time, so its connection returns to the pool
and other requests keep being served.

**Why this priority**: the sign-in paths are reachable by anyone without
an account; today an exhausted pool turns each into a process kill.

**Independent Test**: with the pool exhausted (every connection held),
sign in, start two-factor, start an OAuth flow and load first-run setup;
each answers 503 with a clear message; release the pool and each succeeds;
the process never restarted. A query that sleeps past the statement
budget is cancelled and its slot is reused.

**Acceptance Scenarios**:

1. **Given** the pool is exhausted, **When** someone signs in, **Then**
   they get a "service busy, try again" error within the acquire timeout,
   and the server keeps running.
2. **Given** the auth module, **When** CI lints it, **Then** any new
   `expect`/`unwrap` in non-test auth code fails the lint.
3. **Given** a query runs longer than the statement budget, **When** the
   budget passes, **Then** the database cancels it, the request gets an
   error, and the connection is reusable.
4. **Given** a transaction sits idle longer than the idle-in-transaction
   budget, **When** that passes, **Then** the session is ended and its
   locks released.
5. **Given** a statement waits on a lock longer than the lock budget,
   **When** that passes, **Then** it fails with a clear error instead of
   queueing forever.
6. **Given** migrations and long maintenance jobs, **When** they run,
   **Then** they use their own, longer budgets and are not cut short by
   the request budgets.

---

### User Story 3 - Oversized and expensive requests are refused cleanly (Priority: P1)

A request that is too deep, too expensive, uses too many aliases or
fields, or is too large is refused before it runs, with an error that
says which budget it exceeded. Anonymous callers of the public endpoint
get tighter budgets than signed-in people. A WebSocket message or a
socket's number of subscriptions past its budget is refused without
affecting other sockets. Every query the web app and the assistant tools
actually send fits comfortably inside the budgets.

**Why this priority**: the anonymous endpoint today accepts arbitrarily
expensive queries and 50 MB bodies from anyone; combined with US1 and US2
this is the cheapest way to take the instance down.

**Independent Test**: send to `/graphql/public` an over-deep query, an
alias bomb, an over-complex query and a 2 MB JSON body; each is refused
with a named budget; a 40 MB multipart upload to `/graphql` by a signed-in
person still succeeds; every operation document the web client ships
passes the signed-in budgets; and a normal request served in parallel is
unaffected throughout.

**Acceptance Scenarios**:

1. **Given** an anonymous caller, **When** they send a query deeper, more
   complex or with more aliases/fields than the public budget, **Then** it
   is refused before execution with an error naming the budget.
2. **Given** a signed-in person, **When** they run any operation the web
   app or an assistant tool sends, **Then** it is within budget.
3. **Given** a non-multipart request body over about 1 MB, **When** it
   arrives, **Then** it is refused with 413 and nothing is parsed.
4. **Given** a multipart upload up to 50 MB, **When** a signed-in person
   sends it, **Then** it is accepted as today.
5. **Given** a WebSocket, **When** a single message exceeds the message
   budget or the socket asks for more subscriptions than its budget,
   **Then** that message or subscription is refused, and other sockets are
   unaffected.

---

### User Story 4 - Pathological content is refused, not followed into the stack (Priority: P1)

Content a person can supply (a markdown note, a lore page an assistant
writes, an uploaded PDF sheet, an image, a dice expression, any JSON walked
recursively) cannot exhaust the stack or the instance's memory. Content
past a nesting or size budget is refused with a clear error (or, for
display, rendered safely flattened); an image whose decoded size exceeds
the budget is refused before it is decoded.

**Why this priority**: a single crafted file is enough to kill or starve
the process, and these inputs are reachable by any player.

**Independent Test**: for each recursive walk, feed a pathological input
(thousands of nested quotes/lists/brackets; a PDF with deeply nested
arrays; an image header claiming 100 000 x 100 000 pixels; a deeply nested
dice expression via the `fix-dice-limits` work); each is refused or
rendered safely, in bounded time and memory, and the server serves the
next request.

**Acceptance Scenarios**:

1. **Given** a markdown document nested past the budget, **When** it is
   rendered or processed, **Then** the result is a refusal or a safely
   flattened rendering in bounded time, never a stack overflow.
2. **Given** a PDF whose objects nest past the budget, or whose form
   values reference themselves, **When** it is imported as a sheet,
   **Then** the import is refused with a clear reason in bounded time.
3. **Given** an image whose declared or decoded size exceeds the budget,
   **When** it is uploaded or imported, **Then** it is refused before the
   memory is allocated.
4. **Given** every other recursive walk over caller-controlled input
   found while planning, **When** it receives input past its budget,
   **Then** it refuses it, proven by a regression test.
5. **Given** a GraphQL request whose argument literal nests thousands of
   lists or objects deep, **When** it arrives at either endpoint,
   **Then** it is refused before parsing, and the server serves the next
   request.

---

### User Story 5 - Slow work cannot starve everyone else (Priority: P2)

No single request can hold the server's attention indefinitely, and a
burst of work cannot queue without bound. Requests that run past their
time budget end with a timeout error. When the server is saturated it
refuses new work quickly with "busy, retry" rather than letting latency
climb for everyone. CPU-heavy work (image decoding, password hashing) runs
off the threads that serve requests, behind a limit, so a few heavy
requests cannot stall every page load and socket.

**Why this priority**: these wedge rather than kill, and US1-US4 remove
the worst triggers first; but a wedged instance looks the same as a dead
one to the table.

**Independent Test**: hold N slow requests open past the concurrency
limit; the next request gets 503 with Retry-After at once; the health
probes still answer; a request that exceeds its time budget gets a
timeout; while ten large image decodes and twenty sign-ins run, an
ordinary GraphQL query still answers within its usual time.

**Acceptance Scenarios**:

1. **Given** the server is at its concurrency limit, **When** another
   request arrives, **Then** it is refused immediately with 503 and a
   retry hint, and the probes and open WebSockets are unaffected.
2. **Given** an ordinary request runs past its time budget, **When** the
   budget passes, **Then** it ends with a timeout error; uploads, imports
   and long-lived connections have their own named budgets.
3. **Given** many image decodes or password checks at once, **When** they
   run, **Then** they run off the request threads, at most a bounded
   number at a time, and ordinary requests stay responsive.

---

### User Story 6 - Background work heals itself, and the orchestrator knows when it can't (Priority: P2)

Every long-running background loop (mail, feedback, standing, lore sync,
session cleanup, generation and import sweeps, assistant endings, the
presence sweep, the Discord adjudicator, the D&D Beyond worker, backplane
delivery) survives a panic in one pass, is restarted with backoff if it
ends, and reports a heartbeat. The operator sees one log line when a loop
fails and when it recovers, not one per retry. Liveness fails only when a
loop has stayed dead or stalled past its threshold, so the orchestrator
restarts an instance that cannot heal itself and never one that is just
having a blip. Backplane delivery errors are logged, rate-limited, not
only counted.

**Why this priority**: an unsupervised loop that dies takes a feature
(mail, imports, presence) away silently for the life of the process.

**Independent Test**: make a loop's pass panic; the next pass runs. Make
a loop's task end; it is restarted with backoff and logged once. Stall a
loop past its threshold; liveness fails; un-stall it; liveness recovers.
Make the database refuse briefly; readiness fails only while it refuses
and liveness never does.

**Acceptance Scenarios**:

1. **Given** a background loop's pass panics, **When** it does, **Then**
   the panic is logged and counted and the next pass runs on schedule.
2. **Given** a loop's task ends, **When** the supervisor sees it, **Then**
   it restarts it with increasing delay and logs the failure once and the
   recovery once.
3. **Given** a loop has not completed a pass within its threshold,
   **When** liveness is checked, **Then** it fails and names the loop;
   **Given** a transient database error, **Then** liveness still passes.
4. **Given** backplane delivery errors, **When** they occur, **Then**
   they are logged with their message at a bounded rate as well as
   counted.

---

### User Story 7 - Starting and stopping are graceful (Priority: P3)

An instance started while its database is still coming up waits for it
for about a minute, logging that it is waiting, instead of exiting at
once and crash-looping. An instance asked to stop stops accepting new
connections, tells every open WebSocket to reconnect (close code 1012),
lets in-flight requests finish, stops its loops and exits within about 20
seconds, whatever its clients are doing.

**Why this priority**: both matter on every deploy and restart, but
neither loses data today; they cost minutes, not the table.

**Independent Test**: start the server with the database down, bring the
database up 20 seconds later: the server serves. Leave it down for 90
seconds: the server exits non-zero with a clear message. With ten open
WebSockets and a slow request in flight, send SIGTERM: each socket
receives close code 1012, the slow request completes or is cut at the
deadline, and the process exits within 20 seconds.

**Acceptance Scenarios**:

1. **Given** the database is unreachable at start, **When** it becomes
   reachable within the window, **Then** the server migrates and serves.
2. **Given** the database stays unreachable past the window, **When** the
   window ends, **Then** the server exits non-zero naming the cause.
3. **Given** open WebSockets, **When** shutdown starts, **Then** each
   receives close code 1012 and the web client reconnects to the next
   instance and catches up.
4. **Given** shutdown has started, **When** about 20 seconds pass,
   **Then** the process has exited even if clients have not hung up.

---

### User Story 8 - The Discord companion fails loudly and boundedly (Priority: P3)

The Discord companion (spec 123) exits with a failure status when the
gateway closes for good, so its orchestrator restarts it; handles
interactions with a bounded number at a time; and answers a health check
its orchestrator can probe.

**Why this priority**: the companion is a separate, newer process; its
failure does not take the table down, but today it can silently stop.

**Independent Test**: close the gateway in the companion's test double:
the process exits non-zero. Flood it with interactions: at most the bound
run at once, the rest wait or are refused with a reply. Probe its health
endpoint while healthy and after the gateway is lost.

**Acceptance Scenarios**:

1. **Given** the gateway closes, **When** the relay ends, **Then** the
   companion exits with a failure status.
2. **Given** more interactions than the bound arrive at once, **When**
   they do, **Then** at most the bound run concurrently and none is lost
   silently.
3. **Given** the companion, **When** its health endpoint is probed,
   **Then** it reports whether the gateway and database are connected.

---

### Edge Cases

- A panic inside the panic catcher's own logging, or a panic while
  formatting the panic message: the hook must not panic again (it falls
  back to a fixed message).
- A panic message that contains what a person typed: logged in full only
  to the operator's own pipeline; anything bound for the project's
  collector goes through the existing redaction (Constitution VII).
- Probes under load shedding: `/api/healthz` and `/api/readyz` are never
  shed or timed out by the request budgets.
- WebSocket upgrades and streaming responses (resumable downloads, MCP
  streams) are not cut by the ordinary request timeout.
- A slow but legitimate upload of 50 MB over a slow link: the upload
  budget, not the ordinary one, applies.
- Introspection on the signed-in endpoint must stay within budget (the
  web app's codegen and tools rely on it); anonymous callers have no
  guarantee of introspection.
- An assistant's (MCP) tool call goes through the same GraphQL budgets as
  a person's, since it executes the same schema.
- A poisoned lock that guards a rate limiter keeps today's behaviour
  (fail closed, then recover).
- A background loop that panics on every pass: restarted with backoff
  capped at a maximum delay, logged once, and liveness eventually fails
  for it so the orchestrator intervenes.
- The database restarting under a running server: readiness fails while it
  is down, liveness stays up, requests get 503s, and everything resumes
  without a restart.
- Shutdown arriving during startup's database wait: the wait ends and the
  process exits promptly.
- A request already past the database budgets when shutdown starts: cut
  at the shutdown deadline.

## Requirements *(mandatory)*

### Functional Requirements

**Panics (US1)**

- **FR-001**: The server binaries' release build MUST unwind on panic;
  only the browser engine build MAY abort. A CI check MUST fail if the
  server's release profile is set to abort.
- **FR-002**: A panic while handling any HTTP request, GraphQL operation,
  WebSocket connection or assistant (MCP) call MUST end only that request
  or connection, with a generic server error to the caller that reveals
  no internals.
- **FR-003**: Every panic MUST be logged through the tracing pipeline with
  its location and surface, and counted by a counter labelled with a
  fixed surface (`http`, `graphql`, `websocket`, `mcp`, `background`,
  `blocking`, `other`). Nothing a person supplied may be a label.
- **FR-004**: Shared in-process state guarded by a lock MUST NOT turn one
  panic into a permanent failure: the play-field and peer-signalling
  registries MUST recover from a poisoned lock (as the rate limiters
  already do).
- **FR-005**: A test MUST run the server built with the release profile,
  trigger a panic through a test-only route compiled in only for that test
  build, and assert that a following request and an open WebSocket are
  served.

**Database (US2)**

- **FR-006**: No request path MUST panic on a failed database acquire or
  query; such failures MUST become a clear error (503 "busy, try again"
  for an unavailable pool, 500 otherwise).
- **FR-007**: The auth module's non-test code MUST be linted against
  `expect`/`unwrap`, so a new one fails CI.
- **FR-008**: Request-serving database sessions MUST carry a statement
  timeout, an idle-in-transaction timeout and a lock timeout. Migrations
  and named maintenance jobs MUST be able to use longer budgets.

**Request budgets (US3)**

- **FR-009**: GraphQL operations MUST be checked, before execution,
  against a depth limit, a complexity limit and an alias/field-count
  limit, and refused with an error naming the exceeded budget.
- **FR-010**: `/graphql/public` MUST use budgets tighter than `/graphql`.
- **FR-011**: Every operation document the web client ships, and every
  operation the assistant (MCP) tools execute, MUST fit within the
  signed-in budgets, proven by a test over those documents.
- **FR-012**: Every request body MUST be capped while it is read, on
  every route: non-multipart bodies at about 1 MB, multipart uploads at
  50 MB in total and per part. The cap MUST hold for routes whose
  extractor reads the body itself (the GraphQL routes today).
- **FR-013**: A WebSocket MUST have a message-size budget and a per-socket
  cap on concurrent subscriptions; exceeding either refuses that message
  or subscription without affecting others.

**Content budgets (US4)**

- **FR-014**: Markdown processing MUST bound input size and block-quote
  nesting so pathological input completes in bounded time.
- **FR-015**: PDF parsing and every walk over PDF objects MUST bound
  nesting depth, and reference-following walks MUST also stop on a
  cycle.
- **FR-016**: Image decoding MUST apply explicit size and allocation
  limits suited to the instance's memory, and refuse an image before
  allocating past them.
- **FR-017**: Every other recursive walk over caller-controlled input
  found while planning MUST bound its depth, including GraphQL argument
  literal nesting, which must be refused before the query parser
  recurses into it. Dice expressions are bounded
  by the `fix-dice-limits` work, which this spec references and does not
  duplicate.
- **FR-018**: Each bound in FR-014 to FR-017 MUST be proven by a
  regression test with pathological input that completes in bounded time
  without crashing the test process.

**Load (US5)**

- **FR-019**: Ordinary requests MUST have a time budget; uploads, imports,
  WebSocket upgrades and streaming responses MUST have named budgets or be
  exempt, and each exemption MUST be named in the plan.
- **FR-020**: The server MUST cap concurrent in-flight requests and
  refuse excess immediately with 503 and a retry hint (load shedding),
  never queue it. Health probes MUST be exempt.
- **FR-021**: Image decoding and password hashing/verification MUST run
  off the request-serving threads, with a bound on how many run at once.
- **FR-022**: `AGENTS.md` MUST describe the load shedding that is actually
  installed.

**Background work (US6)**

- **FR-023**: Every long-running background loop MUST run under a
  supervisor that contains a panic to one pass, restarts an ended loop
  with capped exponential backoff, logs failure and recovery once each,
  and records a heartbeat per completed pass.
- **FR-024**: Liveness MUST fail when, and only when, a supervised loop has
  been dead or without a heartbeat past its threshold; readiness MUST
  remain "the database answers".
- **FR-025**: Backplane delivery errors MUST be logged with their message,
  at a bounded rate, as well as counted.

**Lifecycle (US7)**

- **FR-026**: At startup the server MUST retry reaching the database with
  backoff for about 60 seconds, logging that it is waiting, before
  exiting non-zero with the cause.
- **FR-027**: On shutdown the server MUST stop accepting connections,
  close every open WebSocket with close code 1012, stop the supervised
  loops, and exit within about 20 seconds.

**Discord companion (US8)**

- **FR-028**: The companion MUST exit with a failure status when the
  gateway closes other than by a requested stop.
- **FR-029**: The companion MUST bound concurrent interaction handling.
- **FR-030**: The companion MUST expose a health endpoint reporting
  gateway and database connectivity.

**Telemetry and disclosure**

- **FR-031**: New counters (panics by surface; refusals by fixed reason,
  such as `depth`, `complexity`, `aliases`, `body_size`, `ws_message`,
  `subscriptions`, `load_shed`, `timeout`, `nesting`, `image_limits`;
  loop restarts by loop name from a fixed list) MUST be added to the
  telemetry policy's allow-list and to the disclosure in
  `docs/guides/telemetry.md`.

### Key Entities

- **Budget**: a named limit (GraphQL depth, complexity, aliases; body
  size; WebSocket message size and subscriptions; request time; database
  statement, idle-in-transaction and lock time; nesting depth; image
  dimensions and allocation; concurrency). Each has a value per surface
  and a fixed refusal reason.
- **Supervised loop**: a named background loop with a period, a
  liveness threshold, a restart policy and a heartbeat.
- **Refusal**: the clear error a caller receives when a budget is
  exceeded, carrying the budget's name and never internals.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of the panic, pool-exhaustion, oversized-request and
  pathological-content tests end with the server still serving a
  following ordinary request; the panic cases and the oversized-request
  cases are also run against a build with the release panic strategy.
- **SC-002**: Zero `expect`/`unwrap` on database results remain in
  non-test auth code, and the lint keeps it at zero.
- **SC-003**: Every operation the web app and assistant tools send passes
  the signed-in budgets (0 false refusals), and each hostile case named in
  US3 and US4 is refused.
- **SC-004**: With the server saturated, an excess request is refused in
  under 100 ms, and the health probes answer in under 1 s.
- **SC-005**: An ordinary query's response time stays within 2x its idle
  time while ten maximum-size image decodes and twenty sign-ins run.
- **SC-006**: A background loop whose task ends is running again within
  its first backoff step, and a stalled loop fails liveness within its
  threshold plus one probe period.
- **SC-007**: A server started with the database down for 20 seconds
  serves without a restart; shutdown completes in under 20 seconds with
  every WebSocket closed with code 1012.
- **SC-008**: The disclosure lists every new counter, and no counter
  carries a label outside its fixed list.

## Assumptions

- vtt-dev runs one replica with a 2 GiB memory limit; budgets are sized for
  that and overridable by environment variable where an operator could
  reasonably need to.
- Kubernetes probe timings (period, failure threshold, termination grace
  period) live in the `fluxified` repository; this spec states what the
  probes mean, and any change there is a separate commit in that repo.
- The default time budgets (ordinary request about 30 s, statement about
  30 s, idle-in-transaction about 60 s, lock about 10 s) are starting
  values the plan grounds in measured query times; none is an owner
  decision.
- The test-only panic route is compiled only into a test build and never
  into an image; an image check proves it is absent.
- Introspection stays available on `/graphql` within budget; the public
  endpoint makes no promise of it.
- This spec adds no database table and no user-visible screen beyond
  clearer error messages; Constitution VIII (assistant/app parity) is not
  engaged, since no capability is added or removed on either side.
- Dice limits land on `fix-dice-limits`; if that branch has not landed
  when this spec's US4 is proven, US4's dice check runs against it.
