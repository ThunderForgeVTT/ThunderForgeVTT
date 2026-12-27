# Implementation Plan: Characters and Places That Look the Same in Every Picture

**Branch**: `129-consistent-pictures` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/129-consistent-pictures/spec.md`

## Summary

A character gets one approved reference sheet, a location lore entry up to
12 views. Both are private to those who may change the character or entry,
live in tables of their own, and keep immutable versions. A generation
request may name up to three characters and one view. The server checks
rights at ask, claim and accept, writes the wording with `mbr-storyboard`,
and lets the worker holding the job fetch the pictures as PNG. A worker says
in its hello whether it can use references; silence means no, and a request
with references never goes to such a worker. The suite moves from our
ComfyUI copy to `mbr-imagegen` v0.6.3, with an `sd-server` container running
FLUX.2 [klein] 4B by default and ComfyUI as an option without references.

**The suite comes first, and stops for the owner.** After the suite can
paint from references, the owner judges three sheets and one place on their
own card. If the likeness is poor the work stops there, before any server
change.

## Technical Context

**Language/Version**: Rust (edition 2024, stable) for the server, worker and
`thunderforge-imagegen`; TypeScript 5 / React 19 for the web app.

**Primary Dependencies**: Axum, async-graphql, sqlx (checked queries,
`.sqlx/` committed); `mbr-imagegen` (`sd-server`, `comfyui`) and
`mbr-storyboard`, by git tag `v0.6.3`; Vite, Vitest, Playwright.

**Storage**: PostgreSQL, four new tables and additive columns and checks
(data-model.md); pictures in the existing object store, WebP as today.

**Testing**: `cargo test -p thunderforge-imagegen`, `-p thunderforge-local-ai`,
`-p thunderforge-server` by module (checkout test database and RustFS
bucket); Vitest; the `image-generation` e2e slice with the test painter.
Likeness is judged by the owner (SC-001, SC-002).

**Target Platform**: Linux server; the suite on a person's own NVIDIA
machine; Chromium.

**Project Type**: web service + web app + a desktop worker.

**Performance Goals**: a sheet and a matching portrait inside SC-003's five
minutes on a 24 GB card. The claim query gains one `EXISTS` per candidate
job over at most four rows.

**Constraints**: old workers and keys keep working (FR-043); no reference is
ever silently dropped (SC-005); no path tells a player a reference exists
(FR-020); never two sqlx connections at once; picture conversion through
`resilience::blocking`; the worker sends no telemetry; files under 1 000
lines.

**Scale/Scope**: one sheet per actor, 12 views per location, 4 references
per job.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: chrome only. References
  are fetched with `refetch()` hooks and are not in the world store, because
  a world event would reach players (research R7). Pass.
- **II. Plugin-modular engine**: no engine change. Pass.
- **III. Ownership at the data boundary**: every read and write goes through
  the actor-art or lore-edit check; new tables carry `created_by` and
  `updated_by`. Pass.
- **IV. ADRs and specs first**: ADR-129 amends ADR-123 (packaged generator,
  default model) and lands before the suite work (T002). Pass.
- **V. Verify before done**: checks per story, then one `make ci`. Pass.
- **VI. Every feature is proven by its own slice**: extends
  `image-generation` (see Slice). Pass.
- **VII. Telemetry**: counts by kind, number and fixed refusal reason, added
  to the allow-list; nothing from the worker. Pass.
- **VIII. Assistants and the app do the same things**: contracts/graphql.md
  lists each action once with its tool and its screen. No exceptions. Pass.

**Re-check after design (2026-12-26)**: passes. The one tension found, that
existing copy paths could carry a hidden character's sheet to another
person, is closed by the amended FR-033 (research R8).

## Project Structure

### Documentation (this feature)

```text
specs/129-consistent-pictures/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── graphql.md
│   ├── ui.md
│   └── worker-protocol.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
docs/adrs/20261226-129-reference_picture_generator.md      # new
docs/guides/{local-ai-suite,ai-assistants}.md
compose.local-ai.yml
scripts/local-ai-fetch-models.sh
apps/thunderforge-local-ai/
├── sd-server/Dockerfile                                    # new
├── models/flux2-klein-4b.lock                              # new
└── src/main.rs                                             # picks the backend
crates/thunderforge-imagegen/src/
├── protocol.rs, worker.rs                                  # stay, extended
├── painter.rs                                              # test painter, was mem.rs
└── comfyui.rs, workflow.rs                                 # removed
crates/thunderforge-server/
├── migrations/202612271000010000_picture_references.{up,down}.sql   # new
└── src/
    ├── picture_references/                                 # new
    │   ├── mod.rs        # who may, limits, the one refusal
    │   ├── store.rs      # versions, approve, replace, remove, sweep
    │   ├── wording.rs    # mbr-storyboard Library from rows
    │   ├── uses.rs       # a job's references: check, insert, recheck
    │   ├── serve.rs      # picture route and worker route
    │   ├── copy.rs       # rescue and copies (FR-033)
    │   └── graphql.rs
    ├── image_generation/{admission,worker_routes,accept,targets,provenance,graphql,sweep}.rs
    ├── {image_upload_tickets,collections/copy_pg,moderation,mcp,settings,telemetry}
    └── sharing/graphql.rs
apps/web/src/
├── api/pictureReferences.ts, hooks/usePictureReferences.ts # new
├── components/images/{GenerateImageDialog,ReferencePicker}.tsx
├── pages/world/actor/ReferenceSheetPanel.tsx               # new
├── pages/world/lore/PlaceViewsEditor.tsx                   # new
└── pages/user/connections/LocalAiSuitesSection.tsx
apps/web/e2e/image-generation-references.spec.ts            # new
```

**Structure Decision**: references get a server module of their own beside
`image_generation`, because they outlive any job and have their own privacy
rule. Generation calls into it at three points: ask, claim, accept.

**Slice**: extends `image-generation` in `scripts/e2e/slices.json`. The new
`image-generation-references.spec.ts` is picked up by its prefix. New
neighbours: `shared-connections-approval.spec.ts` (a shared generator's
request shows how many references it carries), `actor-share.spec.ts` (a
shared copy says nothing about references) and `takedown-reach.spec.ts` (a
reference can be taken down). New paths: `specs/129-consistent-pictures/**`,
`crates/thunderforge-server/src/picture_references/**`, and the new web
files. The proof is task T065.

## Complexity Tracking

No constitution violations to justify.
