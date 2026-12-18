---
description: "Tasks for spec 112: generating images on your own GPU"
---

# Tasks: Generating Images on Your Own GPU

**Input**: Design documents from `/specs/112-image-generation/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/graphql.md, contracts/worker-protocol.md, quickstart.md

**Blocked on spec 111**: nothing here starts until `111-assistant-image-assets`
has landed on main (T001). This feature extends its `image_upload_tickets`
and its `PUT /api/image-uploads/{ticket}` route, and uses its
`setSceneBackground` path.

**Tests**: included. The spec gives an Independent Test per story, the
constitution (VI) requires the feature's own e2e slice, and the owner works
test-first on core logic. Server tests write first and fail first.

`S` = `crates/thunderforge-server/src`; `IG` = `crates/thunderforge-imagegen`;
`LA` = `apps/thunderforge-local-ai`; `W` = `apps/web/src`; `E` = `apps/web/e2e`.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

**Purpose**: Gate on spec 111, record the decision, scaffold the crate and app, register the slice.

- [X] T001 Confirm spec 111 is on main (`git log main --oneline | grep "Spec 111"`, `image_upload_tickets` migration present in `S/../migrations/`); rebase `112-image-generation` onto main. Stop here if it is not.
- [X] T002 Propose the generic half of `IG` (port, ComfyUI and `mem` adapters, workflow loader) upstream as `mbr-imagegen`: `SendMessage` to a running `mbround18-crates` session if `ListAgents` shows one, else write `~/development/mbround18-crates/specs/inbox/2026-12-17-mbr-imagegen.md` (problem, API, consuming call site, acceptance criteria, not blocking); tell the owner what was sent (research R14)
- [X] T003 [P] Write `docs/adrs/20261217-123-image_generation_local_worker.md` (renumber if 123 is taken on main): local AI suite with an outbound worker, worker keys, no shared worker, candidate-then-accept, and the worker's no-telemetry exception to Principle VII (research R1-R4, R13)
- [x] T004 (approved 2026-12-17: constitution 1.7.0 scopes Principle VII; this branch) Ask the owner to approve a constitution amendment through `/speckit-constitution` (PATCH or MINOR): Principle VII's "every build" scoped to what the project or an operator runs, so a program a person runs on their own machine that sends nothing of its own, and whose outcomes the server already counts, complies; until it is approved and merged, the local AI suite's worker does not ship (analyze C1)
- [X] T005 [P] Create library crate `IG/` (`Cargo.toml` with features `comfyui` (default) and `mem`; `src/lib.rs` re-exports) and add it to the workspace `Cargo.toml` members
- [X] T006 [P] Create binary crate `LA/` (`Cargo.toml`, `src/main.rs` with clap `run`/`check` stubs) and add it to the workspace; run `node scripts/check-layout.mjs`
- [X] T007 [P] Add slice `image-generation` to `scripts/e2e/slices.json` (own prefix `image-generation-`; neighbours `actor-art.spec.ts`, `lore-book.spec.ts`, `scene-levels.spec.ts`, `instance-feature-flags.spec.ts`, `play-pause.spec.ts`, `assistants-write.spec.ts`, `assistants-connect.spec.ts` with their seams from plan.md; `paths` from plan.md's Slice paragraph) and `e2e:image-generation` / `e2e:image-generation:integration` to the root `package.json`; `pnpm verify`'s e2e-slices check must pass

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The job, the key, the worker protocol and the in-process test worker that every story stands on.

**⚠️ CRITICAL**: no user story work begins until this phase is complete.

### The port and the worker loop (`IG`)

- [X] T008 [P] Port types and trait in `IG/src/lib.rs`: `ImageGenerator`, `GenerateRequest`, `GeneratedImage`, `GeneratorInfo`, `GenerateError` with `code()` mapping to the fail route's codes (contracts/worker-protocol.md §2)
- [X] T009 [P] Write failing tests then implement `IG/src/workflow.rs`: parse API-format workflow, locate whole-value `$prompt`/`$negative_prompt`/`$seed`/`$width`/`$height`, substitute typed values in the parsed tree, SHA-256 fingerprint, load-time refusals (no `$prompt`, not API format, zero or several `SaveImage` without an output node); a prompt containing `"`, `}` and `$seed` must not change the tree's shape
- [X] T010 [P] Implement `IG/src/mem.rs` `MemGenerator` (fixed PNG; slow, failing, out-of-memory and unreachable switches; honours cancellation)
- [X] T011 [P] Worker route request/response types in `IG/src/protocol.rs` (`Hello` with `capabilities`, `ClaimedJob` with `kind`, `Progress`, `ProgressAnswer { cancel }`, `Fail { code, message }`) per contracts/worker-protocol.md §1
- [X] T012 Write failing tests (against a fake server router) then implement `IG/src/worker.rs` `run(server, key, generator)`: hello → claim long-poll → generate with 3 s beats and cancellation → `PUT` with `X-Seed-Used` or `fail` → claim again; stop on `401`; back off 1 s→30 s on network errors and log once per streak; never log the prompt unless asked

