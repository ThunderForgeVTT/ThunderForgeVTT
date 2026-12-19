# Implementation Plan: Character View and Edit Modes

**Branch**: `120-character-view-edit-modes` | **Date**: 2026-12-19 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/120-character-view-edit-modes/spec.md`

## Summary

Reorganise the character page (`ActorDetailPage`) into a header with a
View/Edit mode control, an identity rail, the system sheet, the character's
content and its history, with the Game Master's table switches in one panel.
Edit mode gains a **Sheet** panel holding Upload sheet (the existing spec 048
import) and the D&D Beyond link (spec 118), with plain words on what a
re-upload does. The import review opens with a count summary, and the same
counts come back to the character page as a one-time notice after accepting.
Sheet text (5e notes and persona, the Roll for Shoes description) renders as
sanitised Markdown in view mode through a lazily loaded component the host
offers packs. The 5e sheet hides its editing hints and collapses empty
regions (named in one line) in view mode.

User Story 6 (owner, added 2026-12-19): accepting a sheet that names a
different character asks a replacement question first (`replacement.ts`
decides when, `ReplaceCharacterDialog` asks). Replace applies with every kept
play value overwritten and the description cleared, then a short
death-and-birth passage plays: the review fades to black over the old name,
and the character page fades in from black (`CharacterPassage`), honouring
reduced motion. The server's apply and rollback are unchanged.

Web only. No schema, server or engine change.

## Technical Context

**Language/Version**: TypeScript 5 / React 19 (apps/web, packs' web halves)

**Primary Dependencies**: existing `marked` and `dompurify` (already in
`apps/web`), Tailwind container queries, `@thunderforge/ui`

**Storage**: N/A (no new data; the import notice rides router state)

**Testing**: Vitest (node environment, `renderToStaticMarkup`), Playwright e2e

**Target Platform**: Chromium, 360–2560 px wide

**Project Type**: web application (React chrome around the engine)

**Performance Goals**: the Markdown renderer loads only when a sheet shows
text (React.lazy); no added request on page load

**Constraints**: `ActorDetailPage.tsx` is at 992 lines against the 1000-line
check: the Game Master panel and the header move to their own files. Packs
may import only from `@thunderforge/host`.

**Scale/Scope**: one page, two system sheets, the import review page

## Constitution Check

- **I. ECS owns simulation, React owns chrome**: pass. Page chrome only.
- **II. Plugin-modular engine**: not touched.
- **III. Authorization at the data boundary**: pass. Who sees the mode
  control and the upload is derived from `myPermissionLevel`, the server's
  answer; every write is still checked by the server. Nothing new is written.
- **IV. Specs before divergent implementation**: this spec. No ADR: no new
  subsystem or dependency, no ownership change.
- **V. Verify before claiming done**: `tsc`, eslint, vitest, e2e in a running
  stack; screenshots at desktop and phone widths.
- **VI. Every feature is proven by its own slice**: new slice
  `character-modes` (`pnpm e2e:character-modes`), owning
  `actor-modes-*.spec.ts` (GM view/edit, player view/edit with upload,
  widths, replacing a character). Neighbours that cross the seams this changes:
  `actor-detail-routes` (the page's routes), `actor-layout-widths` (the
  page's grid), `actor-claim` (the claim block moves into the Game Master
  panel), `actor-ownership` (the Edit control), `dnd5e-sheet` (view-mode
  regions), `sheet-import-player`, `sheet-import-flag`,
  `sheet-import-second-system`, `sheet-import-refusals` (the upload moves to
  edit mode), `sheet-import-rollback` (history placement),
  `dndbeyond-import-resync` (the link moves to edit mode),
  `sheet-import-reimport` and `sheet-import-adopt` (accept now may ask the
  replacement question),
  `system-roll-for-shoes` (the Roll for Shoes description). No standalone
  half: every story needs the server. Not cross-cutting.
- **VII. Telemetry**: no new events. The import flow keeps its own
  (`import/telemetry.ts`).
- **Feature flag**: none (spec Assumptions): a redesign of an existing page;
  the upload it surfaces is already behind `feature.sheet_import`.

Post-design re-check: pass, unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/120-character-view-edit-modes/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── character-page-ui.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
apps/web/src/
├── components/markdown/
│   ├── sheetMarkdown.ts           # renderSheetMarkdown(): escape HTML, safe links
│   ├── SheetMarkdownBody.tsx      # the rendered block (lazy chunk)
│   ├── SheetMarkdown.tsx          # React.lazy wrapper, plain-text fallback
│   └── __tests__/sheetMarkdown.test.ts
├── host/index.ts                  # + export { SheetMarkdown as Markdown }
├── pages/world/actor/
│   ├── ActorDetailPage.tsx        # reorganised layout
│   ├── characterPage.ts           # pure: what the page offers whom
│   ├── CharacterHeader.tsx        # name, meta line, mode control, actions
│   ├── ModeSwitch.tsx             # View | Edit
│   ├── SheetSourcePanel.tsx       # edit mode: Upload sheet, D&D Beyond, words
│   ├── ImportNotice.tsx           # one-time notice after an import
│   ├── CharacterPassage.tsx       # US6: fade to black / fade in, reduced motion
│   ├── characterPassage.ts        # US6: timings by motion preference
│   ├── ActorGameMasterPanel.tsx   # the GM's table switches, one panel
│   ├── __tests__/characterPage.test.ts
│   └── import/
│       ├── importSummary.ts       # counts from a plan
│       ├── ImportSummary.tsx      # the review's summary line
│       ├── replacement.ts         # US6: different character? never filled in?
│       ├── ReplaceCharacterDialog.tsx # US6: the question
│       ├── __tests__/replacement.test.ts
│       ├── BringInSheetButton.tsx # + label prop ("Upload sheet")
│       ├── SheetImportPage.tsx    # summary; summary in navigate state
│       └── __tests__/importSummary.test.ts
packs/systems/dnd5e/web/src/
├── ActorSheet.tsx                 # hints in edit only; empty regions collapse
├── sheet/emptyRegions.ts          # which regions hold nothing
├── sheet/NotesRegion.tsx          # Markdown in view
└── sheet/PersonaSection.tsx       # Markdown in view
packs/systems/roll_for_shoes/web/src/ActorSheet.tsx  # description as Markdown
apps/web/src/pages/world/actor/__tests__/dnd5eEmptyRegions.test.ts
apps/web/e2e/
├── actor-modes-gm.spec.ts
├── actor-modes-player.spec.ts
└── actor-modes-widths.spec.ts
scripts/e2e/slices.json            # + character-modes slice
package.json                       # + e2e:character-modes scripts
```

**Structure Decision**: web-only change inside the existing app and the two
packs' web halves. New page pieces sit beside the page in
`pages/world/actor/`; the Markdown renderer is shared chrome in
`components/markdown/` and reaches packs only through `@thunderforge/host`.

**Slice**: `scripts/e2e/slices.json` gains `character-modes` (own prefix
`actor-modes-`, the neighbours above, paths for the new files); the root
`package.json` gains `e2e:character-modes` and
`e2e:character-modes:integration`.

## Complexity Tracking

None.
