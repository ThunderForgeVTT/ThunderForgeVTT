# Research: A Person's Connections Are Theirs Alone

The inventory below was taken from the code on main at `64a226fd`
(2026-12-20) by tracing every path that reads, uses, changes or revokes an
account connection. No path lets one person directly use another's
connection: every resolver, assistant tool, worker route and background job
filters by the acting person on the server. The decisions here close the
gaps in timing, answers, administrator visibility and tests that spec 124
asks about.

## Inventory (what exists)

| Kind | Paths | Owner check today |
|---|---|---|
| Assistants | `myAssistantConnections`, `revokeAssistantConnection`, consent request/approve/decline, `/mcp` bearer, every tool call, `/oauth/token`, `/oauth/revoke`, `/oauth/register`, endings (password change, sign-out-everywhere, moderation, world/actor removal), admin `assistantUsageByAccount` | `user_id` filters; token is the credential; `load_live_grant` per cache miss; reach per call |
| Local AI suites | `myLocalAiKeys`, `createLocalAiKey`, `revokeLocalAiKey`, `generateImage`, `imageGenerationJob`, `myImageGenerationJobs`, `cancel/accept/discardGeneratedImage`, `imageCandidateLink`, candidate link GET, `/api/image-generations/{job}/candidate`, provenance, worker `hello`/`claim`/`progress`/`fail`, generation upload ticket, admin `imageGenerations`/`imageGenerationRecord`/`connectedLocalAiSuites` | `user_id`/`requested_by` filters; key → owner; claim by `requested_by = key owner` |
| D&D Beyond | `myDndBeyondConnection`, set/remove username and session, `startDndBeyondImport`, worker private-sheet fetch, job/review/plan/accept/cancel and subscription, `actorDndBeyondImportJobs`, actor link, data export | row-level security on credentials; sealed value bound to its owner; job `user_id = importer`; importer's username and session |
| Discord | none yet (spec 123); only the sign-in provider preset | — |

## Findings and decisions

### R1 — A revoked assistant works for up to 5 seconds (FR-006, High)

**Finding**: grants are cached per token hash for `CACHE_FOR` (5 s,
`mcp/grant.rs`); `TtlCache::forget` is called only from tests, so
`revoke_own`, every `ending::*`, `/oauth/revoke` and account deletion leave
a cached grant usable until it expires.

**Decision**: every path that ends a connection forgets its cached grants in
the same request, and announces the ending on the existing single LISTEN
connection (a second channel on the same `PgListener`, payload = the
connection id) so every server process forgets it too. The cache stays (it
is what keeps tool calls cheap); its trust window becomes "until ended",
not "until 5 s".

**Alternatives**: drop the cache (every call reads the grant: simplest, but
the cache exists for SC-006 of spec 107); shorten it to 1 s (still a
window); per-process only (wrong with more than one replica).

### R2 — A revoked worker key can still claim during a long-poll (FR-006, Medium)

**Finding**: `/api/local-ai/claim` authenticates once and loops up to 25 s;
`try_claim` never re-checks the key, so a key revoked mid-wait can be handed
a waiting job and its prompt.

