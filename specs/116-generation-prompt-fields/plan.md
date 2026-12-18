# Implementation Plan: Prompt Fields That Match the Model

**Branch**: `116-generation-prompt-fields` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/116-generation-prompt-fields/spec.md`

## Summary

The local AI suite's worker states, per workflow, whether its model honours a
"leave out" (negative) description: `honoured`, `ignored`, or nothing
(unknown). It says so in its hello beside the model label. The server keeps
it on the worker key, predicts it for a job at admission and fixes it at
claim, drops the "leave out" text it sends to a worker whose model ignores
it (keeping it in the record), and prefers a free honouring worker for a job
that carries such text. GraphQL exposes the capability on the availability
answer (with fixed steering tips), on each worker key, and on each job and
record (used or not, with a notice). The Generate dialog shows the field,
the field with a "may be ignored" note, or the tips, accordingly, and hints
when a description says "no X" to a model that ignores "leave out". The MCP
tools follow from the GraphQL schema; their descriptions say to check first.

## Technical Context

**Language/Version**: Rust (edition 2024, stable) for the server, the
`thunderforge-imagegen` crate and the worker; TypeScript 5 / React 19 for
the web app.

**Primary Dependencies**: Axum, async-graphql, sqlx (checked queries,
`.sqlx/` committed), serde; Vite, Vitest, Playwright.

**Storage**: PostgreSQL. Two nullable columns (data-model.md), one
migration.

**Testing**: `cargo test -p thunderforge-imagegen`, `cargo test -p
thunderforge-local-ai`, `cargo test -p thunderforge-server image_generation`
(needs the checkout's test database and the RustFS bucket); Vitest for the
dialog's pieces; the `image-generation` e2e slice.

**Target Platform**: Linux server; the worker on the person's own machine;
browsers.

**Project Type**: web service + web app + a desktop worker.

**Performance Goals**: no new round trips: the capability rides on the
hello the worker already sends and the status the dialog already fetches.
The claim query gains one `EXISTS` over the person's own keys (a handful of
rows).

**Constraints**: old workers keep working unchanged (spec Q2: unknown);
new workers against an old server keep working (unknown fields ignored);
files under 1 000 lines; worker sends no telemetry (Principle VII).

**Scale/Scope**: one person has one to a few workers; per-person queries.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: not touched; the dialog is
  chrome. Pass.
- **II. Plugin-modular engine**: no engine change. Pass.
- **III. Ownership at the data boundary**: the capability is read only for
  the caller's own keys; routing only among the requester's own keys; the
  two new columns sit on tables that already carry `created_by`/
  `updated_by`. Pass.
- **IV. ADRs and specs first**: this spec; the change is an additive field
  on spec 112's worker protocol and GraphQL types, within spec 112's ADR.
  No new subsystem, so no new ADR; spec 112's contracts are amended by this
  feature's `contracts/`. Pass.
- **V. Verify before done**: native `cargo check`/`clippy` for the server
  and worker, `tsc` for the web app, the dialog exercised in the slice.
- **VI. Every feature is proven by its own slice**: the existing
  `image-generation` slice (`pnpm e2e:image-generation`), selected by the
  `image-generation-` prefix, so a new `image-generation-leave-out.spec.ts`
  joins it without editing `scripts/e2e/slices.json`. Its neighbours
  already cross the seams this touches (the actor art panel, lore cover,
  feature flags, play pause); the profile's generator list is in
  `image-generation-local-ai.spec.ts`. No standalone half: the dialog needs
  the server's status. Not cross-cutting (no auth, harness or shared
  primitive change; the schema change is additive on one feature's types).
- **VII. Telemetry**: no new signal; the worker still sends none. The
  server's existing counts are unchanged. Pass.

Post-design re-check: unchanged; pass.

## Project Structure

### Documentation (this feature)

```text
specs/116-generation-prompt-fields/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── worker-protocol.md
│   ├── graphql.md
│   └── ui.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-imagegen/src/
├── lib.rs                 # GeneratorInfo gains negative_prompt: Option<NegativePromptSupport>
├── protocol.rs            # NegativePromptSupport; Hello.negative_prompt (optional)
├── workflow.rs            # reads and strips the "_thunderforge" statement
├── worker.rs              # hello reports it
├── comfyui.rs, mem.rs     # describe() carries it
crates/thunderforge-imagegen/tests/shipped_workflows.rs   # FLUX ignored, Qwen honoured
apps/thunderforge-local-ai/
├── src/main.rs            # --negative-prompt / IMAGEGEN_NEGATIVE_PROMPT overrides the workflow
└── workflows/{flux1-schnell-fp8,qwen-image-fp8}.api.json  # "_thunderforge" statement
crates/thunderforge-server/
├── migrations/202612191000010000_prompt_capability.{up,down}.sql
├── src/image_generation/
│   ├── prompt_guidance.rs # support parsing, the tips, the notice, combining several keys
│   ├── worker_routes.rs   # hello stores it; claim routes and drops
│   ├── worker_keys.rs     # Bearer and KeyRow carry it; connected capability
│   ├── admission.rs       # predicted support on the new job
│   ├── jobs.rs            # JobRow carries it
│   ├── graphql.rs         # status, key, job, record fields; tool descriptions
│   └── tests_prompt.rs    # the feature's server tests
└── .sqlx/ (repo root)     # regenerated by make sqlx-prepare
apps/web/src/
├── api/imageGeneration.ts                      # new fields
├── components/images/promptGuidance.ts(+test)  # negation hint, field mode
├── components/images/LeaveOutOption.tsx        # field / note / tips, inside the lazy dialog
├── components/images/GenerateImageDialog.tsx   # uses it
├── pages/user/... local AI list                # "Leave out: used / not used / not reported"
packages/ui/src/generated-image-mark.tsx        # "not used by this model"
apps/web/e2e/fixtures/localAi.ts                # startWorker(..., { negativePrompt })
apps/web/e2e/image-generation-leave-out.spec.ts # the slice's new spec
compose.local-ai.yml, docs/guides/local-ai-suite.md, docs/guides/ai-assistants.md
```

**Structure Decision**: the existing spec 112 layout; one new server module
and one new web component, both small. No new crate or package.

**Slice**: the `image-generation` entry in `scripts/e2e/slices.json` is
unchanged (prefix `image-generation-` picks up the new spec); root scripts
`e2e:image-generation` and `e2e:image-generation:integration` stay.

## Complexity Tracking

None.
