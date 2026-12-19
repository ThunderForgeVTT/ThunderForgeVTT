# Implementation Plan: The Whole D&D Beyond Sheet, Read In

**Branch**: `119-dndbeyond-full-read` | **Date**: 2026-12-18 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/119-dndbeyond-full-read/spec.md`

## Summary

Complete the `ddb-pdf` reader against what the owner's real 2024 export
prints (research R3): feature choices and subclasses, every use-line form,
spell ritual and concentration marks, split save/attack, worded casting
times, an honest prepared rule, merged item rows with summed quantities and
per-item weight, milestone levelling, saving throw modifiers as data, and
cut-off text flagged. The 5e pack gains two fields and a refine rule for
current hit points; apply keeps the table's prepared and equipped state when
the sheet is silent and stores a feature's choice. The review and a new
assistant tool, `dndBeyondImportPlan`, show the plan's content details. The
character data source (User Story 5) was researched and designed, and the
owner decided on 2026-12-18 to keep it out of scope unless D&D Beyond grants
permission: the terms bar it and the owner's own character needs a
credential exchange ADR-125 does not cover (research R1, R2).

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) for the reader, the 5e pack's
server half and the server; TypeScript 5 / React 19 for the review and the 5e
sheet.

**Primary Dependencies**: `thunderforge-pdf`, `thunderforge-sheet-import`,
`thunderforge-system-dnd5e-sheet` (also built to wasm for the browser),
async-graphql, sqlx (PostgreSQL), the MCP surface of spec 107.

**Storage**: PostgreSQL: one nullable column, `world_actor_abilities.choice`.
The 5e pack's system data gains two optional fields (JSON, no migration).

**Testing**: `cargo test -p thunderforge-system-dnd5e-sheet` (reader, generated
fixtures), `-p thunderforge-sheet-import` (planner merge), `-p
thunderforge-system-dnd5e` (refine), server `--lib` filters for apply,
the plan tool, reach and leak; vitest for the review rows and the 5e saves;
Playwright one file at a time.

**Target Platform**: the server (Linux) and the browser (wasm reader).

**Project Type**: web service + web app + system pack.

**Performance Goals**: reading the pilot stays within spec 048's budget (a
6-page sheet reads in well under a second in the browser).

**Constraints**: the reader is pure and deterministic (browser and server must
agree on the plan hash); no owner data in committed tests; no heavy builds
until the owner's "heavy ok".

**Scale/Scope**: one reader, ~10 functions changed or added; one migration;
two GraphQL type extensions and one new query.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: untouched (no engine change).
- **II. Plugin-modular engine**: untouched.
- **III. Ownership at the data boundary**: the new query reuses
  `own_job` and `require_may_import`; the new column sits on an existing
  table whose writes already carry provenance through the import record. Pass.
- **IV. Specs and ADRs before divergence**: this spec; ADR-125 is unchanged
  because the data source is not built. If it is ever built, an
  ADR-125 amendment comes first. Pass.
- **V. Verify before done**: the reader is checked natively and as wasm
  (`cargo check --target wasm32-unknown-unknown -p
  thunderforge-system-dnd5e-sheet --features wasm`), the server natively, the
  web with `tsc`. Pass (planned in tasks).
- **VI. Every feature is proven by its own slice**: no new slice. The work
  joins two existing slices:
  - `sheet-import` (own `sheet-import-*`; standalone half `pnpm -F
    @thunderforge/dnd5e test:sheet-reader`): the reader, the review's
    content line and the 5e sheet's saves line cross its seams. New spec
    file `sheet-import-full-read.spec.ts` (prefix joins the slice): upload
    the generated `wizard11-cleric1.pdf`, check the review's rows and the
    applied character.
  - `dndbeyond-import` (own `dndbeyond-import-*`): the plan tool crosses its
    assistant seam. `dndbeyond-import-assistant.spec.ts` gains the plan read
    and the refusal.
  - The assistant surface guard (`assistants-guard.spec.ts`, slice
    `assistants`) counts tools; it is run as a single file.
  Not cross-cutting: no auth, harness or shared UI primitive changes; the
  GraphQL schema gains fields and one query (additive).
- **VII. Telemetry**: no new telemetry for the PDF work (spec 048's import
  counters already cover reads and applies). The out-of-scope data source
  records its counters in contracts/character-data-source.md. Pass.

**Post-design re-check**: unchanged; no violations, Complexity Tracking empty.

## Project Structure

### Documentation (this feature)

```text
specs/119-dndbeyond-full-read/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── reading-v2.md              # what the reader produces, by sheet text
│   ├── graphql.md                 # SheetContentChange additions, dndBeyondImportPlan
│   └── character-data-source.md   # out of scope, kept as a record: ADR-125 §6 declaration for User Story 5
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-sheet-import/src/
├── character.rs          # Identity.advancement, ContentLink.choice, SaveModifier,
│                         #   Proficiencies.save_modifiers
└── plan.rs               # merge_link: item quantities add

packs/systems/dnd5e/sheet/
├── src/lib.rs            # VERSION "2"
├── src/fields.rs         # milestone, save modifiers, cut-off flags, subclass from choices
├── src/content.rs        # use/choice lines, prefixes, column joins, spells, items
├── src/text.rs           # NEW: small pure text helpers (collapse spaces, sentence end,
│                         #   casting time words, save/hit split)
└── tests/
    ├── read.rs           # new tests first (TDD)
    ├── fixtures.rs       # pin the new fixture
    └── fixtures/{characters.rs,gen.rs,wizard11-cleric1.pdf}

packs/systems/dnd5e/
├── system.json           # trait_data.advancement, proficiency_data.saving_throw_modifiers,
│                         #   sheetImport.fields mappings
├── server/src/sheet_import.rs        # refine: current HP on first import, save modifier
│                                     #   ability names, subclass per class unchanged
├── server/src/sheet_import_tests.rs
└── web/src/sheet/AbilitiesSection.tsx (+ test)   # saving throw modifiers line

crates/thunderforge-server/
├── migrations/202612211000000000_actor_ability_choice.{up,down}.sql
├── src/sheet_import/apply.rs         # choice; keep prepared/equipped when silent
├── src/sheet_import/snapshot.rs, rollback.rs   # choice in the snapshot
├── src/graphql/mutations_sheet_import.rs       # SheetContentChange.link/fields
├── src/graphql/mutations_actor_abilities.rs    # choice on the ability link type
├── src/dndbeyond/graphql.rs          # dndBeyondImportPlan; review description
├── src/dndbeyond/graphql_tests.rs
├── src/mcp/reach.rs (+ reach_tests.rs), src/mcp/player_leak_tests.rs
└── .sqlx/                            # regenerated by make sqlx-prepare

apps/thunderforge/
├── schema.graphql                    # regenerated
└── src/mcp_mount.rs                  # 167 → 168 tools

apps/web/
├── src/api/sheetImport.ts            # link and fields on content changes
├── src/pages/world/actor/import/{ContentRow.tsx,rows.ts}(+ tests)  # detail line
└── e2e/sheet-import-full-read.spec.ts, e2e/dndbeyond-import-assistant.spec.ts

docs/guides/dndbeyond-import.md, docs/guides/bringing-a-character-in.md  # what is read
```

**Structure Decision**: the existing layout of specs 048 and 118; one new
module (`text.rs`) keeps `content.rs` and `fields.rs` from growing past
readability.

**Slice**: no new entry in `scripts/e2e/slices.json`; the new spec file joins
`sheet-import` by its prefix. Scripts unchanged (`pnpm e2e:sheet-import`,
`pnpm e2e:dndbeyond-import`).

## Complexity Tracking

None.