**Decision**: the claim query itself requires the key to be unrevoked and
its owner in good standing (join on `local_ai_keys.revoked_at IS NULL` and
the owner's standing), so the check happens in the same statement that hands
out the job.

### R3 — Administrators can read prompts and per-request activity (FR-005, Medium)

**Finding**: `imageGenerationRecord` returns prompt, negative prompt, seed,
requester, assistant and worker; `imageGenerations` lists who asked, where,
through which assistant and worker.

A second path: the provenance field `generation` on every image type
(spec 112 US5) answers whoever may edit the image's target, and passes the
administrator flag into those checks, so an administrator reads any
picture's record, prompt included, without being in its world.

**Decision (owner, 2026-12-20)**: an administrator sees a generation's
prompt only while handling a moderation report about that picture; the
viewing is recorded and the person told. `imageGenerations` becomes counts
(by world, outcome and day), with no requester, assistant, worker or
prompt. `connectedLocalAiSuites` (owner, key name, model, version, no
secret) is within FR-005 and stays. Provenance's `generation` checks the
reader's own rights with the administrator flag off.

**Finding (2026-12-21)**: no report about a picture exists to require.
`content_moderation_actions` is the spec 015 DMCA log: every row carries
claimant, statement and signature columns; `ModerationEntityType` (the
GraphQL enum every case and an account's history parse into) covers world
actors, items, lore entries, abilities and scenes only;
`strikes_by_account_pg` judges each case with an `account_id` by its latest
event; `effective_status` hides an entity by its latest event.

**Decision (owner, 2026-12-21)**: add picture reports in this spec.

**Design**: picture reports get two small tables of their own, `picture_reports` (the case) and
`picture_report_events` (its log: reported, prompt viewed, closed), rather
than rows in `content_moderation_actions`, because:

- a report is not a DMCA notice: it has a reporter and a reason, not a
  claimant, statement or signature, and those columns would be empty
  strings on every row;
- adding a picture to `ModerationEntityType` changes the DMCA case views,
  an account's moderation history and their admin pages, which then show
  a kind of case they cannot act on (no takedown, no counter-notice);
- a report naming the requester as `account_id` would sit in the strike
  ledger's input, one constant away from counting.

What is reused: the case shape (a case id with an append-only event log,
as `content_moderation_actions` has), and `account_notices` for the
telling, with one new kind, `prompt_viewed` (subject: report and picture;
payload: the world's name).

The picture is named by its accepted job's id, exposed on every image type
as `generatedPictureId` (null for an upload) to whoever sees the image,
like `generated`. Reporting checks that the reporter can see the image
through the same read that shows it (actor, lore entry, world or scene
images), so "cannot see" and "does not exist" answer alike. On the
assistant surface the argument `pictureId` is its own id kind, whose world
is the picture's world; it is not a personal id (R4), since reporting
someone else's picture is the point.

`imageGenerationRecord(reportId)` replaces `imageGenerationRecord(id)`: it
answers only for an open report, writes the "prompt viewed" event and the
notice in the same transaction, and returns the record. A copied picture
(spec 112 FR-019) tells the person who asked for the original, following
`copied_from`.

**Alternatives**: reuse `content_moderation_actions` with a new entity type
(rejected above); never show prompts (the owner chose reports); a report
per reporter (an administrator would open the same picture's record
several times, each time telling the person).

### R4 — MCP answers "not yours" differently from "doesn't exist" (FR-003, Medium)

**Finding**: for job ids, reach resolves the job's world before the
resolver runs. An unknown id gets "refused: … not one of this connection's
worlds"; another person's job in a granted world passes reach and gets the
resolver's "No such picture" / "No such import".

**Decision**: reach resolves `ImageJob` and `DndBeyondJob` ids only among the
caller's own jobs (the owner filter is part of the lookup), so another
person's job resolves to nothing and gets the unknown-id refusal, word for
word. GraphQL and worker paths already answer identically and are only
tested.

### R5 — No security audit, no count, no rate limit for probes (FR-003, US4, Medium)

**Finding**: only assistant calls are recorded (`assistant_calls`);
GraphQL, worker-route and candidate-route refusals are not recorded,
counted or limited.

**Decision**: one table of connection refusals (who asked, which kind and
path, when; never the target id, so the record itself cannot map who has
what) written by a single helper every owner check calls on refusal;
counted in telemetry by kind and path (Constitution VII: no ids); a person
past 30 such refusals in 10 minutes gets the rate-limit answer on
connection paths for the rest of that window. Kept 90 days.

### R6 — The accept guard runs before the owner check (FR-003, Low)

**Finding**: `acceptGeneratedImage` takes the in-memory "one accept at a
time" guard before `own_job`, so a stranger can tell when the owner is
accepting and briefly block it.

**Decision**: `own_job` first, then the guard.

### R7 — Local AI keys survive a moderation disable (FR-006, Low)

**Finding**: disabling an account revokes its assistants but not its keys,
and worker authentication does not check the owner's standing.

**Decision**: disabling revokes the keys with the reason `account_disabled`
(interrupting running jobs, as a revoke does), and worker authentication
refuses a key whose owner is not in good standing.

### R8 — OAuth reuse check comes before the client check (Low)

**Finding**: presenting a used code or replaced refresh token with any
`client_id` ends the connection. It needs the leaked secret, but a leaked
secret from one client should not let another client end the connection.

**Decision**: check the client first; reuse detection applies only to the
client the code or token was issued to.

### R9 — `AssistantConnection.recentCalls` / `.usage` have no check of their own (Low)

**Decision**: each field checks that its parent connection is the caller's
(defence in depth: today only the caller's list returns the type).

### R10 — D&D Beyond is account-specific (FR-005a)

**Finding**: the session is behind row-level security, sealed to its owner,
and an import uses the importer's own username and session
(`dndbeyond/graphql.rs:309`, `worker.rs:155`). No path exposes the session
to anyone, including the owner's assistant.

**Decision**: no code change; add the missing tests — a Game Master
importing a player's private character uses the Game Master's session (or
none), never the player's; no assistant tool or GraphQL field returns any
part of a saved session; an administrator sees only that one exists.

### R11 — Instance-wide daily picture cap (noted, not changed)

**Finding**: the operator's instance-wide daily cap counts every person's
jobs, so many requests from one person can use it up for everyone.

**Decision**: out of this spec's scope. It is the operator's guard on server
storage, not another person's connection; no one's work reaches another's
generator (FR-004 holds). The per-person daily cap already exists. Raised
for spec 125, where shared generators make per-person fairness a feature.

### R12 — No administrator security revoke exists (noted)

**Decision**: none is added (the only feature this spec adds is picture
reports, R3). FR-005's "recorded
and told" binds any administrator revoke added later; `operator_off` stays
reserved for it.

### R13 — Tests the inventory found missing (FR-007)

Stranger tests for: `imageGenerationJob` read, `cancelImageGeneration`,
`discardGeneratedImage`, `/api/image-generations/{job}/candidate`, worker
`progress`/`fail` on another key's job, the MCP identical-answer case for
both job kinds, revoke through the bearer cache, revoke during a claim
long-poll, moderation disable ending keys, the Game Master-on-player D&D
Beyond session, `myLocalAiKeys` and `actorDndBeyondImportJobs` scoping.

### Unverified, checked during implementation

- Whether rmcp hands fresh request parts to every MCP call (the bearer
  check assumes so).
- Whether applying a D&D Beyond import re-checks permission when the person
  was removed from the world after the job started.
