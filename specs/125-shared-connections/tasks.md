# Tasks: Sharing a Connection With a World

**Input**: design documents in `specs/125-shared-connections/` (spec.md,
plan.md, research.md, data-model.md, contracts/graphql.md,
contracts/sharing-paths.md, contracts/ui.md, quickstart.md)

**Tests**: required, tests first. Every story opens with its tests. Write
them, run them, and see them fail **before** any implementation task of
that story starts. Log the red run on the test task's line when ticking
it, as `Red: <command> → <n> failed (<first failing test>: <first error
line>)`. A test that passes before implementation is either testing the
wrong thing or proves a guarantee that already holds; say which on its
line. Spec 124's existing tests must stay green throughout (research D2).

**Proving a task**: the smallest check that proves it (CLAUDE.md, minimum
viable verification): `cargo test -p thunderforge-server --lib sharing::rules
sharing::queue` for pure code; `make test-rust STACK=checkout
ARGS="-p thunderforge-server --lib <module>"` with `CARGO_INCREMENTAL=0` for
database tests; `pnpm -F @thunderforge/web test -- <file>` for web units;
single e2e spec files while iterating. The slice runs at each story's
checkpoint; the full suite only at the batch end (T064).

## Phase 1: Setup

- [X] T001 Create `crates/thunderforge-server/migrations/202612251000000000_connection_sharing.up.sql` and `.down.sql` per data-model.md: tables `connection_shares` and `shared_requests` with their CHECKs, indexes and `created_by`/`updated_by` columns (Constitution III); `worlds.connection_sharing_allowed boolean not null default true`; `image_generation_jobs` columns `shared_request_id` (FK `shared_requests` ON DELETE NO ACTION), `shared_by_name`, `queued_at not null default now()` (backfilled from `created_at`), state CHECK + `declined`,`lapsed`, reason_code CHECK + `declined`,`lapsed`,`sharing_stopped`; `account_notices_kind_check` rebuilt from `202612231100000000_picture_reports.up.sql`'s list plus `shared_request_waiting`,`share_stopped`; plpgsql `end_connection_share(uuid, text)`; triggers `local_ai_keys_end_shares` (AFTER UPDATE OF revoked_at when it turns non-null, OR DELETE) and `world_members_end_shares` (AFTER DELETE). Before committing, confirm the version is still later than every file in `migrations/` and unique (`ls crates/thunderforge-server/migrations | sort | tail -3`); renumber above any newer one.
- [X] T002 [P] Add `feature.connection_sharing` (default on; reads off whenever `feature.image_generation` is off) in `crates/thunderforge-server/src/settings/features.rs`, and `FEATURE_CONNECTION_SHARING` in `apps/web/src/api/featureFlags.ts`, following the `IMAGE_GENERATION` entries (research D14).
- [X] T003 [P] Add the scope `IMAGES_SHARE = "images:share"` with its consent line ("share your image generators with worlds you choose, and decide the requests made on them") to `crates/thunderforge-server/src/mcp/scopes.rs` `SCOPES`, asked for on its own like `CONTENT_DELETE` (research D13).
- [X] T004 [P] Add the slice `shared-connections` to `scripts/e2e/slices.json` (own prefix `shared-connections-`; neighbours with seams as in plan.md §VI: `connections-page.spec.ts`, `image-generation-local-ai.spec.ts`, `image-generation-portrait.spec.ts`, `image-generation-provenance.spec.ts`, `image-generation-assistant.spec.ts`, `world-connections.spec.ts`; `paths` for `crates/thunderforge-server/src/sharing/**`, the new web files and the image-generation files changed here) and `e2e:shared-connections` / `e2e:shared-connections:integration` (`node ./scripts/e2e-parallel.mjs --shards=1 --slice=shared-connections`) to the root `package.json`; `node scripts/check-e2e-slices.mjs` passes.

## Phase 2: Foundational (blocks every story)

