# Research: Rules That Act

The inventory below was taken from the code on main at `3a0d9ff2`
(2026-12-21). Every decision names the code it builds on. Decisions are
numbered R1–R20; the owner's decisions are at the end.

## Inventory (what exists)

| Area | What is there | What is missing for spec 126 |
|---|---|---|
| Conditions in the pack | `SystemCondition { id, label, description?, marker }` in `crates/thunderforge-pack-system-spec/src/conditions.rs:23-35`, `deny_unknown_fields`; 5e declares 15 (`packs/systems/dnd5e/system.json:1616`), genie declares 3 | No effects. Exhaustion is on/off, with no levels |
| Conditions on creatures | `world_actor_conditions(actor_id, condition_id, applied_by, created_at, PK(actor_id, condition_id))`, migration `202610041200000000`; `actor_conditions.rs` `apply_pg`/`clear_pg`; GraphQL `applyActorCondition`/`clearActorCondition` (GM only, `TABLE_RUNNING`); markers drawn by `crates/thunderforge-engine/src/plugins/condition_markers.rs` | No source, level or duration; nothing in the rules reads them (MVP.md L342-344) |
| Attacks | `thunderforge-combat` (pure, wasm too): `attack_formulas`, `roll`, `judge` (tie hits), `damage_source` (joins damage formulas `(a)+(b)`), flags in `records.rs`; server `make_attack_pg` → `record_attack_pg` → `attack_hit.rs` `roll_hit_damage_pg`/`settle_hit_pg` | No critical hits anywhere; no damage types; one total per hit |
| Advantage | `thunderforge_canvas_core::roll_facets::Advantage`; 5e `shape_d20` (`packs/systems/dnd5e/server/src/roll_facets.rs:123`) maps it to `kh1`/`kl1`; `AttackInput.advantage` is chosen by the attacker; `world_roll_records.facets TEXT[]` records why a roll was shaped | Nothing server-side adds advantage from a condition |
| Offers | `world_offers` (kind `damage`/`healing`, amount ≥ 0, status `pending/taken/declined/applied`, `resolved_on_behalf`); `resolve_offer_pg` (`combat/offers.rs:66`); `worlds.auto_apply_npc_damage` and `world_combats.auto_apply` | No condition or ending offers; no rolled-vs-applied breakdown |
| Turns | `advance_turn_impl` (`graphql/mutations_combat.rs:570`) → `budget::start_turn_pg` | No end-of-turn hook |
| Saves | 5e `checks` group `saves` (`saveStrength` … `saveCharisma`) rolled by `rollCheck`; `proficiency_data.saving_throw_*`; `spell_data.spell_save_dc`; spec 122 writes `{save_dc, save_ability}` into the actor link's `attack` jsonb (`packs/systems/dnd5e/server/src/sheet_import.rs:680-700`) | Nothing resolves a save against a DC |
| Damage traits | 5e `trait_data.resistances/immunities/vulnerabilities/condition_immunities` already declared (`system.json:1089-1120`), filled by sheet import; `damageTypes` (13) at top level | Nothing reads them; `stat-blocks.json` has none for its 16 creatures |
| Effects | `world_ability_effects`/`world_item_effects` (`effect_type IN ('heal','damage','modifier','attack_roll')`, `formula`, `target`) | No damage type, no save, no condition |
| Book import | `crates/thunderforge-content` (wasm + native) reads `contentPatterns`; review in `apps/web/src/components/import/BookReview.tsx`; commit `createCompendiumFromImport` | Reads no saves, resistances or condition immunities |
| Shipped SRD content | `packs/systems/dnd5e/stat-blocks.json`: 16 SRD 5.2.1 creatures, compiled into `stat_blocks.rs`, offered by `BestiaryDialog`; `srd.rs` holds skills, classes and spell slots | **No SRD spells ship. 16 of the SRD's creatures ship.** No SRD text is in the repo (`docs/source_guidelines.md` L7: digests live in the gitignored `research/`) |
| Status / coverage | Nothing (no "runs partly", no "needs a ruling" anywhere) | All of US4 |
| MCP | `mcp_surface_tables.rs`: `TABLE_RUNNING` (L437-501) holds `applyActorCondition`, `makeAttack`, `resolveOffer`, `rollCheck`, `advanceTurn`; `mcp_surface_tests.rs` requires every root field classified once | New fields must be classified |
| Telemetry | `crates/thunderforge-telemetry-policy/src/lists.rs` `INSTRUMENTS` (L191), attributes `kind`, `outcome`, `decision`, `reason` already allowed (L56); `telemetry/event_names.rs` asserts 40 event codes | No save or offer instrument |
| Marketing JSON | `marketing/*.json` written by `scripts/*-metrics.mjs` with `generatedAt`, `generatedBy`, `passed`, `host`; no regression gate | No rules coverage file |
| Event codes | `world_events.rs` highest is `SESSION_ENDED = 49` (on main and on `125-plan`) | — |
| Migrations | last on main: `202612231100000000_picture_reports` | — |

