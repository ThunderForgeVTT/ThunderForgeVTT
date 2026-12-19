# Implementation Plan: One Rule, Each Character's Own Numbers

**Branch**: `122-import-attack-and-save-text` | **Date**: 2026-12-19 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/122-import-attack-and-save-text/spec.md`

## Summary

The four sheets the owner imported showed one design gap and five reading
gaps. The design gap: a character's numbers (attack to-hit and damage, a
spell's save and attack, computed values in feature text) lived only on the
shared world entry, so every later character showed the first's. The fix
keeps those numbers on the character's link to the entry (research R2, R3),
compares pieces without them (R4), and makes the attack flow, the play dock
and the actor's ability list read the link first. The reading gaps are
fixed in the `ddb-pdf` reader (version 3) and the 5e refine hook: the
elided save modifier form (R1), kind-first defences (R6), generic species
trait names (R7), Rage uses (R8) and feature choices (R9).

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024); TypeScript 5 / React 19.

**Primary Dependencies**: `thunderforge-sheet-import` (neutral reading and
planner), `thunderforge-system-dnd5e-sheet` (reader, also wasm),
`thunderforge-system-dnd5e` (refine hook), `thunderforge-server` (apply,
combat, GraphQL), sqlx, async-graphql.

**Storage**: PostgreSQL. One migration: `world_actor_abilities.details text`,
`world_actor_abilities.attack jsonb`, `world_actor_inventory.attack jsonb`,
all nullable.

**Testing**: TDD. `cargo test -p thunderforge-system-dnd5e-sheet`,
`-p thunderforge-sheet-import`, `-p thunderforge-system-dnd5e --lib`, server
`--lib` filtered to `sheet_import`, `combat::weapon`, `staged_content`,
`actor_abilities`; vitest for `characterRolls`; Playwright one file at a
time (`sheet-import-*`, `dndbeyond-import-*`).

**Target Platform**: server (Linux) and browser (wasm reader).

**Project Type**: web service + web app + system pack.

**Constraints**: the reader is pure and deterministic; no player sheet text in
committed tests; GraphQL changes are additive; 31 GB shared box: heavy steps
under the shared lock and watchdog.

**Scale/Scope**: ~6 reader functions, 4 refine rules, 1 planner change,
apply's two link writers, snapshot/rollback, the attack flow's part
builder, 3 GraphQL fields, 2 web files.

## Constitution Check

- **I. ECS owns simulation, React owns chrome**: untouched.
- **II. Plugin-modular engine**: untouched; 5e knowledge stays in the 5e
  pack (refine hook, reader); the neutral crate gains only a generic
  `identity` and two link fields.
- **III. Ownership at the data boundary**: the link columns are read through
  the existing actor-ability and inventory queries, which already check
  actor permission and GM-only filtering; the attack flow reads the
  attacker's own link only.
- **IV. Specs and ADRs before divergence**: this spec; no ADR changes
  (spec 046's attack contract keeps its shape; a link's effects replace the
  entry's for that actor only).
- **V. Verify before done**: native and wasm checks of the reader, server
  tests, `tsc`.
- **VI. Every feature is proven by its own slice**: joins `sheet-import`
  (`sheet-import-*`) and `dndbeyond-import`; no new slice. Run one file at a
  time per the brief.
- **VII. Telemetry**: none new.

**Post-design re-check**: unchanged; no violations.

## Project Structure

### Documentation (this feature)

```text
specs/122-import-attack-and-save-text/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/graphql.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-sheet-import/src/
├── character.rs   # ContentLink.details, ContentLink.attack
└── plan.rs        # ContentChange.identity; rehash/re-resolve; merge_link joins

packs/systems/dnd5e/sheet/
├── src/lib.rs        # VERSION "3"
├── src/fields.rs     # save modifiers (elided, "against"), defences kind-first, note text
├── src/content.rs    # choices joined, choice text to link.details, species trait names
└── tests/{read_party.rs, fixtures.rs, fixtures/party.rs, fixtures/*.pdf}

packs/systems/dnd5e/server/src/
├── sheet_import.rs        # link.attack, identity, details for numbered text, Rage uses
└── sheet_import_tests.rs  # (or a sibling test file)

crates/thunderforge-server/
├── migrations/202612221220000000_actor_link_numbers.{up,down}.sql
├── src/sheet_import/apply.rs, snapshot.rs, rollback.rs
├── src/combat/weapon.rs (+ callers)       # the link's effects first
├── src/graphql/types_abilities.rs, mutations_actor_abilities.rs
├── src/graphql/mutations_sheet_import.rs  # SheetContentLink.details, .attack
├── src/graphql/mutations_sheet_import_party_tests.rs   # NEW: two characters
└── .sqlx/

apps/thunderforge/schema.graphql
apps/web/src/
├── types/actorAbility.ts, api/actorAbilities.ts
├── components/world/PlayDock/characterRolls.ts (+ test)
├── pages/world/actor/ActorAbilitiesPanel.tsx
└── pages/world/actor/import/rows.ts (+ test)
docs/guides/dndbeyond-import.md
```

**Structure Decision**: existing layout of specs 048/119; one new server test
file and one new fixture module.

## Complexity Tracking

None.
