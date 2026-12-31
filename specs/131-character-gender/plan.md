# Implementation Plan: Generated Characters Keep Their Gender

**Branch**: `131-character-gender` | **Date**: 2026-12-30 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/131-character-gender/spec.md`

## Summary

A reference sheet gains an answer: woman, man or something else, the last
with up to 60 characters of the person's own words. The answer leads the
short description wherever the generator reads it ("The woman, a tall red
head, from image 1"), unless the description already says it. The question
is required before a sheet is drawn or uploaded, by a person or an
assistant, and can be answered later beside the sheet. "Clothes and pose"
may be empty, for a sheet only.

The wording was proven first, on the real generator, before any code
(research R1).

## Technical Context

**Language/Version**: Rust (edition 2024, stable); TypeScript 5 / React 19.

**Primary Dependencies**: Axum, async-graphql, sqlx (checked queries,
`.sqlx/` committed); `mbr-storyboard` v0.6.3, unchanged; Vite, Vitest,
Playwright. Nothing new.

**Storage**: PostgreSQL. One migration: two nullable columns on each of
three tables, and one relaxed check (data-model.md).

**Testing**: `cargo test -p thunderforge-server` by module; Vitest; the
`image-generation` e2e slice with the test painter. SC-001 to SC-004 are
judged by the owner.

**Target Platform**: Linux server; Chromium; the suite on a person's own
NVIDIA machine, which needs no update.

**Project Type**: web service + web app.

**Performance Goals**: none new. No query is added to painting a picture.

**Constraints**: jobs and upload links made before the migration still
finish; no path tells a player that a sheet or an answer exists; never two
sqlx connections at once; files under 1 000 lines; nothing about the answer
in telemetry or logs.

**Scale/Scope**: one answer per sheet, at most three sheets in a picture.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: chrome only. Pass.
- **II. Plugin-modular engine**: no engine change. Pass.
- **III. Ownership at the data boundary**: the same checks as the short
  description, in the same functions. Pass.
- **IV. ADRs and specs first**: a small extension of spec 129 with no new
  architecture, so no ADR. Pass.
- **V. Verify before done**: checks per task, then one `make ci`. Pass.
- **VI. Every feature is proven by its own slice**: extends
  `image-generation` (see Slice). The migration only adds nullable columns
  and relaxes one check on `image_generation_jobs`; no other feature reads
  them, so the full suite is not needed. Pass.
- **VII. Telemetry**: nothing added, and a test says so. Pass.
- **VIII. Assistants and the app do the same things**: the spec's FR-030
  table, detailed in contracts/graphql.md. No exceptions. Pass.

**Re-check after design (2026-12-30)**: passes.

## Project Structure

### Documentation (this feature)

```text
specs/131-character-gender/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/graphql.md, contracts/ui.md
└── tasks.md
```

### Source Code (repository root)

```text
config/depicted-words.json                  # which words say woman or man
crates/thunderforge-server/
├── migrations/202612301000010000_depicted_as.{up,down}.sql
└── src/
    ├── picture_references/depicted.rs      # new: the answer and its words
    ├── picture_references/{ask,uses,store,copy,graphql}.rs
    ├── image_generation/{admission,accept,graphql}.rs
    ├── sharing/admission.rs
    ├── image_upload_tickets.rs, graphql/image_assets.rs
    └── users/export_content_pg.rs
apps/web/
├── src/components/images/{DepictedAsField.tsx,depictedAs.ts}   # new
├── src/components/images/GenerateImageDialog.tsx
├── src/pages/world/actor/ReferenceSheetPanel.tsx
├── src/api/{pictureReferences,imageGeneration}.ts
├── src/hooks/usePictureReferences.ts
└── e2e/image-generation-references.spec.ts
docs/guides/{local-ai-suite,ai-assistants}.md
```

**Structure Decision**: the answer is a small module of its own beside the
wording, used by every path that writes words or stores a sheet.

**Slice**: extends `image-generation` (`pnpm e2e:image-generation`), whose
own prefix and paths already cover `picture_references` and the dialog. The
standalone half stays as it is. The spec that proves this feature is
`image-generation-references.spec.ts`; the neighbours are run by the slice.

## Complexity Tracking

No violations.