### The server's store and settings

- [X] T013 Migration `S/../migrations/2026121710000200_image_generation.{up,down}.sql`: `local_ai_keys`, `image_generation_jobs` (columns, CHECKs, indexes per data-model.md), widen `image_upload_tickets.target_kind` CHECK with `generation`; down deletes generation tickets first. Then `cargo sqlx prepare`
- [X] T014 [P] `Kind::Int { min, max }` and `Validator::IntRange` in `S/settings/registry.rs`, with registry tests and the admin settings form rendering a number field (`W/pages/admin/components/InstanceSettingsPanel.tsx`)
- [X] T015 Declare `feature.image_generation` (default false, `public: false`) and the "Image generation" group (`imagegen.timeout_seconds`, `imagegen.max_in_flight_per_user`, `imagegen.daily_per_user`, `imagegen.daily_per_instance`, `imagegen.refused_terms`) in `S/settings/registry/declarations.rs`; add the flag to `FEATURES` in `S/settings/features.rs`; add the variables to `.env.example`
- [X] T016 [P] Export `FEATURE_IMAGE_GENERATION` from `W/api/featureFlags.ts`

### Keys, admission, worker routes, candidates

- [X] T017 Write failing tests then implement `S/image_generation/worker_keys.rs`: create (32 random bytes, `tfai_` + base64url, shown once, SHA-256 stored, at most 5 unrevoked, refused while the flag is off), list, revoke (running jobs on it → `interrupted`), bearer extractor that accepts only a known unrevoked key and touches `last_seen_at`
- [X] T018 Write failing tests then implement `S/image_generation/targets.rs`: per kind, exactly the target's upload check (`authorize_lore_image_upload`, `require_actor_imagery` incl. `ImageryRefusal::WorldSettingOff`, `require_gm_unpaused`, `require_world_member` + `refuse_scene_if_paused_pg`) and the extra Game Master check only for the scene `background` role; default shape and size limit per kind/role. Tests: a player's own character allowed, withheld player art refused, a player on a lore entry they cannot edit refused
- [X] T019 Write failing tests then implement `S/image_generation/admission.rs`: order flag → target → prompt rules and refused terms → requester's connected key (`NO_GENERATOR_CONNECTED` with the "connect your local AI suite" message) → limits and `INSERT ... SELECT ... WHERE` as `waiting` (`GENERATOR_BUSY`, `ALREADY_GENERATING` with `retryAfterSeconds`, `DAILY_LIMIT`); tests for empty, 2 001-character and refused-term descriptions and a 1 001-character "leave out" (`PROMPT_INVALID`, `PROMPT_REFUSED`); nothing stored on any refusal; two concurrent admissions cannot both take the last slot
- [X] T020 Implement presence and wake in `S/image_generation/mod.rs`: `Notify` per key, per-job `watch` channel, "connected" = seen within 45 s; add the module to `S/lib.rs` and state wiring in `S/state.rs`
- [X] T021 Write failing tests then implement `S/image_generation/worker_routes.rs` (`/api/local-ai/hello`, `/claim`, `/jobs/{id}/progress`, `/jobs/{id}/fail`): claim with `FOR UPDATE SKIP LOCKED` only for the key owner's jobs and under capacity, record key name/model/fingerprint on the job, issue the generation ticket, hold no pool connection while waiting, one claim per key at a time (`429`), `503 FEATURE_OFF` while off; mount outside the signed-in layer in `apps/thunderforge/src/main.rs`; traces use the route template only. Tests also prove FR-006's timings: a waiting claim returns within 1 s of an admission made on the same process and within 1 s (its once-a-second look) of one made through another router on the same database, and a cancel reaches the worker's next beat
- [X] T022 Write failing tests then implement `S/image_generation/candidate.rs` and the `generation` kind in `S/image_upload_tickets.rs`: validate/transcode with the job target's rules, store under `generated/<job id>`, set `finished` with 24 h expiry and `seed_used`; `410 JOB_ENDED` when not `running` or held by another key; `413`/`415`/`422` end the job as `failed` (`unusable_picture`)
- [X] T023 Write failing tests then implement `S/image_generation/sweep.rs` on `background::spawn_periodic` (5 s): unclaimed `waiting` > 30 s and silent `running` > 30 s → `interrupted` (not counted), past deadline → `timed_out`, expire candidates (delete objects), purge terminal rows after 30 days
- [X] T024 Server test harness: an in-process worker (`IG::worker::run` over `MemGenerator`) against the test router with a key created through GraphQL, in `S/image_generation/tests.rs`

