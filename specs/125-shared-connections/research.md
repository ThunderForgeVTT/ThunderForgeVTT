# Research: Sharing a Connection With a World

Grounded in main at `3a0d9ff2` (2026-12-21): spec 112's image generation
(`crates/thunderforge-server/src/image_generation/`), spec 124's reach
checks and refusal audit (`accept::own_job`, `mcp/reach.rs`,
`connection_refusals`, `image_generation/connection_paths_tests.rs`), spec
123's world Connections page (`apps/web/src/pages/world/connections/`) and
the account Connections page (`apps/web/src/pages/user/connections/`).

## What the code does today (the reach this spec widens)

| Place | Rule today | File |
|---|---|---|
| Admission | requester's own connected keys (`worker_keys::any_connected(who)`), requester's in-flight vs. own capacity, instance limits; wakes `wake(who)` | `image_generation/admission.rs` |
| Claim | key `K` of owner `O` takes `WHERE requested_by = O AND state = 'waiting'`, oldest first; key re-checked live in the same transaction (124 R2) | `image_generation/worker_routes.rs::try_claim` |
| Progress / fail / upload | by `local_ai_key_id = K` | `worker_routes.rs`, `image_upload_tickets.rs` |
| Read, cancel, accept, discard, candidate link | `own_job`: `requested_by = caller`, a miss recorded in `connection_refusals`, the same "No such picture" as a random id (124 R4/R5) | `image_generation/accept.rs`, `candidate_link.rs` |
| Assistant reach | `jobId` is personal: resolves only among the caller's own jobs (`reach::own_world_of`) | `mcp/reach.rs` |
| Sweep | a job `waiting` longer than `SILENCE` (30 s) is interrupted `not_claimed`; `running` past `deadline_at` times out | `image_generation/sweep.rs` |
| Status | `available` only when the caller's own generator is connected | `image_generation/graphql.rs::status` |

## Decisions

### D1 — Reach: a share widens the claim, and nothing else

**Decision**: the only place a job crosses from one person to another's
generator is the claim. Key `K` of owner `O` takes exactly:

1. `O`'s own jobs: `requested_by = O AND shared_request_id IS NULL`
   (the existing rule, now explicitly excluding shared jobs), and
2. jobs whose shared request names a share that is **live** (not ended),
   of kind `local_ai`, whose `connection_id = K`, whose approval is
   `not_needed` or `approved`.

Every other path keeps the requester-only rule unchanged: `own_job`
(read, cancel, accept, discard, candidate link, subscription) answers only
the asker; the sharer reaches a shared job only through the new
sharer-scoped reads, which carry no candidate and no prompt (except a
request awaiting their approval). The asker's own generator never takes
their shared jobs (clause 1's `shared_request_id IS NULL`), so a share
pins a job to the one shared generator.

The share's liveness is checked in the claim transaction itself (join on
`connection_shares.ended_at IS NULL`), exactly as 124 R2 checks the key:
a share stopped while a claim long-polls hands out nothing.

**Why**: spec 124's hard constraint. Every other route already filters by
the asker or by the key; keeping those untouched keeps all of spec 124's
tests valid as written. The claim is the one statement that must change,
and it changes by adding a disjunct whose every term is a live grant.

