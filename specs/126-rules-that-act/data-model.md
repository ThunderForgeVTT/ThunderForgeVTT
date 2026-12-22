# Data Model: Rules That Act

Decisions referenced as R*n* are in [research.md](research.md). Every new
table carries `created_by`/`updated_by` and timestamps (Constitution III)
unless it is an append-only record that names its actor in another column.

## Pack data (manifest, `thunderforge-rules::manifest`, re-exported by `pack-system-spec`)

### SystemCondition (existing, extended)

| Field | Type | Notes |
|---|---|---|
| `id`, `label`, `description`, `marker` | existing | unchanged |
| `effects` | `ConditionEffects?` | R1; absent = a label, as today |
| `levels` | `{ max: u8, endsAt?: u8 }?` | R4; Exhaustion `max: 6` |

`ConditionEffects` (`deny_unknown_fields`):

| Field | Type | Validation |
|---|---|---|
| `rolls` | `[RollEffect]` | `kinds` ⊂ {`to_hit`, `check`}; `checkGroups`/`checks` exist in `checks` |
| `restrict` | `[Restriction]` | closed enum: `actions`, `bonus_actions`, `reactions`, `movement`, `speech`, `concentration` |
| `speed` | `SpeedEffect?` | `set` ≥ 0; `minusPerLevel` > 0 only with `levels` |
| `implies` | `[condition id]` | ids exist; no cycles |
| `damage` | `{ resistAll?, immuneTypes?: [damage type], immuneConditions?: [condition id] }?` | types exist in `damageTypes`; conditions exist |
| `ruling` | `[{ id, text }]` | ids unique within the condition; text non-blank |

`RollEffect`: `{ on: rolls_by|rolls_against, kinds, checkGroups?, checks?, when?: { withinFeet?, beyondFeet?, sourceInSight? }, apply: advantage|disadvantage|auto_fail|crit_on_hit|penalty, value?, perLevel? }`.
`crit_on_hit` only with `on: rolls_against`, `kinds: [to_hit]`.
`penalty` requires `value` or `perLevel`.

### SystemCombat (existing, extended)

| Field | Type | Notes |
|---|---|---|
| `critical` | `{ natural: [u8], rangeFrom?: field path, damage: "roll_dice_twice"\|"double_total" }?` | R2 (O1): `natural` the default faces; `rangeFrom` the actor field holding the lowest natural roll that crits; `damage` the default mode a world may override (R7b) |
| `advantage` | `"cancel"`? | R3; absent = attacker's choice only |
| `saves` | `{ checks: {ability → check id}, dcFrom: field path, modifiersFrom?: field path, concentration?: { ability, dc: { base, halfDamage, max } } }?` | R6, R9; check ids exist |
| `damageTraits` | `{ resistances, vulnerabilities, immunities, conditionImmunities: field path; rounding: "down"|"up"; order: [step] }?` | R10; field paths exist in `data_types` |

### rulesPhrases (new top-level, R17)

`[{ id, kind: "spell"|"creature"|"ability"|"item", template, yields: RulesBlock fragment }]`.
Slots: `{ability}`, `{dc}`, `{condition}`, `{damageType}`, `{damageTypes}`, `{dice}`, `{n}`; each slot's values are the manifest's vocabularies. Templates must be unique and must contain at least one literal word.

### 5e values (FR-006)

`packs/systems/dnd5e/system.json` gets effects for all 15 conditions per SRD 5.2.1, `levels` on Exhaustion (`max: 6`, `penalty perLevel: 2` on d20 tests, `speed minusPerLevel: 5`), `combat.critical` (`natural: [20]`, `rangeFrom: "trait_data.critical_range"`, `damage: "roll_dice_twice"`; `trait_data` gains `critical_range` (integer 2–20, optional) and `critical_range_source` (text, optional) in `data_types`), `combat.advantage: "cancel"`, `combat.saves` (`saveStrength` … `saveCharisma`, `spell_data.spell_save_dc`, concentration Constitution DC max(10, half damage) ≤ 30), `combat.damageTraits` (`trait_data.*`, rounding down, order half → resistance → vulnerability) and `rulesPhrases` for the save and trait sentences SRD 5.2.1 uses. The full table is [contracts/pack-manifest.md](contracts/pack-manifest.md).