**Checkpoint**: a test can admit a job, have the in-process worker take it and see a candidate stored.

---

## Phase 3: User Story 1 - A portrait for a character (Priority: P1) 🎯 MVP

**Goal**: generate, follow, accept, discard and cancel a portrait for an actor, in the app; players for their own character where allowed.

**Independent Test**: with the `mem` worker connected and the flag on, generate an actor portrait, see the candidate, accept it: the actor's portrait is it with a record; flag off: no Generate, server refuses (spec US1).

### Tests for User Story 1

- [X] T025 [P] [US1] Server tests in `S/image_generation/tests.rs`: actor portrait and token generate→accept lands as `upload_actor_image_impl` would; discard and 24 h expiry change nothing; cancel while `waiting` and while `running` (worker told within one beat, nothing stored); flag off refuses generate but accept of an existing candidate works; player with player art allowed succeeds, withheld refused (US1-1..8)
- [X] T026 [P] [US1] E2E `E/image-generation-portrait.spec.ts`: GM portrait generate → Use this; Discard; cancel; flag off hides Generate; a player with player art allowed generates their own character's portrait with their own `mem` worker

### Implementation for User Story 1

- [X] T027 [US1] GraphQL types and operations in `S/image_generation/graphql.rs`: `ImageGenerationJob`, `ImageGenerationStatus`, `generateImage`, `imageGenerationJob(id, waitSeconds)`, `myImageGenerationJobs`, `imageGenerationStatus`, `cancelImageGeneration`, `acceptGeneratedImage`, `discardGeneratedImage`, subscription `imageGenerationJobUpdated` (contracts/graphql.md); `@mcp(scope: "images:generate")` on the tool operations; regenerate `apps/thunderforge/schema.graphql`
- [X] T028 [US1] Accept for actor targets in `S/image_generation/accept.rs`: requester only, `finished`, unexpired; re-run `upload_actor_image_impl` as the accepter; record `asset_kind`/`asset_id`; delete the candidate; `accepted`
- [X] T029 [US1] Add `generateImage` and `acceptGeneratedImage` to `GATED` in `S/play_pause_surface_gated.rs`
- [X] T030 [P] [US1] `W/api/imageGeneration.ts`: documents and fetchers for every operation in T027 (the only file that touches the GraphQL client for this feature)
- [X] T031 [US1] `W/hooks/useImageGeneration.ts`: status, start, follow via the subscription (falling back to `imageGenerationJob` with a wait), cancel, accept, discard, `refetch()`; Vitest for its state transitions
- [X] T032 [P] [US1] `W/components/images/GenerateImageDialog.tsx`: description, "leave out" (collapsed), shape defaulted by slot, seed (collapsed); working state with elapsed time and stage; candidate with Use this / Try again / Discard; errors in plain words
- [X] T033 [P] [US1] `W/components/images/GenerateImageButton.tsx`: shown when the flag is on and the person may upload to the slot; disabled with "Connect your local AI suite" and a link to the guide when `imageGenerationStatus.available` is false
- [X] T034 [US1] Add Generate beside Upload for portrait and token in `W/pages/world/actor/ActorImageryPanel.tsx`

**Checkpoint**: US1 works end to end with the `mem` worker; `pnpm e2e:image-generation` runs `image-generation-portrait`.

---

## Phase 4: User Story 2 - Lore, the world and scenes (Priority: P1)

**Goal**: the same flow for lore covers and leads, world image roles, and scene backgrounds.

**Independent Test**: one generation per kind, accepted, lands where that kind's upload lands (spec US2).

