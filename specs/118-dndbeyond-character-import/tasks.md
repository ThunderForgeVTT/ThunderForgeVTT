---

description: "Task list for spec 118, D&D Beyond character import and assistant actor management"
---

# Tasks: D&D Beyond Character Import and Assistant Actor Management

**Input**: Design documents from `/specs/118-dndbeyond-character-import/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/graphql.md, quickstart.md

**Tests**: TDD was asked for. In each story the tests come first and must fail before the code that passes them.

**Organization**: by user story, in priority order. Server paths are under `crates/thunderforge-server/`, web paths under `apps/web/`.

**Status (2026-12-18)**: server tasks are ticked on a passing run of
`make test-rust STACK=checkout ARGS="-p thunderforge-server --lib -- dndbeyond::
secret_sealer user_credentials db_role settings::registry settings::feature_cards
settings::features sheet_import mutations_sheet_import mutations_staged_content
users:: mutations_actor_delete mcp_surface play_pause_surface player_leak
import_link mcp::reach"` (180 passed), the app crate's tool count (167) and the
dnd5e pack tests (37 passed). Web tasks pass tsc, eslint and vitest; they get
ticked with their e2e. Deferred: T030 (needs the owner's local corpus, never
committed) and FR-027 "import as a new actor".

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup (Shared Infrastructure)