## Entry data

### RulesBlock (`thunderforge-rules::block`, stored as JSONB)

| Field | Type | Notes |
|---|---|---|
| `save` | `{ ability, dc: { fixed: i32 } \| { from: "caster" }, onFail: Outcome, onSuccess: Outcome }?` | ability is a key of `combat.saves.checks` |
| `repeat` | `{ at: end_of_turn\|start_of_turn, ends: "condition" }?` | requires `save` |
| `concentration` | `bool` | default false |
| `duration` | `{ rounds } \| { until: end_of_next_turn\|start_of_next_turn } \| { minutes }?` | |
| `parts` | `[{ text, expressedBy: PartRef?, guessed: bool, missingKind?: MissingKind }]` | R12; covers the whole rule text in order |
| `critical` | `{ from: u8, source?: text }?` | R2 (O1): widens the critical range for this ability's or item's own attacks (e.g. `from: 19`); `from` within the attack die's faces; never narrows |

`Outcome`: `{ damage: full|half|none, conditions: [condition id], ruling?: text }`.
`MissingKind`: `save_with_condition`, `area`, `difficult_terrain`, `forced_movement`, `summon`, `healing_rider`, `sight_rule`, `other`.

### Columns added (migration `202612261000010000_entry_rules`)

| Table | Column | Type |
|---|---|---|
| `world_abilities` | `rules` | `JSONB NULL` |
| `world_items` | `rules` | `JSONB NULL` |
| `compendium_entries` | `rules` | `JSONB NULL` (read by the importer, R17) |
| `world_ability_effects` | `damage_type` | `TEXT NULL` (validated against the system's `damageTypes` on write) |
| `world_item_effects` | `damage_type` | `TEXT NULL` |

## Creatures

### world_actor_conditions (migration `202612261000000000_condition_sources`)

| Column | Change |
|---|---|
| `source_key` | `TEXT NOT NULL DEFAULT 'manual'`; `'manual'` or an active effect id |
| `level` | `SMALLINT NULL CHECK (level BETWEEN 1 AND 20)` |
| PK | `(actor_id, condition_id)` → `(actor_id, condition_id, source_key)` |

Existing rows become `manual`. The effective set of an actor = distinct
`condition_id` of its rows, plus the closure of `implies` (derived, R4).
Level = max over rows for that condition.

Damage traits are read from the fields `combat.damageTraits` names (5e
`trait_data.*`, already declared and filled by sheet import); no column.

## Play records (migration `202612261000020000_saves_and_effects`)

### world_active_effects

| Column | Type | Notes |
|---|---|---|
| `id` | `UUID PK` | |
| `world_id`, `scene_id` | `UUID` FK, cascade | |
| `caster_token_id` | `UUID NULL` FK tokens, set null | null for a trap |
| `caster_actor_id` | `UUID NULL` | concentration is the actor's |
| `ability_id` / `item_id` | `UUID NULL` | the source entry |
| `concentration` | `BOOLEAN NOT NULL DEFAULT false` | |
| `combat_id` | `UUID NULL` | the turn order it was started in |
| `ends_round`, `ends_combatant_id`, `ends_at` | `INT NULL`, `UUID NULL`, `TEXT NULL CHECK IN ('start','end')` | R9 |
| `ends_wall_clock` | `TIMESTAMP NULL` | minutes outside a turn order: shown, ended by people |
| `repeat` | `JSONB NULL` | `{ ability, dc, at }` |
| `status` | `TEXT CHECK IN ('active','ended')` | |
| `ended_reason` | `TEXT NULL CHECK IN ('duration','concentration_lost','concentration_replaced','incapacitated','by_person','saved')` | |
| audit | `created_by`, `updated_by`, `created_at`, `updated_at` | |

Index: `(caster_actor_id) WHERE status='active' AND concentration`; `(combat_id) WHERE status='active'`.

State: `active` → `ended` (once; never back).

### world_saves

| Column | Type | Notes |
|---|---|---|
| `id` | `UUID PK` | |
| `world_id`, `scene_id` | FK | |
| `action_id` | `UUID NOT NULL` | groups the saves of one `callForSave` (US2-4) |
| `effect_id` | `UUID NULL` FK `world_active_effects` | |
| `cause` | `TEXT CHECK IN ('ability','item','ad_hoc','repeat','concentration')` | |
| `target_token_id` | `UUID` FK tokens cascade | |
| `ability` | `TEXT NOT NULL` | |
| `dc` | `INT NOT NULL` | |
| `roll_id` | `UUID NULL` FK `world_roll_records` | null while awaiting |
| `total` | `INT NULL` | |
| `status` | `TEXT CHECK IN ('rolled','awaiting_roll','needs_modifier','auto_failed','not_rolled')` | `not_rolled`: effect ended first |
| `outcome` | `TEXT NULL CHECK IN ('success','failure')` | |
| `reasons` | `TEXT[] NOT NULL DEFAULT '{}'` | fixed codes: `condition:<id>:<effect>`, `immune_condition:<id>` |
| `visibility` | `TEXT CHECK IN ('everyone','gm_eyes','gm_only')` | FR-014: the cause's |
| audit | as above | |

State: `awaiting_roll` / `needs_modifier` → `rolled` (via `rollSave` /
`answerSaveModifier`); `rolled` and `auto_failed` are final.

### worlds

`players_roll_saves BOOLEAN NOT NULL DEFAULT false` (R7).
`critical_damage TEXT NULL CHECK (critical_damage IN ('roll_dice_twice','double_total'))`
(R7b, O1): null = the pack's `combat.critical.damage`. Both are world setup
switches: GM-only, app-only, `NOT_EXPOSED`.

### world_attacks

`outcome` check gains `critical`; facets say why (`critical:natural:<face>`,
`critical:range:<from>:<actor|ability|item>`, `condition:<id>:crit_on_hit`)
and how damage was computed (`critical_damage:<mode>`); new flags (text values in `flags`):
`condition_forbids_action`, `condition_forbids_reaction`,
`condition_forbids_movement`, `distance_declared`, `distance_unknown`.

### world_offers (extended)

| Column | Change |
|---|---|
| `kind` | check gains `condition`, `condition_end`, `effect_end` |
| `amount` | unchanged meaning for damage/healing (the applied amount); 0 for the new kinds |
| `rolled_amount` | `INT NULL`: damage before adjustment |
| `parts` | `JSONB NULL`: `[{ type, rolled, applied, reasons: [code] }]` |
| `save_id` | `UUID NULL` FK `world_saves` cascade |
| `effect_id` | `UUID NULL` FK `world_active_effects` cascade |
| `condition_id` | `TEXT NULL`; required for `condition`/`condition_end` |
| `level` | `SMALLINT NULL`: for a levelled condition |

Taking `condition` inserts a `world_actor_conditions` row with
`source_key = effect_id` (or `manual` with no effect); taking
`condition_end` deletes that row; taking `effect_end` ends the effect (R9).
`applied` (auto-apply) behaves the same. Status transitions are spec 046's.

## GM marks (migration `202612261000030000_rules_marks`)

### world_rules_marks

| Column | Type |
|---|---|
| `world_id` | `UUID` FK cascade |
| `entry_kind` | `TEXT CHECK IN ('ability','item','compendium_entry','condition')` |
| `entry_id` | `TEXT` (uuid text, or a condition id) |
| `note` | `TEXT NULL` (≤ 500) |
| `created_by`, `updated_by`, `created_at`, `updated_at` | audit |
| PK | `(world_id, entry_kind, entry_id)` |

## Derived (never stored)

### RulesStatus (R12)

`{ status: runs|partly|ruling, unexpressed: [{ text, missingKind }], markedByGm: bool, source: { compendiumEntryId?, page? } }`.

### Coverage (R14)

`{ kinds: [{ kind, runs, partly, ruling, markedByGm, total }], missing: [{ missingKind, entries }] }` sorted by `entries` desc.

### SRD baseline (R15)

`packs/systems/dnd5e/rules-coverage.json`: `{ generatedBy, entries: { "<kind>:<id>": status }, shares: { <kind>: { runs, partly, ruling } } }`.