- [X] T035 [P] [US2] Server tests in `S/image_generation/tests.rs`: lore with role `cover` sets the cover, without role returns an unattached lore image; world `header`; scene `background` sets the entry level's background (GM only), scene without role returns a scene image for any member; scene in play → `SCENE_IN_PLAY`, candidate kept; paused world refuses generate and accept
- [X] T036 [P] [US2] E2E `E/image-generation-targets.spec.ts`: lore cover from the cover slot, world header, scene background
- [X] T037 [US2] Accept for lore (`upload_lore_image_impl` then the `setLoreEntryImagery` internals for `cover`/`lead`), world (the world image upload by role) and scene (`upload_canvas_image_impl`, then spec 111's `setSceneBackground` path for `background`) in `S/image_generation/accept.rs`
- [X] T038 [P] [US2] Generate for cover and lead in `W/pages/world/lore/LoreImageryEditor.tsx`
- [X] T039 [P] [US2] Generate for icon, header, background and map in `W/pages/world/settings/WorldLookCard.tsx`
- [X] T040 [P] [US2] Generate for a level's background in `W/components/world/LevelTabs/LevelTabs.tsx`

**Checkpoint**: every image picker offers Generate.

---

## Phase 5: User Story 3 - An assistant generates the five deities (Priority: P1)

**Goal**: the MCP flow generate → wait → accept → attach, for any connection whose person may write the target.

**Independent Test**: through the MCP executor with a `mem` worker: generate for a lore entry, wait, accept, `setLoreEntryImagery`; the record names the connection (spec US3).

- [X] T041 [P] [US3] Server tests through the MCP executor in `S/image_generation/tests.rs`: the full flow; `waitSeconds` returns on change or after the wait; busy refusal carries `retryAfterSeconds`; `NO_GENERATOR_CONNECTED` message says how to connect; a connection without the scope is not offered the tools; a player's connection refused for a lore entry they cannot edit; a character connection allowed only for its character (answers `{ id, written }`); a worker key refused on `/mcp` and `/api/graphql`
- [X] T042 [US3] Add scope `images:generate` with its consent words to `S/mcp/scopes.rs`; check `S/mcp/reach.rs` needs nothing new (targets are named by id); record `connection_id` and `assistant_client` on the job at admission
- [X] T043 [US3] Tool descriptions (resolver doc comments in `S/image_generation/graphql.rs`) giving the whole flow, the busy and not-connected behaviour, and which tool attaches an unattached lore or scene image (contracts/graphql.md, Tool descriptions)
- [X] T044 [P] [US3] E2E `E/image-generation-assistant.spec.ts` in the assistants lane: an assistant connection generates and attaches a lore cover

**Checkpoint**: the five-deities flow works through the MCP against the `mem` worker.

---

## Phase 6: User Story 4 - Anyone runs the local AI suite and connects it (Priority: P1)

**Goal**: the suite a person runs on their GPU machine, and the profile section that connects it.

**Independent Test**: create a key, start the worker with the test generator, see it connected; revoke the key, the worker is refused and shown disconnected (spec US4).

- [X] T045 [P] [US4] Write failing tests (against a fake ComfyUI axum router: queue, history, view, node errors, error status, OOM message, slow, dead) then implement `IG/src/comfyui.rs` (contracts/worker-protocol.md §3), including cancel that interrupts only its own running prompt
- [X] T046 [US4] `LA/src/main.rs`: clap/env configuration (data-model.md, Worker configuration), `run` over `IG::worker::run` with the ComfyUI adapter, `--generator mem` only under `cfg(debug_assertions)` or `THUNDERFORGE_TEST_STACK=1`, `check` (ComfyUI health, workflow load, a `hello`) exiting non-zero with the reason; no telemetry install
- [X] T047 [P] [US4] `LA/Dockerfile`: cargo-chef planner → cook → builder → slim runtime with the binary and `workflows/`
- [X] T048 [P] [US4] `LA/comfyui/Dockerfile`: pinned ComfyUI release on an NVIDIA CUDA runtime base, multi-stage, no custom nodes, healthcheck on `/system_stats`
- [X] T049 [P] [US4] `LA/workflows/flux1-schnell-fp8.api.json` (checkpoint loader for `flux1-schnell-fp8.safetensors`, 4 steps, euler/simple, CFG 1.0, `$` placeholders) and `LA/workflows/qwen-image-fp8.api.json`; export each from a real ComfyUI in API format and check both load with T009's loader (done 2026-12-17: written by hand in API format and proven against the loader by `tests/shipped_workflows.rs`; a run on a real ComfyUI is part of T071)
- [X] T050 [P] [US4] `LA/models/flux1-schnell-fp8.lock` and `LA/models/qwen-image-fp8.lock` (folder, file, bytes, SHA-256, publisher URL; licence name and URL in a header comment); SHA-256 taken from the publisher's files (from the Hugging Face tree API's LFS metadata; FLUX.1 [schnell] is gated, marked `# gated:`)
- [X] T051 [P] [US4] `scripts/local-ai-fetch-models.sh <model>`: print licence and URL, resumable download into `models/<folder>/`, verify size and SHA-256, delete and report a mismatch, non-zero exit unless all verify
- [X] T052 [US4] `compose.local-ai.yml`: `comfyui` (NVIDIA device reservation, `127.0.0.1:8188:8188`, `./models` bind mount, healthcheck) and `worker` (`THUNDERFORGE_URL`, `THUNDERFORGE_LOCAL_AI_KEY` from `.env`, `COMFYUI_URL=http://comfyui:8188`, `depends_on` healthy); both `restart: ${RESTART_POLICY:-no}`; a header comment in the style of `compose.yml`; `docker compose -f compose.local-ai.yml config` passes
- [X] T053 [US4] GraphQL for keys in `S/image_generation/graphql.rs`: `myLocalAiKeys`, `createLocalAiKey`, `revokeLocalAiKey` (never tools); tests that a key's secret is returned once and never again
- [X] T054 [P] [US4] `W/hooks/useLocalAiKeys.ts` (list, create, revoke, `refetch()`; polls `myLocalAiKeys` every 5 s while the section is open) and its fetchers in `W/api/imageGeneration.ts`
- [X] T055 [US4] `W/pages/user/LocalAiSuiteSettingsPage.tsx` beside `AssistantsSettingsPage.tsx`, linked from the profile's settings navigation: what the suite is and a guide link, Connect a generator (name → key shown once with the commands to paste), each generator connected/offline with last seen and reported model, revoke
- [X] T056 [P] [US4] E2E `E/image-generation-local-ai.spec.ts`: connect a generator, start the `mem` worker with the key, see it connected; revoke, see it refused and offline; Generate disabled with the connect message while none is connected

