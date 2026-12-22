# Implementation Plan: Rules That Act — Conditions, Saving Throws, Resistances, and Knowing What Runs

**Branch**: `126-plan` (feature `126-rules-that-act`) | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/126-rules-that-act/spec.md`

## Summary

Make a system's conditions, saves and damage traits act at the table as
pack data the bundled engine runs, and give every rules entry an honest,
derived status with a coverage view and a test-suite gate.

- **Conditions (US1)**: `SystemCondition` gains a generic `effects`
  declaration (roll modifiers on declared roll targets, restrictions,
  speed, implications, damage traits, rule-text reminders) and `levels`. A
  pure evaluator in a new crate `thunderforge-rules` is called by the
  server's attack, save and check paths; every shaped roll records the
  condition as a facet. Conditions gain sources (manual or an active
  effect) and levels; implied conditions are derived. Critical hits become
  a declared combat rule (owner decision O1): the pack's default range
  (5e natural 20), widened by data on a creature or an ability, made by
  conditions, with the damage mode (dice twice by default, or double the
  total) a per-world GM setting, `worlds.critical_damage`.
- **Saves (US2)**: abilities and items gain a typed `rules` block (save,
  outcomes, repeat, concentration, duration). `callForSave` resolves every
  target's save on the server beside attacks and offers outcomes through
  spec 046's `world_offers` with three new kinds. A new
  `world_active_effects` table carries durations, concentration and
  repeated saves, driven from `advanceTurn`. "Players roll their own
  saves" is a world column.
- **Resistances (US3)**: damage rolls per typed part; a declared
  `damageTraits` rule adjusts each part before it is offered, recording
  rolled and applied amounts and reasons; immune conditions are never
  offered.
- **Status and coverage (US4)**: status is a pure function of an entry's
  data (never stored; "runs" only when every part of the rule text is
  expressed and nothing was guessed); GM marks are stored separately; a
  GM coverage page and `worldRulesCoverage`; the SRD 5.2.1 spells and
  creatures are generated into the pack by the product's own book reader
  and measured by a committed-baseline test whose numbers go to
  `marketing/rules-coverage.json`.

Details and alternatives: [research.md](research.md) R1–R20; owner
decisions O1–O4 at its end, all decided 2026-12-21.

## Technical Context

**Language/Version**: Rust (workspace edition, stable) for the rules crate,
combat, pack schema, content reader and server; TypeScript/React for the
web app; Node for the generator and metrics scripts

**Primary Dependencies**: Axum, async-graphql, sqlx (PostgreSQL),
`thunderforge-dice` (rewrite for `kh1`/`kl1`, doubled dice), schemars +
jsonschema (manifest validation), wasm-bindgen (rules and content crates in
the browser), Playwright

**Storage**: PostgreSQL; four migrations (research R19): condition
sources, entry rules, saves and effects, rules marks

**Testing**: `cargo test` per crate (pure, no stack); `make test-rust
STACK=checkout` for server modules; `pnpm e2e:rules` slice; vitest for
web units; the coverage gate test in the 5e pack crate

**Target Platform**: ThunderForge server (Linux container) and web app
(Chromium); rules and content crates also compile to wasm32

**Project Type**: web service + web app + game-system pack (monorepo)

**Performance Goals**: a save against 8 targets resolves with all offers in
< 1 s on the server (SC-006); the coverage view renders in < 10 s
(SC-005); status is computed per entry in microseconds (pure function)

**Constraints**: no pack code (ADR-029, FR-040); server is the only roller
(ADR-044); flag, never refuse (FR-003); no new LISTEN connection; ids-only
event payloads; telemetry by fixed labels only (VII); generated SRD
content only from the official PDF (`docs/source_guidelines.md`)

**Scale/Scope**: 15 conditions; all SRD 5.2.1 spells (~340) and creatures
(~330), generated (O3, decided; 16 creatures today); 4 kinds of entry in coverage; 3 new
event codes; 3 telemetry instruments

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Status |
|---|---|---|
| I. ECS owns simulation, React owns chrome | Adjudication is on the server and in the pure `thunderforge-rules` crate; React shows statuses, reasons and offers only; the engine keeps drawing markers (with a level badge) from server state | ✓ |
| II. Plugin-modular engine | Only `condition_markers` plugin changes (level badge), inside its own plugin | ✓ |
| III. Ownership & authorization at the data boundary | Every new mutation checks controller/GM on the server; new tables carry `created_by`/`updated_by` | ✓ |
| IV. ADRs and specs before divergent implementation | Spec 126 exists; ADR "Rules as declared effects, with derived status" lands with the feature (T004) | ✓ (task) |
| V. Verify before claiming done | Native `cargo check` for server/rules, wasm32 check for rules/content/combat, `tsc` for web; UI in a dev instance | ✓ |
| VI. Every feature proven by its own slice | New slice **`rules`** (`pnpm e2e:rules`): own prefix `rules-` (`rules-conditions`, `rules-saves`, `rules-resistances`, `rules-coverage`); neighbours `combat-attack.spec.ts` (attacks shaped by conditions), `combat-hit-points.spec.ts` (offers applied), `combat-turn-order.spec.ts` (end-of-turn saves), `system-conditions.spec.ts` (condition rows and markers), `book-import-review.spec.ts` (statuses in review), `genie-conditions.spec.ts` (another system unchanged). No standalone half: every behaviour crosses the server; the pure rules are proven stack-free by `cargo test -p thunderforge-rules`. The migrations touch existing tables (`world_actor_conditions` PK, `world_offers`), so the batch-end gate adds the `combat` and `game-systems` slices; not the full suite | ✓ |
| VII. Telemetry on, anonymous | `thunderforge.saves`, `thunderforge.offers`, `thunderforge.rules_coverage` with fixed values of allowed labels; no ids, names or roll values | ✓ |
| VIII. Assistants and the app do the same (constitution 1.10.0) | Reads, entry rules edits (including an ability's widened critical range) and GM marks are tools; rolling, saves, offers and effects stay `TABLE_RUNNING` (ADR-051) — VIII's "running the table" exception; `updateWorldPlayersRollSaves` and `updateWorldCriticalDamage` sit with `updateWorldAutoApplyNpcDamage` under `NOT_EXPOSED` R7 — VIII's "world setup switches" exception; each named in FR-043 | ✓ (amended 2026-12-21, O4) |

**Post-design re-check**: unchanged. The design adds no pack code, no
client authority and no second listener. O4 was resolved by the
constitution 1.10.0 amendment, so VIII no longer needs a Complexity
Tracking row.

## Project Structure

### Documentation (this feature)

```text
specs/126-rules-that-act/
├── spec.md
├── plan.md               # this file
├── research.md           # R1–R20, owner decisions O1–O4
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── pack-manifest.md  # manifest additions, validation, 5e conditions table
│   ├── graphql.md        # queries, mutations, MCP classification, events, UI parity
│   └── coverage-json.md  # baseline and published numbers
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/thunderforge-rules/                    # NEW pure crate (native + wasm)
├── src/manifest.rs                           # condition effects, combat additions, rulesPhrases shapes
├── src/block.rs                              # RulesBlock (entry rules)
├── src/conditions.rs                         # effective set, implications, roll modifiers
├── src/saves.rs                              # dc, modifier, judge, outcomes
├── src/traits.rs                             # per-part damage adjustment
├── src/status.rs                             # RulesStatus, coverage sums
└── src/*_tests.rs
crates/thunderforge-pack-system-spec/src/     # re-export + validate_rules_content
crates/thunderforge-combat/src/               # critical, per-part damage
crates/thunderforge-content/src/phrases.rs    # rulesPhrases reader
crates/thunderforge-server/
├── migrations/202612261000000000_condition_sources.{up,down}.sql
├── migrations/202612261000010000_entry_rules.{up,down}.sql
├── migrations/202612261000020000_saves_and_effects.{up,down}.sql
├── migrations/202612261000030000_rules_marks.{up,down}.sql
├── src/actor_conditions.rs                   # sources, levels, effective set
├── src/combat/attack_pg.rs, attack_hit.rs    # conditions, criticals, typed parts, traits
├── src/combat/save.rs, save_pg.rs            # NEW callForSave / rollSave
├── src/combat/effects_pg.rs                  # NEW active effects, turn boundary, concentration
├── src/combat/offers.rs, records.rs          # new offer kinds
├── src/rules/{status,coverage,marks}.rs      # NEW resolvers' logic
├── src/graphql/{mutations_saves,rules}.rs    # NEW resolvers
├── src/graphql/mcp_surface_tables.rs         # classification
├── src/world_events.rs, telemetry/*          # codes 50–52, instruments
crates/thunderforge-telemetry-policy/src/lists.rs
packs/systems/dnd5e/
├── system.json                               # effects, combat additions, rulesPhrases, trait fields
├── srd/spells.json, srd/creatures.json       # GENERATED (R16, O3)
├── rules-coverage.json                       # gate baseline
└── server/src/rules_coverage_tests.rs
apps/web/src/
├── components/world/PlayDock/SaveFlow/**     # NEW call/roll saves
├── components/world/PlayDock/OfferPrompt/**  # new offer kinds, parts
├── components/rules/RulesStatusBadge.tsx     # NEW status + unexpressed parts
├── pages/world/rules/RulesCoveragePage.tsx   # NEW, lazy route
├── components/import/BookReview.tsx          # statuses before keeping
├── components/campaign/CampaignSettingsPanel.tsx
└── engine/world/sync/playPanels.ts           # event codes
apps/web/e2e/rules-*.spec.ts                  # NEW slice specs
scripts/srd/generate.mjs                      # NEW generator (R16)
scripts/rules-coverage-metrics.mjs            # NEW (R15)
scripts/e2e/slices.json, package.json         # `rules` slice, e2e:rules scripts
marketing/rules-coverage.json                 # generated
docs/adrs/<date>-<n>-rules_as_declared_effects.md
docs/guides/rules-that-act.md                 # GM guide: statuses, coverage, saves
```

**Structure Decision**: rules logic is a new pure crate in `crates/`
(shared by server, browser import review and tests, like
`thunderforge-combat`); server modules sit beside the existing attack code;
5e data stays in its pack. The web app gains one lazy page and components
in the existing PlayDock and import areas.

**Slice**: `scripts/e2e/slices.json` gains `rules` (own `rules-`;
neighbours as in the Constitution Check, each with its seam; `paths`:
`crates/thunderforge-rules/**`, `crates/thunderforge-server/src/{combat/save*,combat/effects*,rules/**}`,
`apps/web/src/components/rules/**`, `apps/web/src/pages/world/rules/**`,
`apps/web/src/components/world/PlayDock/SaveFlow/**`), and `package.json`
gains `e2e:rules` and `e2e:rules:integration`.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| A new crate, `thunderforge-rules` | Status must be computed identically in the browser (import review, FR-035), the server and the 5e coverage test; condition and trait evaluation are shared by attack and save paths | Putting it in `thunderforge-combat` would make `thunderforge-content` (the importer) depend on the whole combat crate |
