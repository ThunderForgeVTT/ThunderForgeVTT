---
description: "Task list for spec 116: prompt fields that match the model"
---

# Tasks: Prompt Fields That Match the Model

**Input**: Design documents from `/specs/116-generation-prompt-fields/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/

**Tests**: TDD was requested. Each story's tests are written first and seen
failing before its implementation.

**Organization**: by user story. US3 (the worker reports the capability) is
built first because US1, US2 and US4 read what it reports; it is still
testable on its own.

Paths: `IG` = `crates/thunderforge-imagegen`, `LA` = `apps/thunderforge-local-ai`,
`S` = `crates/thunderforge-server/src/image_generation`, `W` = `apps/web/src`.

## Phase 1: Setup

- [X] T001 Confirm the worktree builds offline before changing anything: `cargo check -p thunderforge-imagegen -p thunderforge-local-ai` (SQLX_OFFLINE) and note spec 114's state on main (research R9)

## Phase 2: Foundational

- [X] T002 Add the migration `crates/thunderforge-server/migrations/202612191000010000_prompt_capability.{up,down}.sql`: `local_ai_keys.reported_negative_prompt` and `image_generation_jobs.negative_prompt_support`, nullable text checked to `honoured`/`ignored` (data-model.md)
- [X] T003 Add `NegativePromptSupport` (`Honoured`/`Ignored`, serde lowercase, `as_str`/`parse`) to `IG/src/protocol.rs`, with a unit test that an unknown string parses to `None`

**Checkpoint**: the value type and the columns exist.

## Phase 3: User Story 3 - The suite says what its model can do (P1)

**Goal**: each worker reports honoured / ignored / unknown in its hello; the
server stores it; the profile shows it.

**Independent test**: start the worker with each shipped workflow; the
key's `reportedNegativePrompt` reads IGNORED (FLUX) or HONOURED (Qwen).

### Tests first

- [X] T004 [P] [US3] Tests in `IG/src/workflow.rs`: a `"_thunderforge": {"negativePrompt": "ignored"}` entry is read, is absent from the filled tree, and does not trip the node check; a malformed statement is refused with a message naming `_thunderforge`; no statement means `None`
- [X] T005 [P] [US3] Tests in `IG/tests/shipped_workflows.rs`: FLUX states `Ignored`, Qwen states `Honoured`
- [X] T006 [P] [US3] Tests in `IG/src/protocol.rs`: a hello without `negativePrompt` reads as `None`; one with `"ignored"` round-trips; one with an unknown value reads as `None` rather than failing
- [X] T007 [P] [US3] Test in `IG/src/worker_tests.rs`: the hello the worker sends carries the generator's `negative_prompt`
- [X] T008 [P] [US3] Tests in `LA/src/main.rs`: `IMAGEGEN_NEGATIVE_PROMPT` overrides the workflow's statement; empty means unset; an invalid value is refused at start
- [X] T009 [US3] Server tests in `S/tests_prompt.rs` (new, registered in `S/mod.rs`): hello with `negativePrompt` stores it on the key and `myLocalAiKeys` returns it; an old-style hello stores NULL and reads UNKNOWN; a key that never said hello reads null

### Implementation

- [X] T010 [US3] `IG/src/workflow.rs`: read and strip the `_thunderforge` statement; `Workflow::negative_prompt()`
- [X] T011 [US3] Add `"_thunderforge"` statements to `LA/workflows/flux1-schnell-fp8.api.json` (ignored) and `LA/workflows/qwen-image-fp8.api.json` (honoured)
- [X] T012 [US3] `IG/src/lib.rs` `GeneratorInfo.negative_prompt`; `IG/src/comfyui.rs` takes it from the workflow or an override; `IG/src/mem.rs` `with_negative_prompt`; `IG/src/protocol.rs` `Hello.negative_prompt` (lenient deserialise, omitted when `None`); `IG/src/worker.rs` sends it
- [X] T013 [US3] `LA/src/main.rs`: `--negative-prompt` / `IMAGEGEN_NEGATIVE_PROMPT`; `check` prints it; pass through in `compose.local-ai.yml`
- [X] T014 [US3] `S/worker_routes.rs` hello stores it; `S/worker_keys.rs` `KeyRow`, `Bearer` carry it; `S/graphql.rs` `NegativePromptSupport` enum and `LocalAiKey.reportedNegativePrompt`

**Checkpoint**: T004-T009 pass.

## Phase 4: User Story 2 - Assistants learn the capability before they ask (P1)

**Goal**: the availability answer reports the combined capability and the
tips; a request with leave-out text to an ignoring model is accepted, the
text is not passed on, and the response and job say so; requests with such
text go to a free honouring worker.

**Independent test**: through GraphQL (and the MCP tool), with a test
worker in each state.

### Tests first

- [X] T015 [P] [US2] Unit tests in `S/prompt_guidance.rs` (new): combining key capabilities (any honoured; else any unknown; else ignored; none → None); the notice names the model; `negative_prompt_used` for each case
- [X] T016 [US2] Server tests in `S/tests_prompt.rs`: status with an ignoring key returns IGNORED and three tips, with an honouring key HONOURED and no tips, with an old key UNKNOWN; `generateImage` with leave-out text and only an ignoring key is accepted with `negativePromptUsed: false` and a notice; the claim by that key carries `negativePrompt: ""` while the job keeps the text; a job without leave-out text, or with only whitespace, has no notice
- [X] T017 [US2] Server test in `S/tests_prompt.rs`: with an ignoring key and a free honouring key of the same person, the ignoring key's claim skips a job with leave-out text and takes a job without; with the honouring key at capacity, the ignoring key takes it and the text is dropped
- [X] T018 [P] [US2] MCP test in `S/tests_mcp.rs`: the `imageGenerationStatus` and `generateImage` tool descriptions mention `negativePrompt` and the tips

### Implementation

- [X] T019 [US2] `S/prompt_guidance.rs`: `TIPS`, `combine`, `used`, `notice`
- [X] T020 [US2] `S/worker_keys.rs`: the connected keys' capabilities for a person; `S/graphql.rs` status fields `negativePrompt`, `promptTips`
- [X] T021 [US2] `S/admission.rs`: store the predicted `negative_prompt_support` on the new job; `S/jobs.rs` `JobRow` carries it
- [X] T022 [US2] `S/worker_routes.rs` claim: skip leave-out jobs for a non-honouring key while a free honouring key is connected; set the job's support to the key's; send `""` for an ignoring key
- [X] T023 [US2] `S/graphql.rs`: `ImageGeneration.negativePromptUsed`, `ImageGenerationJob.notice`; tool descriptions on `imageGenerationStatus` and `generateImage` (contracts/graphql.md)
- [X] T024 [US2] Regenerate `.sqlx/` with `make sqlx-prepare`; check `S/provenance.rs` queries still compile

**Checkpoint**: T015-T018 pass, plus the existing `image_generation` tests.

## Phase 5: User Story 1 - The dialog offers only what the model can do (P1)

**Goal**: the dialog shows the field, the field with a note, or the tips,
per `status.negativePrompt`; hints on negation; shows the job's notice.

**Independent test**: Vitest for the pure pieces; the slice's
`image-generation-leave-out.spec.ts` with an ignoring and an honouring
worker.

- [X] T025 [US1] Check main for spec 114; rebase onto it (or cherry-pick its commits) before touching web files, per research R9
- [X] T026 [P] [US1] Vitest `W/components/images/promptGuidance.test.ts`: `negationIn` finds whole-word "no"/"not"/"without" case-insensitively and not "nothing"/"knot"; `leaveOutMode` maps HONOURED→field, UNKNOWN→field-with-note, IGNORED→tips, null→field
- [X] T027 [P] [US1] E2E `apps/web/e2e/image-generation-leave-out.spec.ts` with `startWorker(..., { negativePrompt })` in `apps/web/e2e/fixtures/localAi.ts`: ignoring worker → no field, tips shown, negation hint appears; honouring worker → field shown; an API `generateImage` with leave-out text on the ignoring worker → job notice and `negativePromptUsed: false`; "Generate again" style `initial` text on the ignoring worker is shown as carried text and not sent (FR-016, covered in Vitest for `LeaveOutOption` if the e2e path is too long)
- [X] T028 [US1] `W/components/images/promptGuidance.ts`
- [X] T029 [US1] `W/api/imageGeneration.ts`: the new fields on status, key, job and record
- [X] T030 [US1] `W/components/images/LeaveOutOption.tsx` and its use in `W/components/images/GenerateImageDialog.tsx` (field / note / tips / carried text / negation hint / notice; no `negativePrompt` sent when IGNORED)

**Checkpoint**: T026-T027 pass.

## Phase 6: User Story 4 - The record keeps what was asked, and what was used (P2)

- [X] T031 [P] [US4] Test in `packages/ui` (fixture or Vitest beside `generated-image-mark.tsx`): with `negativePromptUsed: false` the leave-out line reads "(not used by this model)"
- [X] T032 [US4] `packages/ui/src/generated-image-mark.tsx` and its fixture, and `W/api/imageProvenance.ts`: carry and show `negativePromptUsed`
- [X] T033 [US3] Profile generator list (FR-003; web, so after T025) (the Connections section if spec 114 landed, else `W/pages/user/LocalAiSuiteSettingsPage.tsx`): "Leave out: used / not used / not reported"

## Phase 7: Polish

- [X] T034 [P] `docs/guides/local-ai-suite.md`: what the capability means, the shipped values, `IMAGEGEN_NEGATIVE_PROMPT`; `docs/guides/ai-assistants.md`: check `negativePrompt` first
- [X] T035 [P] `specs/112-image-generation/contracts/` cross-reference to this feature's contracts
- [X] T036 Check: `cargo clippy` on the touched crates, `tsc` for web, files under 1 000 lines (`make check-file-length`), `make check-sqlx`
- [X] T037 Proof: run `cargo test -p thunderforge-imagegen`, `cargo test -p thunderforge-local-ai`, `cargo test -p thunderforge-server image_generation`, the Vitest files, and `image-generation-leave-out.spec.ts` plus `image-generation-local-ai.spec.ts` from the `image-generation` slice; record results here

## Analysis (speckit-analyze, 2026-12-17)

C1 T033 re-tagged US3; C2 carried text added to T027; C3 whitespace added to T016; C4 (UNKNOWN note covered by the unit test only) and C5 (proof runs the touched slice specs, not the whole slice) accepted.

## Dependencies

- T002, T003 → everything.
- US3 (T004-T014) → US2 (reads the stored capability) → US1 (reads the status) and US4.
- T025 gates every web task (T026-T033).
- T024 after every query change (T014, T020-T022).

## Parallel examples

- US3 tests T004-T008 touch different files: write together.
- US2: T015 and T018 beside T016-T017.
- US1: T026 and T027 together.

## Implementation strategy

MVP: US3 + US2 (the server tells the truth to assistants and drops unused
text) then US1 (the dialog). US4 last. Commit after each phase.

## Proof (2026-12-17, rebased on main `ed3fc71f`)

- `cargo test -p thunderforge-imagegen -p thunderforge-local-ai`: 32 + 3 + 3 passed.
- `cargo test -p thunderforge-server --lib image_generation`: 42 passed (spec 112's and this feature's `tests_prompt.rs`).
- `cargo clippy -p thunderforge-server -p thunderforge-imagegen -p thunderforge-local-ai --all-targets -- -D warnings`: clean.
- Vitest: `promptGuidance.test.ts`, `useImageGeneration.test.ts`, `generateOffer.test.ts`, `kinds.test.ts` (22 passed); `packages/ui` `generatedImageMark.test.ts` (2 passed).
- E2E (`image-generation` slice, single files): `image-generation-leave-out.spec.ts` (3), `image-generation-local-ai.spec.ts` (1), `image-generation-portrait.spec.ts` (2), `image-generation-provenance.spec.ts` (1): all passed.
- `make check-sqlx`: 2381 queries current. `scripts/check-file-length.sh`: OK. `tsc --noEmit` (web): no new errors.