## Decisions

### R1 — The condition-effect format: generic modifiers on declared roll targets

**Decision**: `SystemCondition` gains an optional `effects` object and an
optional `levels` object. Effects are a closed, generic vocabulary that
names no 5e concept; every reference (a check group, a check id, a
condition id, a damage type) points at something the same manifest
declares, and validation fails if it does not:

- `rolls`: a list of `{ on, when?, apply }`.
  - `on`: `rolls_by` | `rolls_against`, with `kinds` from the existing
    `RollKind` (`to_hit`, `check`) and optional `checkGroups` /
    `checks` (ids from the manifest's `checks`, ADR-074).
  - `when`: `{ withinFeet?, beyondFeet?, sourceInSight? }`; a test the board
    can answer (distance from `world_attacks.distance`, the reach module).
    Anything else is a `ruling` entry, never a `when`.
  - `apply`: `advantage` | `disadvantage` | `auto_fail` |
    `crit_on_hit` | `penalty` (with `perLevel` for levelled conditions).
- `restrict`: any of `actions`, `bonus_actions`, `reactions`, `movement`,
  `speech`, `concentration` (the last ends concentration, R9).
- `speed`: `{ set: 0 }` | `{ minusPerLevel: n }` | `{ standUpCost: "half" }`.
- `implies`: condition ids.
- `damage`: `{ resistAll?: bool, immuneTypes?: [damage types],
  immuneConditions?: [condition ids] }` (Petrified).
- `ruling`: a list of `{ id, text }`: the parts of the rule the engine does
  not resolve, shown as reminders (US1-6) and counted by status (R12).
- `levels`: `{ max, endsAt? }` (Exhaustion: max 6).

The shapes live in a new pure crate, `crates/thunderforge-rules`
(`src/manifest.rs`), and `pack-system-spec` re-exports them, the way it
re-exports `thunderforge-combat/src/manifest.rs` (ADR-113). Every new struct
is `deny_unknown_fields` (ADR-029); the existing `SystemCondition` gets the
two new optional fields, so genie's three conditions still validate
unchanged (FR-042). The combat block (`SystemCombat`) gains optional
`critical`, `advantage`, `saves` and `damageTraits` (R2, R5, R8, R10).

**Rationale**: ADR-062 (packs extend the engine with data), ADR-060 (one
contract that names no system's concepts), FR-042. References checked
against the manifest's own `checks`, `conditions` and `damageTypes` keep a
pack from declaring an effect the engine would silently ignore.

**Alternatives**: a 5e-shaped struct (`attacksAgainstHaveAdvantage: bool`)
— fails FR-042; an expression language — executable in all but name, and
ADR-029 forbids pack code; putting effects in the 5e server crate's
`roll_facets` — that crate is code, so other systems could never declare
conditions as data.

### R2 — Critical hits are a declared rule

**Decision** (owner decision O1, 2026-12-21):
`combat.critical: { natural: [20], rangeFrom: "trait_data.critical_range", damage: "roll_dice_twice" }`
declares what a critical is.

- **Range**: `natural` is the system's default faces (5e: 20). A creature
  widens it through the actor field `rangeFrom` names (5e
  `trait_data.critical_range`: the lowest natural roll that crits, e.g.
  19, set by a feature such as Improved Critical and its source named in
  `trait_data.critical_range_source`); an ability or item widens it for its
  own attacks through `RulesBlock.critical: { from, source? }`. The faces
  that crit are `natural` ∪ `from..=die max` for the lowest `from` that
  applies; a widening never narrows the default.
- **Conditions**: `crit_on_hit` (Paralyzed, Unconscious within 5 feet)
  makes any hit critical.
- **Damage**: the pack's `damage` is the default mode; a world may choose
  the other with `worlds.critical_damage` (R7b). `roll_dice_twice` rolls
  the formula's dice twice, modifiers once, through `thunderforge-dice`'s
  rewrite (`2d6+3` → `4d6+3`); `double_total` rolls once and doubles the
  whole total, modifiers included (`2d6+3` rolled 10 → 20, the owner's
  "straight x2").
- **Reasons**: the attack record's facets say why it crit:
  `critical:natural:<face>`, `critical:range:<from>:<actor|ability|item>`,
  `condition:<id>:crit_on_hit`, plus `critical_damage:<mode>`.

`world_attacks.outcome` gains `critical`. A system that declares no
`critical` has none and shows no setting (genie, today's behaviour).

**Rationale**: US1's "a melee hit within 5 feet is a critical hit" has no
meaning without a critical, and none exists today (grep finds no crit in
the combat crate or server). The owner: "Conditional typically a nat 20
crits but some feats or abilities let you crit on 19 and its up to the dm
if its double damage (straight x2) or roll for damage twice".

**Alternatives**: auto-crit only, no natural crits — internally odd and not
SRD; hard-coding 20 — 5e-shaped; a per-system setting for the damage mode —
the owner put it in the GM's hands per world; a widened range as a
condition — it is a standing feature, not a state.

### R3 — Applying conditions to rolls: one evaluator, server-side

**Decision**: `thunderforge-rules::conditions::modify(roll, actor_side,
target_side, distance)` takes the effective conditions of both creatures
(R4), the roll's kind and check, and the distance, and returns
`{ advantage, auto_fail, crit_on_hit, penalty, reasons: [ConditionReason] }`.
The server calls it in `make_attack_pg`, in the save path (R6) and in
`roll_check_impl`, and combines it with the attacker's own choice using the
declared `combat.advantage` rule (`"cancel"` for 5e: any advantage and any
disadvantage give a normal roll). Each reason is recorded as a facet id
`condition:<id>:<effect>` in `world_roll_records.facets`, so the roll card
names the condition (FR-002) through the existing facet labels.

**Rationale**: the server is the only authority for rolls (ADR-044); facets
already carry "why this roll was shaped" to every client.

**Alternatives**: client-side advantage hints — the client would be the
source of truth; a new reasons column — duplicates facets.

### R4 — Condition sources, implied conditions, levels and durations

**Decision**: `world_actor_conditions` gets a source: the primary key
becomes `(actor_id, condition_id, source_key)`, where `source_key` is
`'manual'` or the id of the active effect that imposed it (R9). A condition
holds while any row holds it (edge case: two sources). Implied conditions
are **derived** at evaluation time from `implies`, never stored, so ending
Paralyzed ends its Incapacitated and leaves an Incapacitated applied on its
own (FR-004). `level SMALLINT NULL` holds a levelled condition's level
(Exhaustion); applying it again raises the level up to `levels.max`.
Durations belong to the effect that imposed the condition (R9); a manual
condition has none and is ended by people.

**Rationale**: deriving implications is the only way removal is exact
(stored copies would need their own provenance); sources make the two-source
edge case a row count.

**Alternatives**: a stack counter column — loses which source ended;
storing implied rows with `implied_by` — duplicate state that can drift.

### R5 — Flag, never refuse: actions and movement

**Decision**: `restrict` and `speed` produce flags the way the action
economy does (`flags_before_spend`, `FLAG_OVERSPENT`): new flags
`condition_forbids_action`, `condition_forbids_reaction`,
`condition_forbids_movement`, `condition_speed` (with the condition named
in the record). The attack is recorded with the flag; movement shows the
condition's speed in the budget text. Nothing is refused (FR-003, spec 046
FR-045).

**Alternatives**: refusing — contradicts FR-003.

### R6 — Where saves resolve: the server, beside attacks, reusing offers

**Decision**: a new server module `crates/thunderforge-server/src/combat/save*.rs`
beside `attack*.rs`, with the pure parts (`dc`, `modifier`, `judge_save`,
`outcomes`) in `thunderforge-rules::saves`. A new mutation `callForSave`
(the caster's one action, FR-011, US2-4) takes a source (ability or item
with a declared save, or a GM's ad-hoc save for a trap) and up to N targets,
and in one transaction for each target:

1. resolves the modifier: the system's declared save check for the ability
   (`combat.saves.checks` maps ability → check id, so `rollCheck`'s formula
   and bindings are reused); with no check, the ability modifier; with
   neither, the save is recorded `needs_modifier` and the GM is asked
   (edge case);
2. applies condition effects (R3) and `auto_fail`, and the creature's
   standing save modifiers from the field `combat.saves.modifiersFrom`
   names (5e `proficiency_data.saving_throw_modifiers`, already filled by
   sheet import): an entry with no `condition` text applies (advantage,
   disadvantage or bonus, said in the reasons); one with `condition` text
   ("against spells") is shown as a reminder, never applied by guess
   (US2-6, FR-031);
3. rolls (or waits: R7), compares with the DC, writes a `world_saves` row;
4. builds the outcome (R8, R10) and offers it through `insert_offer_pg` with
   the new kinds `condition` and `condition_end`/`effect_end`, linked by
   `save_id`.

`resolveOffer` is reused unchanged in shape: taking a `condition` offer
applies the condition with the effect as its source; taking a
`condition_end` removes that source's row. GM take/decline on behalf (spec
046 FR-009) and auto-apply for NPCs (FR-006, now covering every offer
kind, FR-041) come for free.

**Rationale**: the offer table already carries persistence (FR-008),
on-behalf resolution and redaction; a save's outcome is just another offer.

**Alternatives**: a separate save-offer table — duplicates `resolve_offer_pg`
and the pending-offers query; applying outcomes directly — violates FR-041.

### R7 — "Players roll their own saves": a world column, off by default

**Decision**: `worlds.players_roll_saves BOOLEAN NOT NULL DEFAULT false`,
set by `updateWorldPlayersRollSaves` from `CampaignSettingsPanel` beside
the NPC auto-apply checkbox. When on, a save whose target is a player
character is written `awaiting_roll`; its controller (or a GM on their
behalf) calls `rollSave(saveId)`; the server still rolls (ADR-044) and the
outcome follows that roll. NPC saves are always rolled at once.

**Rationale**: it mirrors `auto_apply_npc_damage` (a core world column, not a
system setting) because saves are not a 5e concept; the spec's assumption
fixes the default.

**Alternatives**: a `world_system_settings` key — per-system for a generic
rule; per-character — the spec says a world setting.

### R7b — Critical damage mode: a world column, the pack's default

**Decision**: `worlds.critical_damage TEXT NULL CHECK (critical_damage IN
('roll_dice_twice','double_total'))`; null means the pack's
`combat.critical.damage` (5e: `roll_dice_twice`). Set by
`updateWorldCriticalDamage(worldId, mode)` (GM; `mode` null resets to the
default) from `CampaignSettingsPanel` beside NPC auto-apply and players
roll their own saves, shown only when the world's system declares
`combat.critical`. Every critical damage roll in the world reads it,
whatever made the hit critical. Listed `NOT_EXPOSED` with R7's reason: a
world setup switch that decides how the table runs, app-only under
Constitution VIII 1.10.0.

**Rationale**: mirrors R7; a nullable column keeps "the system's default"
distinct from "the GM chose the default", so a pack can change its default
without overwriting a GM's choice.

**Alternatives**: a `world_system_settings` key — the rule is generic to
any system that declares criticals; not null with a default — loses the
distinction above.

### R8 — The save declaration on an entry

**Decision**: abilities and items get a `rules JSONB NULL` column holding a
`RulesBlock` (typed in `thunderforge-rules`, `deny_unknown_fields`):

```text
save:        { ability, dc: { fixed } | { from: "caster" }, onFail, onSuccess }
outcome:     { damage: "full" | "half" | "none", conditions: [id], ruling?: text }
repeat:      { at: "end_of_turn" | "start_of_turn", ends: "condition" }
concentration: bool
duration:    { rounds } | { until: "end_of_next_turn" | "start_of_next_turn" } | { minutes }
parts:       [{ text, expressedBy: "save" | "damage" | "condition:<id>" | ... | null }]
```

`dc.from: "caster"` reads the system's declared DC field
(`combat.saves.dcFrom`: 5e `spell_data.spell_save_dc`). Damage stays in
`world_ability_effects` rows, which gain `damage_type TEXT NULL` (a type the
system declares). Spec 122's `{save_dc, save_ability}` on actor links is
read into `save` by the same mapping when a link is adopted, so an imported
character's Hold Person arrives with its save.

**Rationale**: attack fields already live on the ability/item rows
(spec 046); one typed jsonb column keeps the save's nested shape whole and
lets the browser (import review) and the server validate with one type.

**Alternatives**: new `effect_type`s per part — a save's outcome is not a
formula; separate columns — the outcome shape is nested.

### R9 — Active effects: concentration, durations and repeated saves

**Decision**: a new table `world_active_effects` (one row per effect a
source keeps running on the board): caster token and actor, source ability
or item, `concentration`, duration end (`ends_round`, `ends_combatant_id`,
`ends_at` = `start`/`end` of that combatant's turn), the repeat save
(ability, DC, timing) and status (`active`/`ended`, `ended_reason`).
Conditions imposed by the effect carry its id as `source_key` (R4).

- **Turn boundaries**: `advance_turn_impl` calls a new
  `effects::turn_boundary_pg(conn, combat, ended, started)` in the same
  transaction: repeated saves at the end of the ended creature's turn are
  rolled (R6) and a success offers `condition_end`; durations that end at
  that boundary end on their own, emit `EFFECT_CHANGED` with
  `ended_reason = duration`, and the play log (`AttackLog`) announces it
  from the ended row, naming the effect
  (O2, the recommendation, recorded as the default 2026-12-21).
- **Concentration**: when a damage offer to a concentrating caster is taken
  or applied, `settle` rolls the declared concentration save
  (`combat.saves.concentration: { ability, dc: { base: 10, halfDamage: true, max: 30 } }`);
  failure offers `effect_end` to the caster's controller. A condition with
  `restrict: concentration` (Incapacitated in 5.2.1) offers `effect_end`
  the moment it holds. Starting a new concentration effect ends the
  caster's previous one, said in the record.
- **Ended effects**: ending removes every condition row whose `source_key`
  is the effect, and pending repeated saves for it are not rolled (edge
  case).
- **No turn order**: durations are shown and ended by people (edge case).

**Rationale**: concentration and durations are properties of the casting,
not of a condition; keying condition rows to the effect makes "the
condition ends" one delete.

**Alternatives**: a duration column on `world_actor_conditions` — cannot
model one casting holding conditions on four bandits; an in-memory timer —
not durable, not multi-process.

### R10 — Resistance, vulnerability and immunity; rounding

**Decision**: `combat.damageTraits` declares where a creature's traits are
read (`{ resistances, vulnerabilities, immunities, conditionImmunities }`,
each a field path, 5e `trait_data.*`) and the arithmetic
(`{ rounding: "down", order: ["half_on_success", "resistance", "vulnerability"] }`).
Damage is rolled per part (one part per damage effect, with its
`damage_type`), and each part is adjusted on its own:
immunity → 0; else halve for a successful "half damage" save, then halve
for resistance, then double for vulnerability, rounding as declared after
each halving. The offer records `rolled_amount`, `amount` (applied) and
`parts` (`[{type, rolled, applied, reasons}]`). Conditions with
`damage.resistAll` (Petrified) count as resistance. A condition the target
is immune to is not offered and the save record says why (FR-021). Damage
with no type is not adjusted and says "untyped".

**Rationale**: SRD 5.2.1 rounds down and applies resistance before
vulnerability; declaring both keeps the engine system-neutral. Per-part
rolling is what US3-4 needs; `damage_source` joining formulas into one
total is why it changes.

**Alternatives**: adjust the total — wrong for mixed types; round per hit
— wrong with two parts.

### R11 — Unknown distance (theatre of the mind)

**Decision**: when the attack has no measured distance (no scene positions)
and a condition's effect has `withinFeet`/`beyondFeet`, the attack input's
new `declaredWithinFeet: Option<bool>` (asked by the attack flow before
submitting) decides it, and the record carries the flag
`distance_declared` (a ruling). With no answer the effect is not applied
and the flag `distance_unknown` is shown.

### R12 — Rules status: derived from data alone, never stored

**Decision**: `thunderforge-rules::status::of(entry, manifest) -> RulesStatus`
is a pure function over the entry's `rules` block, its effects and its rule
text, computed when read (GraphQL field `rulesStatus` on abilities, items,
compendium entries and conditions; in the browser over wasm during import
review). The rule text is cut into parts (sentences, by the same splitter
the importer uses); each part is either `expressedBy` a declared piece the
engine resolves, or unexpressed. Status:

- **runs**: at least one expressed part, no unexpressed part, every
  referenced effect kind is one the engine resolves, and no reference was
  guessed (`guessed: true` from a fuzzy importer match counts as
  unexpressed). FR-031.
- **runs partly**: some parts expressed, some not; the unexpressed ones are
  returned by text (US4's "difficult terrain needs a ruling").
- **needs a ruling**: nothing expressed, or a GM mark (R13), or any
  self-check failure (an effect referencing something the manifest does
  not declare, a `parts` list that does not cover the whole text). FR-031,
  US4-4.

An entry with rule text but no `parts` accounting is never "runs". A
condition's status comes from its `effects` plus `ruling` list (a
condition with `ruling` items is "runs partly").

**Rationale**: storing a status would let it drift from the data; deriving
it makes FR-031 a property of one function that tests can hold. The
coverage view sums the same function.

**Alternatives**: a stored column refreshed on write — stale after a
manifest change; status written by the importer — the importer would grade
itself.

### R13 — GM marks

**Decision**: `world_rules_marks(world_id, entry_kind, entry_id, marked_by,
note, created_at, PK(world_id, entry_kind, entry_id))`. A mark forces
"needs a ruling" and is reported separately (`markedByGm: true`); there is
no mark that raises a status (FR-032). `setRulesMark`/`clearRulesMark`
mutations, GM only. Condition entries are keyed by condition id.

### R14 — The coverage view

**Decision**: `worldRulesCoverage(worldId)` (GM only) returns, per kind
(`spell`, `monster_ability`, `item`, `condition`), counts for runs / runs
partly / needs a ruling / of which GM-marked, and the missing effect kinds
ranked by how many entries they would move (each unexpressed part carries
a `missingKind` from a fixed list: `save_with_condition`, `area`,
`difficult_terrain`, `forced_movement`, `summon`, `healing_rider`,
`sight_rule`, `other`). Kinds: spells are abilities with classification
`spell`; monster abilities are abilities attached to non-player actors;
items are world items with effects; conditions are the system's. Entries
in compendiums attached to the world are counted under their kind. It is
computed on request (pure function per entry; a world of a few thousand
entries is milliseconds) and the page is `apps/web/src/pages/world/rules/RulesCoveragePage.tsx`,
lazy-loaded (SC-005).

### R15 — The test-suite coverage gate and the published numbers

**Decision**: a test in `packs/systems/dnd5e/server/src/rules_coverage_tests.rs`
computes R12 over every shipped SRD entry (conditions, spells, monster
abilities, monsters' traits) and compares with the committed baseline
`packs/systems/dnd5e/rules-coverage.json` (per-entry status plus shares).
It fails when any entry's status drops or any share falls (FR-034).
Raising the baseline is a deliberate command,
`node scripts/rules-coverage-metrics.mjs --write`, which also writes
`marketing/rules-coverage.json` in the marketing format (`generatedAt`,
`generatedBy`, `passed`, then `shares` per kind and the SC-002/SC-003
percentages), generated, never transcribed.

**Alternatives**: a share-only gate — an entry could regress while another
improves; numbers in MVP.md by hand — transcribed.

### R16 — Getting SRD 5.2.1 spells and monsters into the pack

**Finding**: SC-002 and SC-003 are measured over shipped content, and the
pack ships 16 creatures and no spells.

**Decision**: generate the content from the official SRD 5.2.1 PDF
(CC-BY-4.0) with the product's own book reader, so the numbers measure the
reader and "no hand edits" is literally true:

1. The official PDF is fetched to the gitignored `research/srd-5.2.1/`
   (`docs/source_guidelines.md` L24: the official SRD only, never a
   transcription) with its SHA-256 recorded.
2. `scripts/srd/generate.mjs` runs the import reader path used by
   `apps/web/src/services/bookImport.ts` (PDF lines → `thunderforge-content`
   wasm with the 5e `contentPatterns` and the new `rulesPhrases`, R17) and
   writes `packs/systems/dnd5e/srd/spells.json` and
   `packs/systems/dnd5e/srd/creatures.json`, each with
   `source`, `licenseName`, the verbatim attribution
   (`docs/source_guidelines.md` L62, `legal.attributionText`), the PDF hash
   and `generatedBy`. Nothing in them is edited by hand; a fix is a reader
   or pattern change and a regeneration.
3. `stat-blocks.json` (hand-checked, 16) keeps its role in the bestiary and
   gains the four trait arrays for its creatures from the generated file
   by the same generator (a merge step, not an edit); the bestiary lists
   the generated creatures too.
4. The web side loads `srd/*.json` with a dynamic import (lazy), never in
   the initial bundle; the server compiles them in like `stat-blocks.json`.

The whole SRD ships (owner decision O3, 2026-12-21): every SRD 5.2.1 spell
and creature, generated as above, never hand-edited, with the CC-BY-4.0
attribution, loaded lazily in the browser.

**Alternatives**: hand-authoring JSON — every entry would be a hand edit
and SC-002/SC-003 would measure typing; measuring only the 16 creatures —
SC-003 says "the SRD 5.2.1 monsters".

### R17 — Reading saves and traits from text: declared phrases

**Decision**: the manifest gains `rulesPhrases`: a list of
`{ id, kind, template, yields }` where `template` is literal words with
typed slots (`{ability}`, `{dc}`, `{condition}`, `{damageType}`,
`{damageTypes}`, `{dice}`, `{n}`), each slot drawn from the manifest's own
vocabularies, matched against one whole normalised sentence (no partial or
fuzzy match, so nothing is guessed). `yields` is a `RulesBlock` fragment.
Creature fields `resistances`, `vulnerabilities`, `immunities` (5.2.1
prints damage and condition immunities in one "Immunities" line) are added
to the 5e `creature` content pattern and split by vocabulary. A sentence no
phrase matches becomes an unexpressed part; a trait word not in the
vocabulary makes the creature "runs partly", naming it (edge case). The
reader is `thunderforge-content::phrases`; the import review shows each
entry's status before keeping (FR-035).

**Alternatives**: regexes in the pack — executable in spirit and fragile;
hard-coded English in the reader — 5e-shaped (ADR-096 moved such words
into the manifest).

### R18 — World events

**Decision**: three codes, payload ids only (as `ATTACK_MADE`):

| Code | Name | Payload | Emitted when |
|---|---|---|---|
| 50 | `EVENT_CODE_SAVE_MADE` (`save_made`) | `{"saveId"}` | a save is recorded, rolled after awaiting, or answered with a modifier |
| 51 | `EVENT_CODE_EFFECT_CHANGED` (`effect_changed`) | `{"effectId"}` | an active effect starts or ends |
| 52 | `EVENT_CODE_RULES_MARK_CHANGED` (`rules_mark_changed`) | `{"entryKind","entryId"}` | a GM marks or unmarks an entry |

Offers keep `OFFER_CHANGED` (30); condition rows keep `ACTOR_SHEET_CHANGED`
(26) and `TOKEN_CHANGED` (14). `event_names.rs` goes from 40 to 43 codes.
If another branch takes 50-52 first, the next free numbers are used; the
names are what the tasks fix.

### R19 — Migrations

Every name is later than `202612231100000000_picture_reports` and unique
across local branches (checked 2026-12-21; re-checked at T001, which moved
them from `20261224…` to `20261226…` so they also sort after spec 125's
planned `202612251000000000_connection_sharing`):

| Migration | Contents |
|---|---|
| `202612261000000000_condition_sources` | `world_actor_conditions.source_key` (default `'manual'`), `level`; new PK |
| `202612261000010000_entry_rules` | `world_abilities.rules`, `world_items.rules`, `world_ability_effects.damage_type`, `world_item_effects.damage_type`, `compendium_entries.rules` |
| `202612261000020000_saves_and_effects` | `world_active_effects`, `world_saves`, `worlds.players_roll_saves`, `world_attacks` outcome `critical`, `world_offers` kinds + columns |
| `202612261000030000_rules_marks` | `world_rules_marks` |

### R20 — Telemetry and MCP

**Telemetry** (FR-044, Constitution VII), three instruments added to
`INSTRUMENTS`, labels from the existing allow-list only:

| Instrument | Type | Labels (fixed values) |
|---|---|---|
| `thunderforge.saves` | counter | `outcome`: `success`, `failure`, `auto_fail`, `awaiting`, `needs_modifier` |
| `thunderforge.offers` | counter | `kind`: `damage`, `healing`, `condition`, `condition_end`, `effect_end`; `decision`: `made`, `taken`, `declined`, `applied` |
| `thunderforge.rules_coverage` | histogram (share 0-1) | `kind`: `spell`, `monster_ability`, `item`, `condition`; `outcome`: `runs`, `partly`, `ruling` |

No world, entry or condition id, no name and no roll value is sent.

**MCP** (Constitution VIII, FR-043): reads `rulesStatus` (a field on the
entry types) and `worldRulesCoverage` are tagged `world:read`; entry rules
edits `setAbilityRules`/`setItemRules` are tagged `items:write` (as
`setAbilityAttack`); `setRulesMark`/`clearRulesMark` are tagged
`items:write` (the GM's own judgement about content, which an assistant may
record for its GM). `callForSave`, `rollSave`, `answerSaveModifier`,
`endActiveEffect` join `TABLE_RUNNING` with R0; `updateWorldPlayersRollSaves`
and `updateWorldCriticalDamage` join `NOT_EXPOSED` with R7 like
`updateWorldAutoApplyNpcDamage` (world setup switches). The
creature's traits are edited through the existing `updateActorSystemData`
tool. The rolls being app-only is the existing ADR-051 boundary, named in
FR-043; both it and the world setup switches are exception kinds
Constitution VIII names since 1.10.0 (O4).

## Owner decisions

All four decided on 2026-12-21 (spec Clarifications, Session 2026-12-21).

- **O1 — Natural 20s.** Spec 126 needs critical hits for conditions
  (Paralyzed, Unconscious). Should a natural 20 also be a critical hit for
  every attack in 5e (an attack-flow change spec 046 never made)?
  *Recommendation*: yes; the pack declares `critical.natural: [20]`, which
  is SRD 5.2.1, and a critical that exists only through conditions would
  surprise everyone at the table.
  **Decided** (owner, 2026-12-21), wider than asked: "Conditional typically
  a nat 20 crits but some feats or abilities let you crit on 19 and its up
  to the dm if its double damage (straight x2) or roll for damage twice".
  The pack declares the default range (5e natural 20); a creature's
  features or an ability widen it as data; conditions make hits critical;
  the damage mode (dice twice by default, or double the total) is a
  per-world GM setting, app-only and `NOT_EXPOSED` (R2, R7b; FR-007,
  FR-008).
- **O2 — Durations that run out.** FR-005 says a duration "MUST end" at its
  turn boundary, while FR-041 makes every outcome on a creature an offer.
  Does a duration's end happen on its own, or is it offered?
  *Recommendation*: it ends on its own, announced in the log with the
  effect named, because the rule's own clock is not an adjudication; a GM
  can reapply. Repeated saves and lost concentration stay offers (FR-012,
  FR-013).
  **Decided** as recommended: not put to the owner; recorded as the
  default unless the owner objects (FR-005, R9).
- **O3 — Ship the SRD's spells and creatures.** SC-002 and SC-003 measure
  shipped content, and today only 16 creatures and no spells ship. Ship all
  SRD 5.2.1 spells (~340) and creatures (~330), generated from the official
  PDF by the product's own reader (R16), loaded lazily on the web side?
  *Recommendation*: yes, generated as in R16; it is CC-BY-4.0 with the
  attribution the manifest already carries, and it gives SC-002/SC-003 an
  honest denominator.
  **Decided** (owner, 2026-12-21): yes, the whole SRD 5.2.1, as R16
  (FR-036).
- **O4 — Constitution VIII's exception list.** VIII allows exceptions only
  for sign-in, account security and secrets, yet `TABLE_RUNNING` (ADR-051:
  assistants never run the table) keeps rolls, saves and offers app-only,
  and FR-043 relies on it. *Recommendation*: amend VIII (MINOR) to name
  "running the table (ADR-051)" as an exception kind, so this spec and
  every earlier `TABLE_RUNNING` entry stand on the constitution rather than
  beside it. The same holds for world-setup writes kept app-only under
  `NOT_EXPOSED` R7 (`updateWorldAutoApplyNpcDamage` today,
  `updateWorldPlayersRollSaves` here). Spec 126 does not edit the
  constitution itself.
  **Decided** (owner, 2026-12-21): constitution 1.10.0 amends VIII to name
  running the table and world setup switches as exception kinds; the plan's
  violation is dropped.