- [X] T005 Create the module `crates/thunderforge-server/src/sharing/mod.rs` (register in `src/lib.rs`) with the row types `ShareRow`, `SharedRequestRow`, the enums `RunMode`, `Targets`, `Approval`, `EndReason` (as_str/parse, matching the migration's CHECK lists) and `load_share`, `live_shares_in_world`, `end(conn, share_id, reason)` (calls `end_connection_share` and returns the ended job ids so callers can `state.image_generation.changed(id)`).
- [X] T006 [P] Unit tests first in `crates/thunderforge-server/src/sharing/rules_tests.rs` for the pure rules (research D9): cap reached / not reached / no cap; `retry_after` = oldest counted request + 24 h − now; own-characters scope admits actor portrait and token of a claimed actor only, and names what may be asked for otherwise; what-they-may-change admits all; approval routing: `waits_for_approval` → `Awaiting`, `at_once` → `NotNeeded`. Run red. Red: 5 of 7 failed against stubs (cap, retry_after, own-characters scope, approval routing); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T007 [P] Unit tests first in `crates/thunderforge-server/src/sharing/queue_tests.rs` for `queue::pick` (research D7, D20): turns between askers by `queued_at`; a sharer-first share's job yields to a waiting own job; a non-sharer-first share's job competes in turn with own jobs; five askers with one job each and one asker with three: the three run 1st, 6th, 7th at most (SC-005); empty input → none. Run red. Red: 4 of 5 failed against stubs (turns, sharer-first, competing, SC-005); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T008 Implement `crates/thunderforge-server/src/sharing/rules.rs` and `crates/thunderforge-server/src/sharing/queue.rs` until T006 and T007 pass.
- [X] T009 Create `crates/thunderforge-server/src/sharing/kinds.rs`: trait `ShareableKind` (`KIND`, `owns(conn, user, connection_id)`, `is_live(conn, connection_id)`, `connection_name`, `approval_possible()`, `target_scopes()`, `end_queued` hook) and the registry `SHAREABLE` + `kind(name) -> Option<&dyn ShareableKind>`; research D4.
- [X] T010 Create the `local_ai` adapter `crates/thunderforge-server/src/image_generation/shared.rs` implementing `ShareableKind` over `local_ai_keys` (owner = `user_id`, live = `revoked_at IS NULL`), registered in `SHAREABLE`.
- [X] T011 Extend `JobRow` and every `query_as!` selecting it in `crates/thunderforge-server/src/image_generation/jobs.rs` with `shared_request_id`, `shared_by_name`, `queued_at`; add `DECLINED`, `LAPSED` to the states and `TERMINAL`; add the new outcomes and refusal codes to the fixed lists in `crates/thunderforge-server/src/image_generation/metrics.rs`.
- [X] T012 [P] Create `crates/thunderforge-server/src/sharing/metrics.rs` with the two counters and their fixed label lists (research D15), registered in `crates/thunderforge-server/src/telemetry/instruments.rs` as `thunderforge.connection_sharing.shares` and `thunderforge.connection_sharing.requests`; a unit test that an off-list label counts as `other`.
- [X] T013 Tests first in `crates/thunderforge-server/src/connection_refusals_tests.rs`: 31 refusals under `share.*` paths in 10 minutes do not trip the limit; 31 under `graphql.shareConnection` do (research D3, contract R3/R4). Run red. Red: `share_rule_refusals_do_not_count_toward_the_limit` failed (over the limit); the probe test passed already, as it should; `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T014 Exclude `share.%` paths from the count in `connection_refusals::admit`/`over_limit` in `crates/thunderforge-server/src/connection_refusals.rs` until T013 passes.
- [X] T015 Tests first in `crates/thunderforge-server/src/mcp/reach_tests.rs`: `shareId` resolves to its share's world; `sharedRequestId` resolves only for the share's sharer and reads as an unknown id, word for word, for anyone else; `connectionId` is skipped by reach (account-scoped). Run red. Red: 4 of 4 failed (unknown kinds, `connectionId` refused as unknown); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T016 Add `IdKind::ConnectionShare` (`shareId`), `IdKind::SharedRequest` (`sharedRequestId`, personal: add to `is_personal` and `own_world_of`), `IdKind::OwnConnection` (`connectionId`, treated as `AccountScoped`) and their `world_of` arms in `crates/thunderforge-server/src/mcp/reach.rs` until T015 passes; run `--lib mcp` to confirm every spec 124 reach test is still green.
- [X] T017 Run `make sqlx-prepare` (regenerates `.sqlx/`) and `cargo check -p thunderforge-server`; then `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib image_generation"` to confirm the migration and `JobRow` change leave every spec 112/124 test green.

**Checkpoint**: schema, rules, queue order, kinds registry, reach kinds and the refusal limit exist; nothing is shareable from any surface yet.

## Phase 3: User Story 1 - A Game Master shares their generator with their game (P1) 🎯 MVP

**Goal**: A shares key `Ka` with W (at once); B asks through it, A's generator makes it, B accepts; A sees it among W's shared requests without the picture; provenance names B and A.

**Independent test**: spec's US1 test; contract rows C1–C4, C11, P1–P3, P6–P10.

### Tests first

- [X] T018 [P] [US1] In `crates/thunderforge-server/src/sharing/tests.rs` (new; register in `sharing/mod.rs`): `shareConnection` by the key's owner for a world they are a member of succeeds and lists in `myConnectionShares`; for a world they are not in → the world's not-found; a second live share of the same key with the same world → `ALREADY_SHARED`; `worldConnectionShares` lists it for a member with state ONLINE while the key is seen, OFFLINE when not. Run red. Red: 4 of 4 failed (unknown fields `shareConnection`/`myConnectionShares`/`worldConnectionShares`); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T019 [P] [US1] In `crates/thunderforge-server/src/sharing/tests.rs`: the claim rows C1–C4 and C11 of `contracts/sharing-paths.md` through the real worker routes (`/api/local-ai/claim` with each key's bearer): `Ka` takes B's shared job; `Ka2` (A's other key) and `Kd` (the asker's own key) hand nothing; C (other world) naming the share is refused `NOT_FOUND` "No such shared generator" with a `connection_refusals` row; the claim sets `deadline_at` from the claim, not the admission. Run red. Red: 4 of 5 failed (no `shareId`); C11 passed already, as it should (spec 124 unchanged); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T020 [P] [US1] In `crates/thunderforge-server/src/sharing/sharing_paths_tests.rs` (new): contract rows P1–P3 and P6–P10: the sharer (and the sharer's assistant) gets "No such picture" / the unknown-id refusal on every requester-only path for B's shared job, recorded; `myConnectionShares.recentRequests` carries no prompt and no candidate; B's accepted picture's `generation` names B, `sharedBy` A, and `workerName` only for A; another's `connectionId` in `shareConnection` reads as a random id. Run red. Red: 8 of 8 failed; `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T021 [P] [US1] In `crates/thunderforge-server/src/image_generation/tests_mcp.rs`: through B's assistant (`images:generate`), `worldConnectionShares` then `generateImage` with `shareId`; through A's assistant without `images:share`, `shareConnection` is not offered; with it, it works. Run red. Red: 2 of 2 failed (no such tool); `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T006-T021.final.log`
- [X] T022 [P] [US1] Write `apps/web/e2e/shared-connections-share.spec.ts`: A pairs the debug worker, shares it with W (at once) from Connections → Local AI suites; B (no generator) opens their character → Portrait → Generate, sees "A's generator — Online" and the line "Made on A's computer, which receives your description to draw it.", generates and accepts; A's share row lists the request without prompt or picture; the picture's record names B and "shared by A"; the world Connections page shows the share to B. Run red with `pnpm e2e:shared-connections`. Red: failed at the share button (`share-connection-<keyId>` not found: no UI yet), 0 passed 1 failed; `/tmp/claude-1000/s/384480349013/scratchpad/s125-red-T022.log`

### Implementation

- [X] T023 [US1] Implement `sharing::share` and `myConnectionShares` (with `recentRequests`) in `crates/thunderforge-server/src/sharing/mod.rs`: registry lookup first (`NOT_SHAREABLE`), `owns`/`is_live` (miss → `connection_refusals` row, path `graphql.shareConnection`, "No such generator"), membership via `require_world_member_pg`, world `connection_sharing_allowed` (`SHARING_OFF`), feature flag, insert with `created_by`/`updated_by` and `sharer_name`; count `shares{event=started}`.
- [X] T024 [US1] Implement the shared admission branch in `crates/thunderforge-server/src/sharing/admission.rs` and call it from `admission::admit_inner` in `crates/thunderforge-server/src/image_generation/admission.rs` when `shareId` is given (research D9, steps 1–9; at-once only here; cap and targets use `sharing::rules`): spec 112 target checks first; share lookup scoped to live shares in the target's world (probe → recorded `graphql.generateImage.share`); rule refusals recorded under `share.*`; the sharer naming their own share is an own request; under the admission lock insert the `shared_requests` row and the job (`shared_request_id`, `shared_by_name`, `queued_at`) in one transaction; `state.image_generation.wake(sharer_id)`; count `requests{outcome}`.
- [X] T025 [US1] Change `try_claim` in `crates/thunderforge-server/src/image_generation/worker_routes.rs` per research D1/D7: clause 1 adds `j.shared_request_id IS NULL`; clause 2 joins `shared_requests`/`connection_shares` requiring `s.ended_at IS NULL`, `s.kind = 'local_ai'`, `s.connection_id = key`, approval `not_needed|approved`, flag on; read up to 32 eligible rows, choose with `sharing::queue::pick`, lock the chosen row `FOR UPDATE SKIP LOCKED` (retry the pick once if taken); set `deadline_at = now() + timeout + SILENCE`; issue the upload ticket as today. Spec 116's negative-prompt routing applies to clause 1 only.
- [X] T026 [US1] Change the not-claimed rule in `crates/thunderforge-server/src/image_generation/sweep.rs` per research D8 (waited > `SILENCE` since `queued_at` and no generator that may take it seen within `SILENCE`; any queued job older than 1 hour lapses `not_claimed` with "The generator did not get to this within an hour.").
- [X] T027 [US1] GraphQL in `crates/thunderforge-server/src/sharing/graphql.rs` (merged into the schema beside `ImageGenerationQuery`/`Mutation`): `shareConnection`, `myConnectionShares` (`@mcp images:share`), `worldConnectionShares` (`@mcp images:generate`) with types from `contracts/graphql.md`; and in `crates/thunderforge-server/src/image_generation/graphql.rs`: `GenerateImageInput.shareId`, `ImageGenerationStatus.generators` (own + live shares with per-caller state, remaining, reset), `available` true when any choice is ONLINE, `ImageGenerationJob.sharedRequest`; update the `generateImage` description to name `shareId` and `worldConnectionShares`.
- [X] T028 [US1] Provenance in `crates/thunderforge-server/src/image_generation/provenance.rs` and `graphql.rs`: `ImageGeneration.sharedBy` from `shared_by_name`; `workerName` null unless the reader is the sharer (research D12).
- [X] T029 [US1] Regenerate `apps/thunderforge/schema.graphql` and `.sqlx/`; `cargo check -p thunderforge-server`; run T018–T021 green.
- [X] T030 [P] [US1] Web API in `apps/web/src/api/connectionSharing.ts` (new: `shareConnection`, `myConnectionShares`, `worldConnectionShares`) and `apps/web/src/api/imageGeneration.ts` (`shareId`, `generators`, `sharedRequest`, `sharedBy`); `node scripts/check-graphql-contract.mjs` (the contract check `pnpm verify` runs) passes.
- [X] T031 [P] [US1] Add `shareable: { kind: "LOCAL_AI" }` to the local AI entry of `apps/web/src/pages/user/connections/kinds.ts` (the `ConnectionKind` type gains an optional `shareable` declaration) with a unit test in `kinds.test.ts` that only that kind declares it.
- [X] T032 [US1] Account page: `apps/web/src/pages/user/connections/ShareConnectionDialog.tsx` (new, lazy) and `ConnectionSharesList.tsx` (new), wired into `LocalAiSuitesSection.tsx` per `contracts/ui.md` (button `share-connection-<keyId>` only when the kind is shareable and the flag is on; defaults: at once, no cap, own characters only, sharer first on).
- [X] T033 [US1] Generate dialog: `apps/web/src/components/images/GeneratorChoice.tsx` (new) in `GenerateImageDialog.tsx`, with the remembered choice per world (`localStorage` `tf.generator.<worldId>`) in `apps/web/src/hooks/useImageGeneration.ts`, the OD1 line, and `shareId` passed to `generateImage`; a vitest for the choice's states, the remembered default, and the OD1 line (FR-050) shown with the sharer's name only when a shared generator is chosen, never for the person's own.
- [X] T034 [US1] World Connections page: open `apps/web/src/pages/world/connections/WorldConnectionsSection.tsx` to every member (players see only "Shared generators"; Game Masters keep Discord, lore repository and authoring tools as spec 123 gated them), add `SharedGeneratorsCard.tsx` (new, lazy), and show the world navigation's Connections entry to members while the flag is on; keep `world-connections.spec.ts` green.
- [X] T035 [US1] Run `pnpm e2e:shared-connections` with only `shared-connections-share.spec.ts` plus the neighbours: green, and record the result here. Result: slice `shared-connections` (7 specs incl. neighbours connections-page, image-generation-local-ai/-portrait/-provenance/-assistant, world-connections): 17 passed, 1 failed (`shared-connections-share`: an ambiguous "World" label in the spec, now exact); rerun of `shared-connections-share.spec.ts`: 1 passed (2026-12-22).

**Checkpoint**: MVP: a generator is shared at once and used by a member, with spec 124's guarantees intact.

## Phase 4: User Story 2 - The sharer approves requests (P1)

**Goal**: with "wait for my approval", B's request waits for A; A approves or declines (reason), or it lapses after 24 h.

**Independent test**: spec's US2 test; contract row C10, P4, P9.

### Tests first

- [X] T036 [P] [US2] In `crates/thunderforge-server/src/sharing/tests.rs`: a request in approval mode is stored awaiting, counts toward B's in-flight limit, writes a `shared_request_waiting` notice to A, and is never claimed (C10); `approveSharedRequest` makes it claimable with a fresh `queued_at`; `declineSharedRequest` ends the job `declined` with A's reason (≤ 300, longer → `REASON_TOO_LONG`), counting against no limit; a request awaiting more than 24 h lapses in the sweep (`lapsed`, no count); switching the share to at once leaves it awaiting; B, G and S approving or declining get `NOT_FOUND` as a random id, recorded (P4); A sees the prompt in `pendingSharedRequests` only while it awaits (P9). Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log` (one run for T036/T037/T043/T044/T049/T053/T058 on stubs: 16 failed, 8 passed): all four approval tests failed (unknown fields `approveSharedRequest`/`declineSharedRequest`/`updateConnectionShare`, no notice). Green: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-green-us2-us6.log`.
- [X] T037 [P] [US2] In `crates/thunderforge-server/src/image_generation/tests_mcp.rs`: A's assistant (`images:share`) lists `pendingSharedRequests` and approves by `sharedRequestId`; another person's assistant naming that id gets the unknown-id refusal word for word. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: failed, `pendingSharedRequests` not a tool. Green with T036.
- [X] T038 [P] [US2] Write `apps/web/e2e/shared-connections-approval.spec.ts`: A switches W's share to "Wait for my approval"; B asks and sees "Waiting for A to approve"; A has the notice and the request in "Waiting for you" with B's description; A declines with a reason and B sees it; a second request approved runs and B accepts it. Run red. Red: not run before implementation (the spec was written after the web code, a deviation); first run `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log`: passed on its first run.

### Implementation

- [X] T039 [US2] Approval routing in `crates/thunderforge-server/src/sharing/admission.rs` (awaiting rows, in-flight count including awaiting) and `crates/thunderforge-server/src/sharing/approval.rs` (new): `approve`, `decline`, the 24 h lapse called from `image_generation/sweep.rs`; notices in `crates/thunderforge-server/src/sharing/notices.rs` (new) for `shared_request_waiting`; counters `approved|declined|lapsed|awaiting`.
- [X] T040 [US2] GraphQL in `crates/thunderforge-server/src/sharing/graphql.rs`: `pendingSharedRequests`, `approveSharedRequest`, `declineSharedRequest` (`@mcp images:share`), `updateConnectionShare` (rules, run mode); regenerate `schema.graphql` and `.sqlx/`; T036–T037 green.
- [X] T041 [P] [US2] Web: `apps/web/src/pages/user/connections/WaitingForYouSection.tsx` (new) on `ConnectionsPage.tsx`, the Edit action in `ConnectionSharesList.tsx`, the awaiting/declined/lapsed job states in `GenerateImageDialog.tsx`, and the `shared_request_waiting` notice text in the existing notices list (find its renderer by `prompt_viewed`).
- [X] T042 [US2] Run `pnpm e2e:shared-connections`: green; record. Result: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log`: 19 passed, 2 failed (limits, game-master: test-side, fixed in 984eb97b); own specs rerun `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-own.log` 3 passed (approval, game-master, share) + `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-limits.log` 1 passed.

**Checkpoint**: US1 and US2 together: the sharer can say no.

## Phase 5: User Story 3 - The sharer sets limits (P2)

**Goal**: a per-member daily cap, the target scope and sharer-first, enforced at admission and in the queue.

**Independent test**: spec's US3 test; SC-003, SC-004, SC-005.

### Tests first

- [X] T043 [P] [US3] In `crates/thunderforge-server/src/sharing/tests.rs`: cap 3: B's fourth request in the rolling day → `SHARE_DAILY_CAP` with `retryAfterSeconds`, recorded `share.cap`; declined/lapsed/interrupted ones do not count; A naming their own share is never capped by it; own-characters: B asking for a lore cover or another's actor → `SHARE_TARGET` naming what may be asked for; the Game Master is capped like any member; in a play-paused world a shared request is refused as spec 112 refuses any write, and approving waits (refused) until play resumes. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: cap test failed (a cancelled request still counted: `shared_requests.counts` not synced at `jobs::end`); paused-world test failed (no `approveSharedRequest`). Passed before implementation, already held by US1's admission: sharer never capped, own-characters `SHARE_TARGET`, GM capped. Green: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-green-us2-us6.log` + `/tmp/claude-1000/s/384480349013/scratchpad/s125b-green-paused.log`.
- [X] T044 [P] [US3] In `crates/thunderforge-server/src/sharing/tests.rs`, through the real claim: with sharer-first, A's own job admitted after B's queued shared job is claimed first, and a running shared job is never interrupted (SC-004); five members asking at once plus one asking three times: no member waits behind more than one job of each other member (SC-005, `max_in_flight_per_user` raised for the test). Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: the turns test failed (B claimed at [1,2,3], not [1,7,8]): turns counted position only, so a member who had already been served this round went again; fixed by counting each asker's jobs served this round (`queue::Candidate.served`, `try_claim`). Sharer-first and no-interrupt passed before implementation (US1's `queue::pick`).
- [X] T045 [P] [US3] Write `apps/web/e2e/shared-connections-limits.spec.ts` (US3 part): cap 1 and own characters only: B's second request is refused with when it resets; B asking for a lore cover is refused naming what may be asked for; the Generate dialog shows "Limit reached, resets at …" on the choice. Run red. Red: not run before implementation (the spec was written after the web code, a deviation); first run `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log`: failed: Generate is not offered while the only generator is at the member's limit (contracts/graphql.md: `available` needs an ONLINE choice), so the spec now reads the share's AT_LIMIT state and `resetsAt` from `imageGenerationStatus` and checks the button is absent; the dialog's limit words stay proved by `generatorChoice.test.ts`. **Owner, 2026-12-22:** Generate stays offered while any share is listed, and the dialog says why (`generate-image-unavailable`: "Limit reached, resets at …", "Paused by {sharer}"); the spec now opens the dialog for both. Tests first: server `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-available.log` (2 failed: `available` false) then `/tmp/claude-1000/s/384480349013/scratchpad/s125b-green-available.log`; web `/tmp/claude-1000/s/384480349013/scratchpad/s125c-red-web.log` (6 failed) then green.

### Implementation

- [X] T046 [US3] Wire cap and target scope into `crates/thunderforge-server/src/sharing/admission.rs` (cap counted under the admission lock from `shared_requests.counts`; own characters via `world_actor_claims` joined to the asker's `world_members` row) and the per-caller `AT_LIMIT`/`resetsAt` into `worldConnectionShares` and `imageGenerationStatus.generators`; keep `shared_requests.counts` in step with the job's `counts_against_limit` wherever a job ends (`jobs::end`, sweep, decline).
- [X] T047 [US3] Confirm `queue::pick` in `try_claim` honours sharer-first per share (T044 green); fix in `crates/thunderforge-server/src/image_generation/worker_routes.rs` if not.
- [X] T048 [P] [US3] Web: the rules form in `ShareConnectionDialog.tsx` (cap, targets, sharer first) and the AT_LIMIT / "Not for this picture" states in `GeneratorChoice.tsx`.

## Phase 6: User Story 4 - The sharer pauses or stops sharing (P2)

**Goal**: pause refuses new requests; stop, key revocation, account deletion or leaving the world ends the share and its queued jobs.

**Independent test**: spec's US4 test; contract rows C5–C8.

### Tests first

- [X] T049 [P] [US4] In `crates/thunderforge-server/src/sharing/tests.rs`: C5 (share stopped while `Ka`'s claim long-polls with B's job queued → the job ends `interrupted`/`sharing_stopped`, the claim hands nothing); C6 (paused: new request `SHARE_PAUSED` recorded `share.paused`; queued run; awaiting stay awaiting; resume works); C7 (revoking `Ka`, disabling A through spec 124's path, deleting A's account: every share ended `connection_revoked`, queued jobs `sharing_stopped`, running ones finish and B can still accept); C8 (A leaves W, A removed by the GM: share ended `sharer_left`); the live-share CHECK makes a raw `DELETE FROM users` of a sharer with a live share and no key fail. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: C5, C6, C7 failed (no `stopConnectionShare`/pause; deleting an account failed the `connection_shares` CHECK because the account cascade nulled the sharer before the key trigger ended the share; fixed in `users/deletion_pg.rs`). C8 and the raw-DELETE CHECK passed before implementation (T001's triggers).
- [X] T050 [P] [US4] Extend `apps/web/e2e/shared-connections-limits.spec.ts` (US4 part): pause → B refused "paused"; resume → works; stop with B's job queued → B sees "Sharing of this generator stopped before it got to your picture." Run red. Red: not run before implementation (the spec was written after the web code, a deviation); first run `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log`: failed with T045; a request to an offline generator is refused (`share.offline`), so the queued request is kept waiting by approval before the stop.

### Implementation

- [X] T051 [US4] Pause/resume (`updateConnectionShare(paused)`) and `stopConnectionShare` for the sharer in `crates/thunderforge-server/src/sharing/mod.rs` and `graphql.rs` (`@mcp images:share`), calling `sharing::end` and `state.image_generation.changed` on the ended jobs; count `shares{event}` including trigger-ended shares picked up by the sweep from `ended_at` (research D15); confirm the triggers from T001 cover C7/C8 (T049 green).
- [X] T052 [P] [US4] Web: Pause/Resume and Stop (with confirm) in `ConnectionSharesList.tsx`; the paused state in `GeneratorChoice.tsx` and `SharedGeneratorsCard.tsx`.

## Phase 7: User Story 5 - The Game Master decides whether sharing is allowed (P2)

**Goal**: sharing on by default; the GM turns it off (ending every share and telling sharers), sees and stops any share.

**Independent test**: spec's US5 test; contract rows C9, P5.

### Tests first

- [X] T053 [P] [US5] In `crates/thunderforge-server/src/sharing/tests.rs`: `setWorldConnectionSharing(false)` by a GM ends every share with W (`sharing_turned_off`), writes `share_stopped` notices, and `shareConnection` then refuses `SHARING_OFF`; a player calling it → `FORBIDDEN`; G stops A's share with `stopWorldConnectionShare` (`stopped_by_gm`, A notified); B and S stopping it with either field → `NOT_FOUND`, recorded (P5); through G's assistant `setWorldConnectionSharing` needs `connections:write` and is `game_master_only`. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: all four failed (no `setWorldConnectionSharing`/`stopWorldConnectionShare`).
- [X] T054 [P] [US5] Write `apps/web/e2e/shared-connections-game-master.spec.ts`: G turns sharing off on the world Connections page; A's share disappears, A has the notice, and A's share dialog lists W disabled with "The Game Master turned sharing off here"; G turns it back on and A can share again. Run red. Red: not run before implementation (the spec was written after the web code, a deviation); first run `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log`: failed: `uncheck` on the server-driven switch; clicked and awaited instead.

### Implementation

- [X] T055 [US5] `setWorldConnectionSharing` and `stopWorldConnectionShare` (one resolver with the sharer's stop, contracts/graphql.md) in `crates/thunderforge-server/src/sharing/graphql.rs` (`@mcp connections:write`), added to `game_master_only` in `crates/thunderforge-server/src/mcp/reach.rs`; `share_stopped` notices in `sharing/notices.rs`; `worldConnectionShares.allowed`.
- [X] T056 [P] [US5] Web: the sharing switch and per-share Stop for Game Masters in `SharedGeneratorsCard.tsx`; disabled worlds in `ShareConnectionDialog.tsx`; the `share_stopped` notice text.
- [X] T057 [US5] Run `pnpm e2e:shared-connections`: every own spec and neighbour green; record. Result: as T042 (one slice run covers both): every neighbour green in the slice run, every own spec green on rerun.

## Phase 8: User Story 6 - Room for other kinds of connection (P3)

**Goal**: a kind opts in by declaration only; one that does not is never shareable.

**Independent test**: spec's US6 test.

### Tests first

- [X] T058 [P] [US6] In `crates/thunderforge-server/src/sharing/tests.rs`: a `#[cfg(test)]` kind `test_echo` registered in `sharing/kinds.rs` (its subjects are `shared_requests` rows only) is shared, admitted, capped, approved, paused and stopped through the same functions with no other change; a kind absent from the registry (e.g. `dndbeyond`) is refused `NOT_SHAREABLE` on `shareConnection` through GraphQL and the assistant. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-us2-us6.log`: the declared-kind test failed (`test_echo` refused `NOT_SHAREABLE`: no generic admission); the opt-out test passed before implementation.
- [X] T059 [P] [US6] In `apps/web/src/pages/user/connections/ConnectionCard.test.tsx` (new or extended): a kind with a `shareable` declaration renders the share control; one without renders none. Run red. Red: `/tmp/claude-1000/s/384480349013/scratchpad/s125b-red-T059.log`: 1 failed (no `connections-shareable-<anchor>`), 2 passed.

### Implementation

- [X] T060 [US6] Make anything T058/T059 found kind-specific generic (in `crates/thunderforge-server/src/sharing/*` and `apps/web/src/pages/user/connections/ConnectionCard.tsx`), so the share control and the rules come from the declaration alone.

## Phase 9: Polish & Cross-Cutting

- [X] T061 [P] Write the ADR `docs/adrs/<yyyymmdd>-<next free number>-shared_generators.md` (the ownership change, D1/D5) and add a one-line note to spec 112 FR-005 (`specs/112-image-generation/spec.md`) and spec 124 FR-001 (`specs/124-account-connections-hardening/spec.md`) pointing to spec 125 FR-002; add the sharing rows to `specs/124-account-connections-hardening/contracts/connection-paths.md` referencing `contracts/sharing-paths.md`.
- [X] T062 [P] Docs: "Sharing your generator with a world" (what is shared and what is not; that the sharer's computer receives the description, OD1; approval; limits; the Game Master's switch) in `docs/guides/local-ai-suite.md`; the two counters in `docs/guides/telemetry.md`; the `images:share` scope in `docs/guides/ai-assistants.md`.
- [X] T063 Run `pnpm e2e:which --diff` against main and add any neighbour it names to the slice in `scripts/e2e/slices.json`; run `make lint` and `pnpm -F @thunderforge/web exec tsc --noEmit`. Done: `e2e:which --diff=main` named accounts, connections, image-generation, instance, play-pause, shared-connections, worlds; `useConnectionShares.ts` and `shareable.ts` added to the shared-connections slice's paths (`mcp/reach.rs` and the `.sqlx/` files stay uncovered by any slice: proved by the lib tests). `make lint` green (`/tmp/claude-1000/s/384480349013/scratchpad/s125b-lint.log`), `tsc -b --noEmit` clean.
- [ ] T064 Batch-end gate (main session only, once, on the joined branch): the migration and `schema.graphql` are cross-cutting, so run `make ci`, the full server tests (`make test-rust STACK=checkout`) and the full e2e suite once, per the shared-RAM rule (≤ 2 workers while other jobs run); record results here. Result: subagent part on branch `125-rest` (the main session's full gate still owed): `make ci` green (`/tmp/claude-1000/s/384480349013/scratchpad/s125b-ci.log`); server lib tests `sharing:: image_generation:: mcp:: play_pause_surface scopes connection_refusals` 267 passed, 0 failed (`/tmp/claude-1000/s/384480349013/scratchpad/s125b-gate-lib.log`); e2e (THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1, one shard): shared-connections slice 21 tests green across `/tmp/claude-1000/s/384480349013/scratchpad/s125b-e2e-slice.log` and its reruns, image-generation 29 passed, connections 22 passed, neighbours account-standing 2, library-account-deletion 2, world-connections 7 passed (`/tmp/claude-1000/s/384480349013/scratchpad/s125b-gate-e2e.log`). Not run: the full `make test-rust STACK=checkout` and the full e2e suite; slices instance, play-pause, worlds, accounts beyond the two specs above.
- [ ] T065 Walk `quickstart.md`'s scenarios by hand in the dev stack (`pnpm dev`, dev engine), including on a phone width for the Generate dialog and the world Connections page; note anything found.

## Dependencies

- Phase 1 → Phase 2 → stories. T001 blocks everything database; T008 blocks T025; T016 blocks every `@mcp` test.
- US1 (Phase 3) is the base of every other story (admission, claim, surfaces).
- US2 depends on US1. US3, US4, US5 depend on US1 and are independent of each other and of US2 (they touch different functions; share files `sharing/tests.rs` and `ShareConnectionDialog.tsx`, so serialise edits to those).
- US6 depends on US1 (and is best done after US2–US5, so it proves every rule).
- Polish after the stories it documents; T064 last.

## Parallel examples

- Phase 2: T006, T007, T012, T013, T015 are independent files; write them together, then T008, T014, T016.
- US1: T018, T019, T020, T021, T022 together (tests); then T030, T031 beside T023–T028.
- US3 / US4 / US5 test tasks (T043–T045, T049–T050, T053–T054) can be written in parallel once US1 is green.

## Implementation strategy

1. MVP: Phases 1–3 (US1): share at once, use, provenance, spec 124 intact. Prove with T035.
2. Add US2 (approval), the owner's second P1.
3. US3, US4, US5 in any order; each ends with the slice.
4. US6 last, as the proof that the facility is generic.
5. Polish and the batch-end gate.

## Counts

| Phase | Tasks |
|---|---|
| Setup | 4 (T001–T004) |
| Foundational | 13 (T005–T017) |
| US1 | 18 (T018–T035) |
| US2 | 7 (T036–T042) |
| US3 | 6 (T043–T048) |
| US4 | 4 (T049–T052) |
| US5 | 5 (T053–T057) |
| US6 | 3 (T058–T060) |
| Polish | 5 (T061–T065) |
| **Total** | **65** |