**Checkpoint**: the owner can run the suite on the workstation (quickstart) and connect it.

---

## Phase 7: User Story 5 - How a picture was made (Priority: P2)

**Goal**: the "Generated" mark for everyone who sees the image, the record for those who may edit it.

**Independent Test**: accepted image: full record for the GM, only `generated` for a player; uploads have neither (spec US5).

- [X] T057 [P] [US5] Server tests: `generated`/`generation` on each image type for an editor, a player and an uploaded image; world copy carries records with `copied_from` and the requester's name; account deletion keeps records with `requestedBy` null
- [X] T058 [US5] `S/image_generation/provenance.rs`: dataloader by (`asset_kind`, `asset_id`); `generated: Boolean!` and `generation: ImageGeneration` on the lore, actor, world and canvas image types (in their `S/graphql/` type files); regenerate the schema
- [X] T059 [US5] Copy accepted job rows (new ids, `copied_from`, `requested_by` null, name kept) wherever images are copied with their content: `S/collections/copy.rs` and the share copies in `S/graphql/mutations_actor_shares.rs`, `mutations_collection_shares.rs` (check `mutations_item_shares.rs` and `mutations_ability_shares.rs` copy no images); delete a requester's candidates and their rows in `S/users/deletion_pg.rs`
- [X] T060 [P] [US5] `packages/ui/src/generated-image-mark.tsx` (sibling of `ai-assisted-tag.tsx`) with a record popover for editors, plus its layout case in `packages/ui`'s layout suite
- [X] T061 [US5] Show the mark (and the popover where `generation` is present) on images in the four pickers and on lore entry covers/leads (`W/pages/world/lore/LoreEntryDetailPage.tsx`) and actor portraits (`W/pages/world/actor/ActorDetailPage.tsx`); "Generate again from this" opens the dialog prefilled
- [X] T062 [P] [US5] E2E `E/image-generation-provenance.spec.ts`: GM sees the record, a player sees only the mark

---

## Phase 8: User Story 6 - The operator switches it on and watches it (Priority: P2)

**Goal**: flag, limits and the admin view.

**Independent Test**: flag off: no keys, everything refused; on: the admin list shows a test generation (spec US6).