**Alternatives**: give the asker a temporary key on the sharer's
generator (rejected: shares a credential, against the spec's Assumptions);
route by `world_id` alone (rejected: a key would take any job from a
shared world, including members' jobs meant for their own generators).

### D2 — Spec 124 tests stay green, and are extended

**Decision**: no spec 124 test changes its expectation. The claim tests
(`the_worker_routes_hand_out_only_the_owners_jobs`,
`work_asked_for_by_someone_without_a_suite_never_reaches_anothers`,
`a_key_revoked_while_its_claim_waits_is_handed_nothing`) still hold:
without a share nothing crosses. New probes are added to the contract
table (`contracts/sharing-paths.md`) and to
`image_generation/connection_paths_tests.rs` / a new
`sharing/sharing_paths_tests.rs`: a member of another world, a member of
the shared world after the share stopped, paused, or with the world's
sharing off, a stranger's assistant, the asker's own generator, and a
second key of the sharer that is not the shared one, each handed nothing.

### D3 — Refusals: probes audited and counted; rule refusals audited, not counted

**Decision**: two classes.

- **Probes** (naming a share, a shared request or a connection one cannot
  reach): recorded in `connection_refusals` under fixed paths
  (`graphql.shareConnection`, `graphql.generateImage.share`,
  `graphql.approveSharedRequest`, `mcp.*`…), answered word for word as a
  random id, and counted toward spec 124's 30-in-10-minutes limit.
- **Rule refusals** (a live share the asker may use, refusing by its
  rules: cap, paused, target, sharing off, generator offline): also
  recorded in `connection_refusals`, under paths prefixed `share.`
  (`share.cap`, `share.paused`, `share.target`, `share.sharing_off`,
  `share.offline`), so every refusal is audited; the rate-limit count
  (`connection_refusals::admit`) excludes `share.%` paths, so a player who
  hits their cap is told when it resets, not rate-limited.

`connection_refusals` keeps its rule of never storing a target id.

### D4 — One generic facility, one adapter

**Decision**: a new server module `crates/thunderforge-server/src/sharing/`
owns everything that is the same for every kind: shares, their rules,
shared requests, approval, lapses, caps, the fair-queue order, ending,
notices, telemetry, the GraphQL surface. A kind opts in by implementing a
`ShareableKind` trait in `sharing/kinds.rs` and adding itself to the
registry (`SHAREABLE`):

- `KIND` (`"local_ai"`), what an owner's connection id is, whether the
  caller owns it and whether it is live (`owns`, `is_live`);
- `approval_possible`, the target scopes it supports (`OwnCharacters`,
  `WhatTheyMayChange`);
- `end_queued(share, reason)`: end the kind's queued subjects.

The pure rules (`sharing/rules.rs`: cap, target scope, approval routing)
and the queue order (`sharing/queue.rs::pick`) take plain values and are
unit-tested without a database. The image adapter is
`image_generation/shared.rs`. A kind not in the registry has no share
control (the web's `kinds.ts` entry has no `shareable` declaration) and
every path refuses it (`sharing::share` looks the kind up first).

US6's proof is a `#[cfg(test)]` kind `test_echo` registered only in
tests, whose subjects are rows in `shared_requests` alone, driven through
the same admission, approval, pause and stop code; and a web unit test
showing a kind with a `shareable` declaration gets the share controls.

**Alternatives**: a separate crate (`thunderforge-sharing`) per the
agnostic-core rule: rejected for now, as everything it would hold is sqlx
queries the DB exception covers, and the pure part is two small files; a
column per kind on `connection_shares` with a foreign key (rejected: a
later kind would need a migration of the facility, against US6).

### D5 — Integrity of ending: database triggers, not call sites

**Decision**: every way a share ends must end its queued jobs (FR-020).
Rather than remember each call site, the ending is done in the database:

- `AFTER UPDATE OF revoked_at OR DELETE ON local_ai_keys`: ends every
  live share of the key (`ended_reason = 'connection_revoked'`) and its
  queued jobs. This covers revoking the key, spec 124 R7's disabling (it
  revokes keys), and account deletion (keys go with the account).
- `AFTER DELETE ON world_members`: ends the member's shares with that
  world (`'sharer_left'`); covers leaving, removal and account deletion.
- The rest (`'stopped'` by the sharer, `'stopped_by_gm'`,
  `'sharing_turned_off'`) are explicit statements in `sharing::end`.

A share's ending and its queued jobs' ending are one function,
`end_connection_share(share_id, reason)` (plpgsql), called by the triggers
and by `sharing::end`: queued jobs become `interrupted` with
`reason_code = 'sharing_stopped'` and the message "Sharing of this
generator stopped before it got to your picture.", `counts_against_limit =
false`; requests awaiting approval become `stopped`; running jobs are left
to finish (their share id stays; the claim no longer takes new ones).

A CHECK makes a live share without a sharer impossible
(`ended_at IS NOT NULL OR sharer_id IS NOT NULL`), so a path that deletes an
account without ending its shares fails loudly instead of leaving a share
behind.

The asker is told through their job: its state and reason message, as
every spec 112 ending is told (the open-jobs list and the job
subscription show it).

**Alternatives**: call sites only (rejected: account deletion and member
removal each have several paths; spec 124 R7 already showed a missed one).

### D6 — Approval

**Decision**: a request through a share whose run mode is
`waits_for_approval` (and whose asker is not the sharer) is stored as a
job in state `waiting` with its shared request's `approval = 'awaiting'`;
the claim takes only `not_needed`/`approved`. The sharer is told with an
account notice (`shared_request_waiting`) and sees it in their
Connections page's "Waiting for you" list and through `pendingSharedRequests`.
Approving sets `approval = 'approved'`, `queued_at = now()`, and wakes the
sharer's claim. Declining ends the job in the new terminal state
`declined` with the sharer's optional reason (≤ 300 characters) as the
reason message; it counts against no limit. The sweep lapses an awaiting
request after 24 hours (job `lapsed`, terminal, no count). Changing the run
mode leaves awaiting requests awaiting (US2 scenario 4).

Requests awaiting approval count toward the asker's in-flight limit
(spec 112's `max_in_flight_per_user`, default 1), so one member cannot
queue many requests on the sharer's desk.

### D7 — Queue order: sharer first, then turns

**Decision**: the claim reads the eligible waiting jobs for key `K`
(clause 1 and 2 of D1), at most a bounded handful, and
`sharing::queue::pick` chooses:

1. each job's **turn** is its position among its asker's own waiting
   jobs on this generator (1st, 2nd…), by `queued_at`;
2. order by turn, then `queued_at`: members take turns (SC-005);
3. if the chosen job is shared through a share with `sharer_first` and
   an own job of the sharer is waiting, the sharer's oldest job is taken
   instead (SC-004). A running job is never touched.

`queued_at` is a new column: set at admission, and again at approval.

### D8 — Waiting in a queue is not "not claimed"

**Finding**: the sweep interrupts any job waiting longer than 30 s
(`SILENCE`); with a queue, a shared job (or the sharer's own job behind a
running shared one) legitimately waits longer. And `deadline_at` is fixed
at admission, so a job that queued for minutes would time out as soon as
it ran.

**Decision**: a waiting job is interrupted `not_claimed` only when it has
waited more than `SILENCE` since `queued_at` **and** no generator that may
take it has been heard from within `SILENCE` (its own owner's keys; for a
shared job, the shared key). A queued job lapses after `QUEUE_LIMIT` (1
hour) regardless, as `not_claimed` with the message "The generator did not
get to this within an hour." The claim sets `deadline_at = now() +
timeout + SILENCE`, so the deadline runs from when work starts. For the
owner's own jobs on an unshared generator the behaviour is unchanged (their
admission refuses a busy generator, so they never queue).

### D9 — Admission for a shared request

**Decision**: `generateImage` gains an optional `shareId`. With none, the
request is spec 112's, unchanged. With one, in this order:

1. flag(s) on (image generation, and the instance's `connection_sharing`);
2. spec 112's target checks, exactly as today (FR-010: they come first);
3. the share: exists, live, in the target's world, of kind `local_ai`,
   the asker a member of the world → else a probe (D3), "No such shared
   generator";
4. the world's sharing still allowed → `SHARING_OFF`;
5. not paused → `SHARE_PAUSED`;
6. the target within the share's scope → `SHARE_TARGET` (naming what may
   be asked for: "your own characters' portraits and tokens");
7. the shared key connected (`last_seen_at` within `CONNECTED_WITHIN`) →
   `SHARED_GENERATOR_OFFLINE` (same rule as the owner's, per the spec's
   edge case);
8. under the admission lock: the asker's in-flight limit and the
   instance's daily limits (unchanged, they protect the instance), then
   the share's per-member cap → `SHARE_DAILY_CAP` with `retryAfterSeconds`
   to when the oldest counted request leaves the rolling day;
9. insert the job and its shared request in one transaction; wake the
   **sharer's** claim (`wake(sharer_id)`), or notify the sharer when
   approval is needed.

The asker who is the sharer, naming their own share, is treated as an own
request (no share rules, FR "the sharer is never capped on their own
generator"): the job is stored without a shared request.

**Cap**: a rolling 24 hours, as spec 112's limits are, counting the asker's
requests through that share that still count (`counts = true`): a finished
picture accepted or discarded counts; declined, lapsed, stopped,
interrupted or failed ones do not (spec Assumptions).

**Targets**: `own_characters` = actors the asker has claimed in that world
(`world_actor_claims` joined to their `world_members` row), portrait or
token role only; `what_they_may_change` = whatever spec 112 already admitted.

### D10 — Where members see shares (FR-004)

**Decision**: two places, one query (`worldConnectionShares`):

- the **Generate dialog** lists the generators the caller may choose:
  their own (if connected; the default) and each share with the world, with
  its state for them: online, offline, paused, at their limit today (with
  when it resets), or not for this target. The last choice is remembered
  per world in the browser (`localStorage`), a convenience with no server
  state;
- the **world Connections page** gains a "Shared generators" section.
  Spec 123 made that page Game-Master-only; it opens to every member, who
  sees only this section; the Game Master also sees the world's sharing
  switch and a Stop on each share. Discord, lore repository and authoring
  tools stay as spec 123 gated them.

### D11 — The sharer's side (account Connections page)

**Decision**: each local AI key's card in `LocalAiSuitesSection` gains
"Share with a world": the worlds the person is a member of where sharing is
allowed and the feature is on, the rules (FR-003) with defaults (at once,
no cap, own characters only, sharer first on), and the list of its shares
with Pause/Resume, Edit and Stop. Above the kinds, a "Waiting for you"
list shows requests awaiting approval (asker, world, target, prompt) with
Approve and Decline (optional reason). Each share shows its recent
requests (asker, target kind, state, time) with no prompt and no picture.

Defaults: run mode at once, no cap, targets own characters only, sharer
first on. The narrowest target scope is the safe default; the owner chose
that run mode is the sharer's per world, and "at once" matches the
owner's example of a GM sharing with their table.

### D12 — Provenance (FR-015)

**Decision**: the job stores `shared_by_name` (a snapshot, like
`requested_by_name`, so it survives the sharer's account) and the record
(`generation`) gains `sharedBy`. The record names the asker as requester,
as today. The worker's name (a label the sharer gave their machine) is
shown only to the sharer; others see the model label.

### D13 — Assistant parity (Constitution VIII) and scopes

**Decision**: every action has an app path and an assistant tool, same
checks:

| Action | App | Tool (`@mcp`) | Scope |
|---|---|---|---|
| Share, change rules, pause/resume, stop own share | Account Connections, key card | `shareConnection`, `updateConnectionShare`, `stopConnectionShare` | `images:share` (new) |
| See own shares and their recent requests | same | `myConnectionShares` | `images:share` |
| See requests awaiting approval; approve; decline | "Waiting for you" | `pendingSharedRequests`, `approveSharedRequest`, `declineSharedRequest` | `images:share` |
| See the world's shared generators and their state | Generate dialog; world Connections | `worldConnectionShares` | `images:generate` |
| Ask a shared generator | Generate dialog | `generateImage(shareId)` | `images:generate` |
| Turn sharing off/on in a world; stop any share in it | world Connections (GM) | `setWorldConnectionSharing`, `stopWorldConnectionShare` | `connections:write` |

`images:share` is a new scope, asked for and shown on its own (as
`content:delete` was), because it lends the person's hardware: no
connection made before gains it. No exception to Principle VIII is
needed.

**Reach** (`mcp/reach.rs`): three new id kinds.

- `shareId` → `ConnectionShare`, world-scoped: resolves to the share's
  world (members see shares exist, FR-004); the resolver checks the
  caller is the sharer or the world's GM for writes.
- `sharedRequestId` → `SharedRequest`, **personal**: resolves only among
  requests awaiting the caller's own decision (`is_personal`), so anyone
  else's reads as an unknown id, word for word.
- `connectionId` → `OwnConnection`, account-scoped like collections: reach
  skips it and the resolver checks ownership, recording a miss (D3).

`setWorldConnectionSharing` and `stopWorldConnectionShare` join
`game_master_only`.

### D14 — Flag

**Decision**: a runtime instance flag `feature.connection_sharing`
(default on, under image generation: off whenever image generation is
off). Off: no share controls, shared requests refused `FEATURE_OFF`,
shares kept but dormant (claims skip them). Switching it back on resumes
them. Follows the spec 112/118 flag pattern (`settings/features.rs`,
`apps/web/src/api/featureFlags.ts`).

### D15 — Telemetry (FR-052, Constitution VII)

**Decision**: two counters in `telemetry/instruments.rs`, labels from fixed
lists in `sharing/metrics.rs` (anything off-list is `other`):

- `thunderforge.connection_sharing.shares{event, reason}`: event
  `started|changed|paused|resumed|ended`; reason for ended
  `stopped|stopped_by_gm|sharing_turned_off|connection_revoked|sharer_left`;
- `thunderforge.connection_sharing.requests{outcome}`: `admitted|awaiting|
  approved|declined|lapsed|stopped|refused_cap|refused_paused|
  refused_target|refused_off|refused_offline`.

No world, person, share, key or prompt is ever a label. Spec 112's job
outcome list gains `declined` and `lapsed`; its refusal list gains the new
codes. `docs/guides/telemetry.md` lists the two counters.

Trigger-ended shares are counted by the sweep reading shares ended since
its last pass (`ended_at`), since a trigger cannot call the meter.

### D16 — Notices

**Decision**: two new `account_notices` kinds, both to the sharer:
`shared_request_waiting` (subject: request, world; payload: world name,
asker name) and `share_stopped` (subject: share, world; payload: world
name, reason `stopped_by_gm|sharing_turned_off`). The asker is told
through their job (D5, D6). `account_notices_kind_check` is rebuilt with
the existing list plus these two.

### D17 — ADR and spec amendments

**Decision**: an ADR records the ownership-boundary change (Constitution
IV): `docs/adrs/<date>-<next>-shared_generators.md`, numbered with the
next free ADR number when it lands. Spec 112 FR-005 and spec 124 FR-001
get a one-line note pointing to spec 125 FR-002 (as 124 did for 112).

### D18 — Migration

**Decision**: one migration pair,
`202612251000000000_connection_sharing.{up,down}.sql`, later than every
existing migration (latest on main: `202612231100000000_picture_reports`)
and unique. If another branch lands a later version first, it is renumbered
above it before merging. `.sqlx/` is regenerated for the new queries.

### D19 — Pause semantics

**Decision**: pausing refuses new requests (FR-020); requests already
admitted keep their place and run (they were admitted under the share's
rules), and requests awaiting approval stay awaiting. Stopping is the
sharer's way to clear the queue at once.

### D20 — Fairness bound and SC-005

With spec 112's `max_in_flight_per_user` (default 1, at most 4) counting
waiting, awaiting and running jobs, a member has at most that many jobs in
the queue; with D7's turns, no member waits behind more than one job of
each other member at the default. The test runs five members at once at
the default and asserts it.

## Owner decisions

### OD1 — The sharer's machine necessarily receives the asker's description

**Status**: decided by the owner on 2026-12-21: "narrow it and tell",
(a) and (b) as recommended; (c) stays out of scope (spec Clarifications,
Session 2026-12-21).

**Finding**: to make a picture, the shared generator's worker receives the
prompt and hands it to ComfyUI on the sharer's computer, which keeps a
history of prompts by default. FR-050 ("the sharer MUST NOT see other
members' prompts except for requests awaiting their approval") can be
kept everywhere in ThunderForge (app, assistant, provenance, the sharer's
lists), but not on hardware the sharer controls.

**Recommendation**: (a) amend FR-050 to say "in ThunderForge (the app and
their assistant)"; (b) tell the asker in the Generate dialog when a shared
generator is chosen: "Made on {sharer}'s computer, which receives your
description to draw it."; (c) later, outside this spec, have the local AI
suite clear each job from ComfyUI's history once it has the picture (it
helps the owner's own privacy as much). The plan and tasks build (a) and
(b): FR-050 as amended, the dialog line in T033 with its e2e assertion in
T022; (c) is not built here.