- [X] T001 Declare `feature.dndbeyond_import` (Bool, default false, group Features) in `crates/thunderforge-server/src/settings/registry/declarations.rs`, list it in `FEATURES` in `crates/thunderforge-server/src/settings/features.rs` (not public), add a `FeatureCard` (id `dndbeyond-import`, needs `sheet-import`, description naming D&D Beyond's terms) in `crates/thunderforge-server/src/settings/feature_cards.rs`, and export `FEATURE_DNDBEYOND_IMPORT` in `apps/web/src/api/featureFlags.ts`
- [X] T002 Write the migration pair `crates/thunderforge-server/migrations/<version>_dndbeyond_import.{up,down}.sql` per data-model.md: `dndbeyond_connections`, `user_credentials` with ENABLE/FORCE RLS, policy and the conditional restricted role, `dndbeyond_import_jobs`, `world_actors.dndbeyond_link`, `actor_imports.{source,dndbeyond_character_id,assistant_connection_id}`, `assistant_import_links.{kind,actor_id}`
- [X] T003 Add the `dndbeyond-import` slice to `scripts/e2e/slices.json` (own `dndbeyond-import-`, neighbours from plan.md with their seams, paths), the `e2e:dndbeyond-import` scripts in `package.json`; `node scripts/check-e2e-slices.mjs` must pass
- [X] T004 Write the stand-in `scripts/dndbeyond-stub.mjs` (serves `/sheet-pdfs/<user>_<id>.pdf` from `packs/systems/dnd5e/sheet/tests/fixtures/`, 403 XML for unknown, `/_control` to require a cookie, answer HTML, stall, or redirect off-host) and spawn it per shard in `scripts/e2e-parallel.mjs`, passing `THUNDERFORGE_DNDBEYOND_TEST_ORIGIN` to the backend

---

## Phase 2: Foundational (Blocking Prerequisites)

- [X] T005 [P] Tests first, then the link parser in `crates/thunderforge-server/src/dndbeyond/link.rs` (+ `link_tests.rs`): character links with or without `www.`, slug, query, fragment; direct sheet links; refusals of every other shape; canonical form; sheet URL from username and id
- [X] T006 [P] Tests first, then the guarded fetch in `crates/thunderforge-server/src/dndbeyond/fetch.rs` (+ `fetch_tests.rs`): exact host and path, `https` only, redirects followed by hand at most 3 times and only onto the allowed shape, private/loopback/link-local addresses refused after resolution and the request pinned to checked addresses, body capped at the size bound plus one, 10 s connect and 20 s total timeouts, PDF magic and content type checked, optional cookie only to the allowed host, the debug-only test origin; tests against a local hostile server
- [X] T007 [P] Tests first, then the `SecretSealer` port and its `MbrSealer` adapter over `mbr-seal` v0.3.0 (by tag; `RecordBinding { table: "user_credentials", id: <kind>, tenant: Some(&user_id), schema_version: 1 }`) in `crates/thunderforge-server/src/secret_sealer.rs` (+ `secret_sealer_tests.rs`): the master key from `KeyRing::from_env()` (`MASTER_KEY`/`MASTER_KEY_FILE`/`MASTER_KEY_BASE64` + versions); tests for round trip, binding mismatch (other user, other kind, other table), tamper, malformed blob, unknown key version, rewrap to a new version; `crypto.rs` untouched
- [X] T008 Tests first, then `crates/thunderforge-server/src/user_credentials.rs` (+ `user_credentials_tests.rs`): values as `mbr_seal::SecretString`, `begin_as` (transaction, `set_config('app.current_user_id', .., true)`; kept local, research R7), save/meta/use/refuse/delete each also naming the owner in `WHERE`; the cross-user RLS test under `SET LOCAL ROLE` to a non-superuser probe role (A cannot read, update or delete B's row; no setting reads nothing); the start-up warning when the server's role is a superuser or has `BYPASSRLS` in `crates/thunderforge-server/src/db_role.rs`, called from `apps/thunderforge/src/main.rs`
- [X] T009 Tests first, then job rows and moves in `crates/thunderforge-server/src/dndbeyond/jobs.rs` (+ `jobs_tests.rs`): insert with limits (3 open, 10 per hour), conditional moves, claim with `FOR UPDATE SKIP LOCKED` (two concurrent claims take different jobs), cancel, expiry, the Hub of watch channels and wake in `crates/thunderforge-server/src/dndbeyond/mod.rs`, `AppState.dndbeyond` in `crates/thunderforge-server/src/state.rs`
- [X] T010 Run `make sqlx-prepare` and commit `.sqlx/` for every new query; `node scripts/check-sqlx-offline.mjs` passes

**Checkpoint**: the parser, fetch, envelope, credential store and job table are proved alone.

---

## Phase 3: User Story 3 - Keep a D&D Beyond username on Connections (P1)

**Goal**: save, change and remove a username; export and deletion cover it.

**Independent Test**: save, change, remove; export shows it; account deletion removes it.

- [X] T011 [P] [US3] Tests in `crates/thunderforge-server/src/dndbeyond/graphql_tests.rs`: `setDndBeyondUsername` validates, `myDndBeyondConnection` returns only the caller's, `removeDndBeyondConnection` deletes the session too, flag off refuses
- [X] T012 [US3] Connection reads/writes in `crates/thunderforge-server/src/dndbeyond/connection.rs` and the GraphQL in `crates/thunderforge-server/src/dndbeyond/graphql.rs`, merged into the schema in `crates/thunderforge-server/src/graphql.rs`; classify the four connection operations NOT_EXPOSED in `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`
- [X] T013 [US3] Data export carries the username and session metadata (never the value) in `crates/thunderforge-server/src/users/export_content.rs` and `crates/thunderforge-server/src/users/mod.rs`, with a test in `crates/thunderforge-server/src/users/sheet_data_tests.rs`
- [ ] T014 [P] [US3] Web: `apps/web/src/api/dndBeyond.ts` (connection calls), `apps/web/src/hooks/useDndBeyondConnection.ts`, `apps/web/src/pages/user/connections/DndBeyondSection.tsx`, a kind in `apps/web/src/pages/user/connections/kinds.ts` (anchor `dndbeyond`, no legacy path) with `apps/web/src/pages/user/connections/kinds.test.ts` updated
- [ ] T015 [US3] e2e `apps/web/e2e/dndbeyond-import-connection.spec.ts`: save, change, remove at desktop and 375 px; section absent with the flag off

---

## Phase 4: User Story 1 - Bring a character in from its D&D Beyond link (P1) 🎯 MVP

**Goal**: paste a link; a job downloads, parses and waits for review; accept applies.

**Independent Test**: link import against the stand-in, every state seen live, accept writes a version recorded as from a link.

- [X] T016 [P] [US1] Tests in `crates/thunderforge-server/src/dndbeyond/worker_tests.rs`: a queued job reaches READY_FOR_REVIEW with a review; NOT_FOUND, NOT_A_PDF, TOO_LARGE, TIMED_OUT, NOT_A_SHEET end FAILED with reasons; accept with the right plan hash ends DONE with an `actor_imports` row `source = dndbeyond`; a wrong hash refuses PLAN_CHANGED; cancel discards the file; sweep expires and fails silent jobs
- [X] T017 [US1] Worker in `crates/thunderforge-server/src/dndbeyond/worker.rs`: claim, download (T006), store the pending file, read natively and plan (`sheet_import::apply::read_natively`, `preview::plan_for`), store reading and plan hash; on `importing` create the actor first when the job imports as a new actor (GM only, FR-027, FR-065) and delete it again if the apply fails, then call `apply_sheet_import_impl` with the stored bytes; heartbeats; `Hub::changed` on every move; sweep in `crates/thunderforge-server/src/dndbeyond/sweep.rs`; spawn both from `apps/thunderforge/src/main.rs`
- [X] T018 [US1] Extend spec 048's apply for a job: `ApplyInput.{source, clear_description, assistant_connection_id}` and the new `actor_imports` columns in `crates/thunderforge-server/src/sheet_import/apply.rs`, `records.rs`, and the GraphQL record in `crates/thunderforge-server/src/graphql/mutations_sheet_import.rs`
- [X] T019 [US1] GraphQL in `crates/thunderforge-server/src/dndbeyond/graphql.rs`: `startDndBeyondImport`, `dndBeyondImportJob`, `dndBeyondImportReview`, `acceptDndBeyondImport`, `cancelDndBeyondImport`, `actorDndBeyondImportJobs`, and the subscription `dndBeyondImportJobUpdated` in `crates/thunderforge-server/src/graphql/subscriptions.rs`; tests in `graphql_tests.rs` for rate limit, open-job limit, NO_USERNAME, flag off, and that another user cannot read or follow a job
- [X] T020 [US1] Telemetry in `crates/thunderforge-server/src/dndbeyond/telemetry.rs` (outcome, reason, state durations; nothing personal) with a test that the attributes are on the allow-list
- [ ] T021 [P] [US1] Web plumbing: job calls in `apps/web/src/api/dndBeyond.ts`, `subscribeToDndBeyondImportJob` in `apps/web/src/engine/world/sync/subscriptionClient.ts`, the job store `apps/web/src/services/dndBeyondImportJobs.ts` (+ `__tests__/dndBeyondImportJobs.test.ts`), `apps/web/src/hooks/useDndBeyondImportJob.ts` with fetch fallback on reconnect
- [ ] T022 [US1] Web UI: `apps/web/src/pages/world/actor/import/DndBeyondLinkPanel.tsx` and `JobProgress.tsx`, wired into `apps/web/src/pages/world/actor/import/SheetImportPage.tsx` beside the file picker; the review is the existing one, fed from the job; accept and cancel go through the store; for a GM, an "Import from D&D Beyond" entry on the world's actor list that targets a chosen actor or a new one (FR-027); `ImportHistory.tsx` shows "from D&D Beyond" for link imports (FR-083)
- [ ] T023 [US1] e2e `apps/web/e2e/dndbeyond-import-link.spec.ts`: no username → pointer to Connections; a link → every state → review → accept → history says D&D Beyond; a failed job (unknown character) and a cancelled job write nothing

---

## Phase 5: User Story 2 - Fill a placeholder actor (P1)

**Goal**: name and description decisions; claim unchanged; rollback restores.

**Independent Test**: on a claimed placeholder with pictures, import with "type a name" and "clear description"; rollback restores both.

- [X] T024 [P] [US2] Tests in `crates/thunderforge-server/src/sheet_import/apply_tests.rs` and `rollback_tests.rs`: `clear_description` clears and the snapshot carries `description`; rollback restores it; an old snapshot without it leaves it alone; pictures and claim are untouched; staged content is under the claimant's name when a GM imports
- [X] T025 [US2] `ActorState.description` (serde default) in `crates/thunderforge-server/src/sheet_import/snapshot.rs`, write and restore in `apply.rs` and `rollback.rs`; staging under the claimant in `apply.rs` if not already so
- [ ] T026 [US2] Web: `apps/web/src/pages/world/actor/import/PlaceholderDecisions.tsx` (name: keep / sheet's / type, sent as an `identity.name` correction; description: keep / clear), used by both the file and the job reviews in `SheetImportPage.tsx`
- [ ] T027 [US2] e2e `apps/web/e2e/dndbeyond-import-placeholder.spec.ts`: a claimed placeholder "ex" with a portrait; import, type a name, clear the description; claim and pictures unchanged; GM rollback restores the placeholder

---

## Phase 6: User Story 4 - The whole sheet arrives (P2)

- [X] T028 [P] [US4] Test in `packs/systems/dnd5e/server/src/sheet_import_tests.rs` that `persona.appearance` maps to `trait_data.appearance`; and a corpus test that every read leaf lands on the actor, its content or its notes (FR-035)
- [X] T029 [US4] Declare `trait_data.appearance` and map `persona.appearance` in `packs/systems/dnd5e/system.json`; show it on the 5e sheet in `packs/systems/dnd5e/web/src/sheet/`
- [ ] T030 [US4] Run `measure_corpus` over the owner's export locally (never committed) and record the per-field result in research.md R2; add a synthetic 2024-layout fixture to `packs/systems/dnd5e/sheet/tests/fixtures/gen.rs` covering what the run showed (FR-030)

---

## Phase 7: User Story 7 - The actor's link and resync (P2)

- [X] T031 [P] [US7] Tests in `crates/thunderforge-server/src/graphql/mutations_actors_tests.rs` (or a new `dndbeyond/actor_link_tests.rs`): `setActorDndBeyondLink` for GM, holder, and refusal for others and bad links; an applied link import sets it; `startDndBeyondImport` with no link uses the actor's, NO_LINK without one
- [X] T032 [US7] `dndbeyond_link` on `WorldActor` (model, queries, GraphQL field) and `setActorDndBeyondLink` in `crates/thunderforge-server/src/graphql/mutations_actors.rs`; set on apply in `crates/thunderforge-server/src/dndbeyond/worker.rs`
- [ ] T033 [US7] Web: the link field and **Resync from D&D Beyond** on the actor's settings (`apps/web/src/pages/world/actor/`), opening the import page on a resync job
- [ ] T034 [US7] e2e `apps/web/e2e/dndbeyond-import-resync.spec.ts`: link shown after import; the stand-in sheet changes; Resync shows differences only; clearing the link removes Resync

---

## Phase 8: User Stories 5 and 6 - Assistant tools (P2, P3)

- [X] T035 [P] [US5] Tests in `crates/thunderforge-server/src/dndbeyond/graphql_tests.rs`: an assistant call (with `McpCall`) applies with the plan hash; a player's assistant on another's or an unclaimed actor is refused NOT_ALLOWED; the import record names the assistant; the actor is tagged AI-assisted
- [X] T036 [US5] `@mcp` tags per contracts/graphql.md on the job operations and `setActorDndBeyondLink`; FR-061a check in `acceptDndBeyondImport`
- [X] T037 [US5] `assistantSheetImportLink(actorId)` in `crates/thunderforge-server/src/mcp/import_link.rs` and its GraphQL, with tests in `import_link_tests.rs`; the import page redeems `?link=` in `apps/web/src/pages/world/actor/import/SheetImportPage.tsx`
- [X] T038 [P] [US6] Tests in `crates/thunderforge-server/src/graphql/mutations_actors_tests.rs`: `deleteActor` GM-only, deletes tokens and announces; assistant call refused for a claimed or held actor; player refused
- [X] T039 [US6] `deleteActor` in `crates/thunderforge-server/src/graphql/mutations_actors.rs` (tokens, actor, events 31 `deleted` and token deletions), `@mcp content:delete`; web Delete with confirmation on the actor screen and handling of `action: "deleted"` in `apps/web/src/engine/world/sync/actorAccess.ts`
- [X] T040 [US6] Tag `setActorVisibleToPlayers`, `setActorArtLocked`, `setActorAvailability`, `setPlayerCharacterBinding` (`characters:write`) and `actorImports` (`world:read`); remove them from `NOT_EXPOSED`; update the tool count and the player-leak sweep in `crates/thunderforge-server/src/mcp/` tests and the play-pause surface tables in `crates/thunderforge-server/src/graphql/play_pause_surface_tables.rs`
- [ ] T041 [US6] e2e `apps/web/e2e/dndbeyond-import-assistant.spec.ts` through a test assistant connection: start, read, apply; set a link; delete an unheld actor; refused on a claimed one; GM deletes in the UI with a confirmation

---

## Phase 9: User Story 8 - A private character with a session (P3)

- [X] T042 [P] [US8] Tests in `crates/thunderforge-server/src/dndbeyond/graphql_tests.rs` and `worker_tests.rs`: `setDndBeyondSession` returns only metadata; a fetch refused without the cookie retries once with it; a 401/403 with it fails SESSION_EXPIRED, marks it refused, and does not retry; a tracing capture around save and fetch never contains the value; export carries metadata only
- [X] T043 [US8] Session save/remove GraphQL (write-only) and use in the worker through `user_credentials` and `fetch`; session telemetry counts by outcome only (saved, removed, used, refused) in `crates/thunderforge-server/src/dndbeyond/telemetry.rs` (FR-124)
- [ ] T044 [US8] Web: the session form in `DndBeyondSection.tsx` with the plain warning (full sign-in, how to remove, expires), shows last 4, saved, refused
- [ ] T045 [US8] e2e `apps/web/e2e/dndbeyond-import-session.spec.ts`: the stand-in requires a cookie; import works after saving; expiry gives the reason; removal deletes it

---

## Phase 10: Polish & Cross-Cutting Concerns

- [X] T046 [P] User guide `docs/guides/dndbeyond-import.md` (link import, resync, session, terms, privacy) and a line in `docs/guides/telemetry.md` for the new counts
- [X] T047 [P] Update ADR-125 (`docs/adrs/20261218-125-third_party_credentials.md`) with what spec 118 shipped: `mbr-seal` as the sealer, the split-out role change; a `MASTER_KEY` line in `.env.example` and the self-hosting guide
- [X] T048 Regenerate `apps/thunderforge/schema.graphql` and any checked GraphQL operation lists (`scripts/check-graphql-contract.mjs`)
- [ ] T049 Run `pnpm verify` and fix what it reports in this feature's code only
- [ ] T050 Proof: run `pnpm e2e:dndbeyond-import` alone with `--record-durations`, grep for ✘, and record the result and wall time here

---

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. US3 (username) before US1 (needs it). US2 and US7 need US1's job. US5/US6 need US1 and US7 for their tools. US8 needs US3 and US1. US4 is independent of the others after Phase 2.
- Inside each story: tests, then server, then web, then e2e.

## Parallel Example

- Phase 2: T005, T006, T007 touch different files and can go together; T008 needs T002 and T007; T009 needs T002.
- US1: T016 and T021 together; T017 after T009.

## Implementation Strategy

MVP is US3 + US1: a username and a link import with a review. Then US2 (the owner's pilot), US7, US4, the assistant stories, and US8 last, since it carries the most sensitive data.

## Phase 11: Convergence

- [X] T051 Tests first: a pure `shownGroups(kinds, groups, flags)` in `apps/web/src/pages/user/connections/shown.ts` (+ `shown.test.ts`) that keeps only kinds whose flag is on, in registry order, under their declared group, and drops empty groups; the test adds a fake kind to a fake registry and sees it shown, and hidden with its flag off, per SC-012 (missing)
- [X] T052 Extend the registry in `apps/web/src/pages/user/connections/kinds.ts`: each kind gains `group` and `holds` (public identifier, credential, or link to an assistant or worker); a `CONNECTION_GROUPS` list (assistants, AI worker, accounts at other services) with label and one sentence; update `kinds.test.ts`, per FR-130 and FR-131 (partial)
- [X] T053 A status hook `useReportConnection` and the card shell `ConnectionCard.tsx` in `apps/web/src/pages/user/connections/`: the card draws label, description, a "holds" line, a `StatusBadge` (connected, not set, needs attention, or checking until the panel reports) and one primary action that moves focus to the control it names, per FR-134 and FR-135 (missing)
- [X] T054 Redraw `apps/web/src/pages/user/ConnectionsPage.tsx` from `shownGroups`: a heading per shown group, its kinds as parchment cards (spec 115's `Card` and `StatusBadge`), keeping each kind's fragment, heading id and focus-on-arrival, the switched-off notice and the none-offered state, per FR-132, FR-137 and FR-138 (missing)
- [X] T055 Each panel reports its status and primary action from data it already loads: `AssistantsSection.tsx` (connected when any assistant is), `LocalAiSuitesSection.tsx` (connected when any suite is paired), `DndBeyondSection.tsx` (not set without a username; needs attention when a saved sign-in was refused; connected otherwise), per FR-134, FR-135 and US9/AC3 (missing)
- [X] T056 Credential wording on the D&D Beyond card: what the sign-in grants, said before saving; only set, when and a masked hint shown; checked against ADR-125, per FR-136 (partial)
- [X] T057 e2e: update `apps/web/e2e/connections-page.spec.ts` for the grouped cards (each shown kind has a status and one primary action, desktop and 375 px) and assert the D&D Beyond card is absent with its flag off in `apps/web/e2e/dndbeyond-import-connection.spec.ts`; adjust `assistants-connect.spec.ts`, `image-generation-local-ai.spec.ts` and `image-generation-flag.spec.ts` only where their selectors moved, per US9/AC1, US9/AC2, US9/AC4 and SC-014 (missing)
- [X] T058 Layout tier: turn on `feature.dndbeyond_import` for `/settings/connections` in `apps/web/e2e-layout/routes.ts` and give the mock a D&D Beyond connection, so the redesigned page is measured with all three groups, per FR-139 and SC-013 (partial)
- [X] T059 One bounded screenshot pass of `/settings/connections` at desktop and 375 px (impeccable, Operate mode); fix what it shows in one batch, per FR-137 and US9/AC5 (missing)
- [X] T061 Bring `docs/guides/ai-assistants.md`, `docs/guides/local-ai-suite.md` and `docs/guides/dndbeyond-import.md` in line with the grouped Connections page where they describe it, per Constitution IV (missing)
- [ ] T060 Gate: the e2e files T057 touches, one at a time; the layout suite for the settings pages; then T050 and T049, per FR-139 and SC-013 (missing)