- [X] T063 [P] [US6] Server tests: admin-only `imageGenerations` and `connectedLocalAiSuites`; admin reads a record; a non-admin refused; flag off refuses `generateImage` and `createLocalAiKey` but not accept, discard, list or revoke; daily limits per person and per instance; a takedown of a lore entry, actor or scene hides its generated images exactly as its uploads (FR-025)
- [X] T064 [US6] `imageGenerations` and `connectedLocalAiSuites` in `S/image_generation/graphql.rs` (admin only, no prompt in the list)
- [X] T065 [US6] `W/pages/admin/components/ImageGenerationPanel.tsx` and its entry in `W/pages/admin/components/adminSections.ts`
- [X] T066 [P] [US6] Extend `E/instance-feature-flags.spec.ts` for `feature.image_generation` (off: no Generate, no Local AI suite connect, server refuses; on: both back)

---

## Phase 9: Polish & Cross-Cutting Concerns

- [X] T067 [P] Telemetry: five instruments in `S/telemetry/instruments.rs` and `crates/thunderforge-telemetry-policy/src/lists.rs` `INSTRUMENTS` (research R13), `reason` labels from the fixed lists; Principle VII review, spec 086 Appendix A updated, gateway shipped before the server release
- [X] T068 [P] `docs/guides/local-ai-suite.md` for users: what the suite is (image generation first), GPU requirements (NVIDIA, 24 GB for the defaults; Linux toolkit or WSL 2), setup in a few commands, connecting it under Profile → Local AI suite, privacy (prompts and pictures travel only between your machine and the server; nothing runs on anyone else's machine; the suite sends no telemetry), models and licences (research R9), never exposing ComfyUI's port
- [X] T069 [P] `docs/guides/ai-assistants.md`: the image tool flow and the not-connected message; `docs/guides/running-your-own-instance.md`: the flag, limits and refused terms; README one line pointing to the local AI suite guide
- [X] T070 [P] Security pass: a worker key reaches nothing but `/api/local-ai/*` and generation tickets; no prompt, key or ticket secret in logs or spans; ComfyUI published on 127.0.0.1 only
- [X] T071 Run quickstart.md's validation table with the `mem` worker, and by hand on the owner's workstation with FLUX.1 [schnell] fp8 before the flag goes on for vtt-dev (done 2026-12-17 on the owner's workstation against vtt-dev: check said connected as desktop (FLUX.1 [schnell] fp8); a cover generated and accepted in one step, 1344×768 in about 19 s; a second request while busy was refused with a retry time; discard and cancel both stored nothing (schnell finishes in about 5.7 s, so cancel landed before sampling); stopping the worker mid-job gave INTERRUPTED after 32 s, not counted; no worker gave NO_GENERATOR_CONNECTED at once; status uses the same 45 s window as generate. An out-of-memory failure could not be forced: ComfyUI offloaded and finished)
- [X] T072 Proof: run `pnpm e2e:image-generation` alone with `--record-durations`, grep the log for ✘, and record the result and wall time here. The schema change is cross-cutting: the batch-end full suite runs once before landing (`pnpm e2e:which` says which)
- [ ] T073 Run `pnpm verify` (rustfmt, clippy, prettier, eslint), `cargo clippy -p thunderforge-server -p thunderforge-imagegen -p thunderforge-local-ai --all-targets -- -D warnings`, `node scripts/check-graphql-contract.mjs`, `cargo sqlx prepare --check`, and fix what they report **in the code this feature added**

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1**: T001 (spec 111 on main) blocks everything. T002-T007 then in parallel.
- **Phase 2**: blocks all stories. Within it: T008 → T009-T012; T013 → T017-T023; T014 → T015; T020 before T021; T024 last.
- **Phases 3-8**: after Phase 2. US1 first (MVP, and it adds the GraphQL surface T027 the others extend). US2, US3, US4 may then run in parallel; US5 and US6 after US1.
- **Phase 9**: after the stories wanted for the release.

### User Story Dependencies

- **US1**: Phase 2 only.
- **US2**: US1's T027-T028 (operations and accept skeleton).
- **US3**: US1's T027; US2 for the lore cover attach in its test.
- **US4**: Phase 2 (keys, routes, worker loop); T053-T056 need T027's module. The GPU half (T045-T052) is independent of the web.
- **US5**: US1 (an accepted image to mark).
- **US6**: US1.

### Parallel Opportunities

- Phase 1: T003, T005, T006, T007.
- Phase 2: T008, T010, T011 together; T014 beside T013; T016 any time.
- US2: T038, T039, T040 together after T037.
- US4: T045, T047-T051 together; the GPU packaging can be built while US1-US3 proceed.
- Polish: T067-T070 together.

## Parallel Example: User Story 4

```text
Task: "T045 ComfyUI adapter in crates/thunderforge-imagegen/src/comfyui.rs"
Task: "T048 ComfyUI image in apps/thunderforge-local-ai/comfyui/Dockerfile"
Task: "T049 Workflows in apps/thunderforge-local-ai/workflows/"
Task: "T050 Model locks in apps/thunderforge-local-ai/models/"
Task: "T051 scripts/local-ai-fetch-models.sh"
```

## Implementation Strategy

### MVP

Phase 1 → Phase 2 → US1 with the `mem` worker. That proves the job, the key,
the protocol, the candidate and accept on one target. Then US4's GPU half so
the owner can run it for real, then US2 and US3 for the five deities.

### Incremental delivery

1. US1 (portrait) → demo with `mem`.
2. US4 → the owner's workstation produces real portraits.
3. US2 + US3 → lore covers and the assistant flow: the five deities.
4. US5 + US6 → provenance display and the admin view.
5. Polish, the slice proof, then the flag goes on for vtt-dev.

## Implementation notes (2026-12-17, branch 112-local-ai-suite)

- **Slice proof so far**: `node scripts/e2e-parallel.mjs --shards=1 --slice=image-generation`:
  21 passed, 0 failed, 0 skipped, 8.6 min (own specs `image-generation-flag`,
  `-local-ai`, `-portrait`, plus neighbours). T072 waits for the remaining
  specs (T036, T044, T062).
- **T066** lives in `E/image-generation-flag.spec.ts`, inside this slice,
  not in `instance-feature-flags.spec.ts`. That spec's suite is built around
  `feature.book_import`, and this way the instance slice need not rerun.
- **T026**: GM generate → Use this, cancel and Discard are in e2e
  (`image-generation-portrait`, `image-generation-targets`). A player with
  player art allowed (and withheld) is a server test
  (`a_player_makes_their_own_characters_portrait_only_while_the_world_allows`),
  not e2e: it needs a second account with its own worker.
- **T031**: the hook follows with `imageGenerationJob(waitSeconds: 25)`
  (long-polling, kept by decision); the subscription
  (`imageGenerationJobUpdated`) exists and moving the web to it is a
  follow-up. The follow loop is `followJob`, tested in
  `useImageGeneration.test.ts` with the refusal and state helpers. The web
  has no React test renderer, so the hook's wiring is proven by e2e.
- **T036**: lore cover (`image-generation-provenance`) and world header
  (`image-generation-targets`) in e2e. A scene background's button lives on
  the board's level tabs; it is proven by server tests, not e2e.
- **discardGeneratedImage** returns the job, not `Boolean` (the MCP surface
  rule: a write tool says what it writes or returns an id).
  `GeneratedImageAsset` carries the job's `id` for the same reason.
- **Reach**: `jobId` and `imageGenerationJob`'s bare `id` are an
  `ImageJob` kind (world from `image_generation_jobs.world_id`);
  `generateImage`'s `input.target.id` is an `ImageTarget` kind (world of the
  actor, lore entry, scene or world). A character connection is held to its
  own character in `admission::character_bound`, for generate and accept.
- **Play pause**: `generateImage` and `acceptGeneratedImage` are in `GATED`;
  keys, cancel, discard and the subscription are `NOT_WORLD_SCOPED`.
- **Admin view** (T065) is a panel under Admin → Storage beside the
  assistants' usage, not a new admin section.
- **Account deletion** (T059): the person's waiting and running jobs are
  cancelled (not counted) and their unused candidates are made due for the
  sweep; every row keeps the requester's name with `requested_by` null.
  Found, predating spec 112: an account that had put an image on somebody
  else's board could not be deleted, because `canvas_image_assets`
  (`owner_user_id`, `created_by`, `updated_by`) references `users` without
  `ON DELETE`. Fixed in `users/deletion_pg.rs`: those images stay as the
  world's content, handed to the world's owner (a background is not a
  scribble, so not deleted like a drawing). Still open, and wider than
  this spec: most world content (lore entries and their images, actor and
  world images, chat, rolls, objectives…) references its author the same
  way, so an account that authored any of it in a world it did not create
  still cannot be deleted.
- **Copies** (T059): collection copies carry actor and scene images, so
  they carry their records (`collections/copy_pg.rs`,
  `collections/scene_copy_pg.rs`). Actor shares copy no images; item and
  ability shares neither. Lore and world images are not copied anywhere.
- **Provenance** (T058): `generated`/`generation` on `ActorImage`,
  `LoreImageAsset`, `WorldImage`, `CanvasImageAsset` and `SceneImage`.
  `generation` is for whoever may edit the target, never a pause check.
  The web marks images in the actor, lore and world pickers and on the lore
  entry page; the actor page shows its imagery panel, so its marks come from
  there. There is no web scene-image picker yet.
- **"Use this" twice** (T070): a second concurrent accept of one picture is
  refused in-process (`Hub::start_accept`), and across server processes by
  a claim in the database: a conditional `UPDATE … WHERE state = 'finished'
  AND accepted_at IS NULL … RETURNING` before anything is stored, given back
  if storing fails, lapsing after two minutes if the process dies. Proved
  by `two_servers_using_the_same_picture_store_it_once` (two threads, each
  its own hub, pool and runtime, behind a barrier; it stored twice before
  the claim). The in-process hub stays, so a double press costs no query.
  Discard honours the same claim (its update also requires a free or
  lapsed `accepted_at`) and refuses while a use is in flight, so a picture
  is never stored on its target with its record discarded
  (`discard_loses_to_a_use_in_flight_on_another_server`).
  Fixing that found a latent deadlock in `Hub::start_claim` (`then_some`
  built and dropped the guard under the lock), fixed for both.
- **MCP** (T041): an error's `retryAfterSeconds` is put into the words an
  assistant gets ("… (try again in 10 seconds)"). Reach let a Game Master's
  character connection make no picture at all (the target is not an actor
  argument); picture tools now pass reach's one-character rule as
  `PICTURE_WRITES` and are held by `admission::character_bound`.
- **Flag** (US6, owner decision): with `feature.image_generation` off the
  server refuses `generateImage` and `createLocalAiKey` (GraphQL and MCP
  alike), the worker routes answer `FEATURE_OFF`, and the web shows no
  Generate button, no Local AI suite card on the welcome page and a
  "switched off" page at `/settings/local-ai`. Accept, discard, list and
  revoke keep working, so nothing already made is stranded.
- **Telemetry** (T067): five instruments (`thunderforge.image_generation.*`:
  `jobs`, `refusals`, `duration`, `in_flight`, `workers_connected`) and the
  `reason` metric attribute, labels from fixed lists (`metrics.rs`, anything
  else is `other`). Spans carry `outcome` only. Appendix A of spec 086
  discloses categories ("counts"), so it is unchanged; the guide's list of
  counts names these. The gateway reads the same policy crate: release it
  before the server, or it drops the new series.
- **Security** (T070): a worker key is checked only by the worker routes;
  `/mcp` finds no grant for it (tested) and `/api/graphql` reads only the
  session cookie. No prompt is logged on the server; the worker logs one
  only with `--log-prompts`. Keys never reach a log: network errors are
  reduced to a reason, and `WorkerConfig`'s `Debug` now redacts the key
  (tested). ComfyUI is published on `127.0.0.1:8188` only.
- **FR-025 takedown** (T063): a generated image is an ordinary image row on
  its lore entry, actor, world or scene, so a takedown hides it by the same
  rule that hides an upload. There is no generation-specific path to test.
- **T072 proof (2026-12-17)**: `node scripts/e2e-parallel.mjs --shards=1
  --slice=image-generation --record-durations`.
  - The first run passed 19 specs and failed
    `image-generation-assistant` (the spec read the MCP answer as
    `{ generateImage: … }`, but the mount unwraps the root field). The
    memory watchdog then stopped the run at 2.2 GB free, with another
    agent's build sharing the box.
  - After the fix, `image-generation-assistant` passed alone (1/1, 4.3 s),
    and the specs the kill left unrun (`lore-book`, `play-pause`,
    `scene-levels`) passed 5/5. So every spec in the slice is green, across
    three runs rather than one; the one-shot wall time is not recorded.
- **T073**: done in parts:
  - `cargo clippy` with `-D warnings` on thunderforge-server,
    thunderforge-imagegen, thunderforge-local-ai,
    thunderforge-telemetry-policy and thunderforge: clean;
  - `check-graphql-contract`: ok;
  - `sqlx-prepare` and `check-sqlx-offline`: ok;
  - tsc, eslint and prettier on the touched web files: clean.

  `pnpm verify` across the whole repository was not run (memory). It is
  the batch-end gate.
- **Not done**: T073's full `pnpm verify`. T071 was run on 2026-12-17 (see the task).
