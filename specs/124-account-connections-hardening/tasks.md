# Tasks: A Person's Connections Are Theirs Alone

**Input**: design documents in `specs/124-account-connections-hardening/`
(spec.md, plan.md, research.md, data-model.md, contracts/connection-paths.md,
quickstart.md)

**Tests**: required. FR-007 and FR-008 ask for adversarial tests per path,
and each fix needs a test that failed before it. Write each "test first"
task, run it, see it fail (or, for a path that already holds, see it pass
and say so in the commit), then fix.

**Proving a task**: `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib <module>"`
for the module touched; never the full suite while iterating.

## Phase 1: Setup

- [X] T001 Create migration `crates/thunderforge-server/migrations/<ts>_connection_refusals.{up,down}.sql`: table `connection_refusals` (id uuid v7, user_id uuid null references users ON DELETE SET NULL, kind text check in (`assistant`,`local_ai`,`dndbeyond`,`discord`), path text, at timestamptz default now()), index `(user_id, at)`; per data-model.md. Never a target id column.

## Phase 2: Foundational (blocks every story)

- [X] T002 Write `crates/thunderforge-server/src/connection_refusals.rs`: `record(conn, user_id: Option<Uuid>, kind, path: &'static str)` inserting a row and counting a telemetry counter `connection.refusals` with attributes kind and path only (Constitution VII); `over_limit(conn, user_id) -> bool` (more than 30 rows in the last 10 minutes). Register the module in `src/lib.rs`.
- [X] T003 Add the rows older than 90 days to the existing sweep (find the sweep that prunes old rows, e.g. `image_generation/sweep.rs` or the server's periodic tasks) in the same file it lives in.
- [X] T004 [P] Unit tests in `crates/thunderforge-server/src/connection_refusals_tests.rs`: record writes no target; 31st refusal in 10 minutes is over the limit; a refusal 11 minutes old does not count.

**Checkpoint**: refusals can be recorded and limited.

## Phase 3: User Story 1 - Nobody else's assistant acts for me (P1)

**Goal**: an assistant acts only as its person; ending it stops it everywhere within 1 s.

**Independent test**: contract rows "assistant" all pass their four probes.

### Tests first

- [X] T005 [P] [US1] In `crates/thunderforge-server/src/mcp/connection_paths_tests.rs` (new; register in `mcp/mod.rs`): revoke through `revokeAssistantConnection`, then call a tool with the same bearer through the real `Bearer` middleware and its cache within the same second: refused (fails today, R1). Same for `/oauth/revoke`, `ending::*` for account deletion, password change and sign-out-everywhere.
- [X] T006 [P] [US1] Same file: two server "processes" (two cache instances wired to the same database and the listener channel): revoke on one, the other refuses within 1 s.
- [X] T007 [P] [US1] Same file: `AssistantConnection.recentCalls` and `.usage` resolved for a connection id that is not the caller's (construct the object directly or through any path) return nothing (R9).
- [X] T008 [P] [US1] In `crates/thunderforge-server/src/mcp/oauth/store_tests.rs`: a used code or replaced refresh token presented with a different `client_id` is refused as `invalid_grant` and does NOT end the owner's connection (fails today, R8).

### Implementation

- [X] T009 [US1] In `crates/thunderforge-server/src/mcp/grant.rs` and `mw/oauth/bearer.rs`: keep the grant cache keyed so a connection id can be forgotten (index token hash → connection id, or forget by connection id); expose `forget_connection(id)`.
- [X] T010 [US1] In `crates/thunderforge-server/src/mcp/ending.rs`, `graphql/assistants.rs` (`revoke_own`), `mcp/oauth/store_pg.rs` (`/oauth/revoke` path) and account deletion: after the ending commits, forget locally and `pg_notify('assistant_connection_ended', <connection id>)`.
- [X] T011 [US1] In `crates/thunderforge-server/src/network/listener.rs`: on the existing `PgListener`, also `LISTEN assistant_connection_ended` and on each payload call `forget_connection`; on reconnect, clear the whole grant cache (notifications sent meanwhile are lost). No second listener connection.
- [X] T012 [US1] In `crates/thunderforge-server/src/graphql/assistants.rs`: `recentCalls` and `usage` check the parent connection's `user_id` equals the caller; otherwise empty, and `connection_refusals::record` (R9).
- [X] T013 [US1] In `crates/thunderforge-server/src/mcp/oauth/store_pg.rs` `exchange_code` and `refresh`: check the client before reuse detection (R8).

**Checkpoint**: T005–T008 pass.

## Phase 4: User Story 2 - Nobody else's generator makes my pictures (P1)

**Goal**: a suite takes only its owner's jobs; no one else reads, cancels or accepts them; revoking a key ends it at once.

**Independent test**: contract rows "local_ai" pass.

### Tests first

- [X] T014 [P] [US2] In `crates/thunderforge-server/src/image_generation/connection_paths_tests.rs` (new; register in `image_generation/mod.rs`): as a stranger and as a stranger's assistant: `imageGenerationJob`, `imageGenerationJobUpdated`, `cancelImageGeneration`, `discardGeneratedImage`, `acceptGeneratedImage` and `imageCandidateLink` on A's job each answer exactly what a random job id gets; A's job is unchanged.
- [X] T015 [P] [US2] Same file: GET `/api/image-generations/{job}/candidate` as a stranger → the same 404 as a random id.
- [X] T016 [P] [US2] Same file: worker `progress` and `fail` on another key's job → the same 404 as a random job id; the job is unchanged.
- [X] T017 [P] [US2] Same file: a worker long-polling `/claim` whose key is revoked mid-wait, then the owner's job is admitted: the worker receives nothing (fails today, R2).
- [X] T018 [P] [US2] Same file: while A is accepting (guard held), a stranger's `acceptGeneratedImage` gets the unknown-job answer, not "already being used" (fails today, R6).
- [X] T019 [P] [US2] Same file: disabling A's account (moderation standing) revokes A's keys with reason `account_disabled`, interrupts running jobs, and a worker presenting the key is refused (fails today, R7).
- [X] T020 [P] [US2] Same file: B with no generator asks for a picture while A's suite is online: refused NO_GENERATOR_CONNECTED; A's worker's claim returns nothing. `myLocalAiKeys` as B lists none of A's.

### Implementation

- [X] T021 [US2] In `crates/thunderforge-server/src/image_generation/worker_routes.rs` `try_claim`: the claiming statement joins `local_ai_keys` (`revoked_at IS NULL`) and the owner's standing, so a revoked key or disabled owner claims nothing (R2).
- [X] T022 [US2] In `crates/thunderforge-server/src/image_generation/worker_keys.rs` `authenticate`: refuse a key whose owner is not in good standing; add `revoke_all_for(conn, user_id, reason)`; call it from `crates/thunderforge-server/src/moderation/standing.rs` where assistants are revoked on disable (R7). Add `account_disabled` to the key revoke reason check constraint in a migration if one constrains it.
- [X] T023 [US2] In `crates/thunderforge-server/src/image_generation/accept.rs`: call `own_job` before `start_accept` (R6).
- [X] T024 [US2] Record refusals: every `own_job`-style miss in `image_generation/accept.rs`, `candidate.rs`, `candidate_link.rs` and the worker routes' wrong-key branches calls `connection_refusals::record` with a fixed path name, and returns the instance rate-limit answer when `over_limit`.

**Checkpoint**: T014–T020 pass.

## Phase 5: User Story 3 - Nobody else's D&D Beyond or Discord account is used (P1)

**Goal**: a saved D&D Beyond sign-in serves only its owner's imports (FR-005a).

**Independent test**: contract rows "dndbeyond" pass.

### Tests first

- [X] T025 [P] [US3] In `crates/thunderforge-server/src/dndbeyond/connection_paths_tests.rs` (new; register in `dndbeyond/mod.rs`): player A saves a session; the Game Master starts an import onto A's private character; the worker fetch uses the GM's session (or none and fails as private) and never A's (assert on which user's credential row was opened).
- [X] T026 [P] [US3] Same file: no GraphQL field or assistant tool returns any part of a saved session (walk the schema's `DndBeyondConnection` fields; assert only `hasSession`-style booleans/timestamps exist); an administrator sees only that one exists.
- [X] T027 [P] [US3] Same file: `actorDndBeyondImportJobs` as another member lists only their own jobs; job/review/plan/accept/cancel on another's job answer exactly as for a random id.
- [X] T028 [P] [US3] Same file: a D&D Beyond import whose starter was removed from the world before it applies is refused at apply (verifies the research's unverified point; fix in `dndbeyond/` if it fails).

### Implementation

- [X] T029 [US3] Record refusals for D&D Beyond `own_job` misses in `crates/thunderforge-server/src/dndbeyond/graphql.rs` via `connection_refusals::record`, with the rate-limit answer when over the limit.

**Checkpoint**: T025–T028 pass. Discord rows wait for spec 123.

## Phase 6: User Story 4 - Every refusal is the same refusal (P2)

**Goal**: "not yours" answers like "doesn't exist" on every path, including assistant tools; administrators do not see prompts outside a report.

**Independent test**: identical-answer assertions across paths; admin probes.

### Tests first

- [X] T030 [P] [US4] In `crates/thunderforge-server/src/mcp/connection_paths_tests.rs`: B's assistant (granted world W) asks `imageGenerationJob`, `cancelImageGeneration`, `acceptGeneratedImage`, `discardGeneratedImage`, `imageCandidateLink` and the five D&D Beyond job tools for A's job in W and for a random id: the text is identical (fails today, R4).
- [X] T031 [P] [US4] Superseded by T042–T044 (US5): the administrator probes now need a picture report, which did not exist when this task was written.
- [X] T032 [P] [US4] In `crates/thunderforge-server/src/connection_refusals_tests.rs`: 31 refusals from one person across GraphQL and assistant paths in 10 minutes → the next connection request gets the rate-limit answer; the operator's count shows kind and path only.

### Implementation

- [X] T033 [US4] In `crates/thunderforge-server/src/mcp/reach.rs`: resolve `IdKind` for image jobs and D&D Beyond jobs only among the caller's own jobs (owner filter inside the lookup), so another person's job resolves to nothing and gets the unknown-id refusal; record the refusal (R4).
- [X] T034 [US4] Superseded by T046–T048 (US5).
- [X] T035 [US4] Superseded by T050 (US5).
- [ ] T036 [US4] Update `specs/112-image-generation/spec.md` (administrator record requirement) with a one-line note that spec 124 narrows it to a reported picture, by the owner's decisions of 2026-12-20 and 2026-12-21.

**Checkpoint**: T030–T032 pass.

## Phase 6b: User Story 5 - A picture is reported before its prompt is read (Priority: P2)

**Goal**: an administrator reaches a prompt only from an open report about that picture; the opening is recorded and told (FR-009–FR-012).

**Independent test**: the administrator probes below, and the e2e journey (report from the mark, open from the admin panel, the requester's notice).

### Tests first

- [ ] T042 [P] [US5] In `crates/thunderforge-server/src/image_generation/report_tests.rs` (new): a member who sees an accepted generated picture reports it: one open report; a second reporter joins it; a stranger, and a random id, get the identical "no such picture" answer and no report is opened.
- [ ] T043 [P] [US5] Same file: an administrator asking `imageGenerationRecord` with no open report on the picture (none, or closed) is refused; from an open report it returns the prompt, writes a `prompt_viewed` event naming them, and the requester (the original's, for a copy) gets a `prompt_viewed` notice. `imageGenerations` answers counts by world, outcome and day only (fails today, R3).
- [ ] T044 [P] [US5] Same file: an administrator outside the picture's world reads `generation` on its image as null; a non-administrator Game Master still reads it (fails today, R3).
- [ ] T045 [P] [US5] Same file: an assistant with `world:read` on the picture's world reports it through the `reportGeneratedPicture` tool with the same checks; an assistant without the world is refused at reach.

### Implementation

- [ ] T046 [US5] Migration `crates/thunderforge-server/migrations/<ts>_picture_reports.{up,down}.sql`: `picture_reports`, `picture_report_events`, the `prompt_viewed` notice kind (data-model.md).
- [ ] T047 [US5] `crates/thunderforge-server/src/image_generation/reports.rs`: `report`, `open_reports`, `open_record`, `close`; `generatedPictureId` on every image type (provenance macro); `reportGeneratedPicture` mutation (MCP `world:read`, argument `pictureId` as its own reach id kind); admin `pictureReports`, `imageGenerationRecord(reportId)`, `closePictureReport`; `imageGenerations` → counts. Provenance's `generation` drops the administrator flag. Update the schema snapshot and `.sqlx`.
- [ ] T048 [US5] `notices::kind::PROMPT_VIEWED` and its client text in `apps/web/src/pages/user/noticeText.ts` (with its unit test).
- [ ] T049 [US5] App reporting (Constitution VIII parity with T047): a "Report this picture" action beside the generated mark (`apps/web/src/components/images/ImageProvenanceMark.tsx`), asking for a reason; `apps/web/src/api/imageProvenance.ts` reads `generatedPictureId`.
- [ ] T050 [US5] Admin handling: `apps/web/src/api/imageGeneration.ts` and `apps/web/src/pages/admin/components/ImageGenerationPanel.tsx` show counts and open reports; a report's "Open the record" says the person will be told, then shows it; "Close report".
- [ ] T051 [US5] E2E `apps/web/e2e/image-generation-reports.spec.ts` (slice `image-generation`): a player reports a GM's generated lore cover from its mark; the administrator opens it from the panel and sees the description; the GM's notices say it was read.

**Checkpoint**: T042–T045 pass; the e2e journey passes.

## Phase 7: Polish & Cross-Cutting

- [X] T037 Walk `contracts/connection-paths.md` row by row and mark each probe with the test that proves it (add a "Proved by" column); any row without one gets a test here.
- [X] T038 [P] Update `docs/architecture/assistants-mcp-graphql.md` (grant cache is forgotten on ending; refusals recorded) and `docs/guides/telemetry.md` plus spec 086 appendix A.2 for the new `connection.refusals` counter (they must match word for word).
- [ ] T039 [P] Update `docs/guides/` for administrators (the admin image generation panel: counts, reports, opening a record from a report and that the person is told) and for everyone (reporting a generated picture).
- [X] T040 Run the slices: `make test-rust STACK=checkout ARGS="--no-fail-fast -p thunderforge-server -p thunderforge -p thunderforge-mcp"`, `pnpm e2e:connections`, and the admin slice that covers the image generation panel; then `make ci`.
- [ ] T041 Run quickstart.md scenarios 1–5 by hand against the checkout stack.

## Dependencies

- Phase 1 → Phase 2 → stories. Stories 1–3 are independent of each other; story 4 needs T024 and T029 (refusal recording on those paths) for T032, and touches `mcp/connection_paths_tests.rs` after T005–T008.
- T009 → T010 → T011. T021 and T022 touch different files and may run together. T046 → T047 → T049, T050 → T051.

## Parallel examples

- After Phase 2: US1 (T005–T013), US2 (T014–T024) and US3 (T025–T029) in parallel; they touch different modules.
- Within a story, all "tests first" tasks marked [P] together.

## Implementation strategy

MVP is US1 + US2 (the two High/Medium timing gaps and the generator's
guarantees). US3 is tests plus one recording change. US4 brings the
identical answers and the administrator change. Land as one branch after
T040.
