# Contract: Pack Manifest Additions

Shapes are in [data-model.md](../data-model.md); decisions R1, R2, R10, R17
in [research.md](../research.md). Every new object is
`deny_unknown_fields`; every new field is optional, so a manifest that
declares none of it validates and behaves exactly as today (FR-042).

## Validation rules (`validate_rules_content`, beside `validate_conditions_content`)

| # | Rule | Error names |
|---|---|---|
| V1 | `rolls[].checkGroups` / `checks` exist in `checks` | condition id, the unknown id |
| V2 | `implies` ids exist and form no cycle | the cycle |
| V3 | `damage.immuneTypes` ⊂ `damageTypes`; `immuneConditions` ⊂ `conditions` | the unknown id |
| V4 | `crit_on_hit` only on `rolls_against` `to_hit` | condition id |
| V5 | `penalty` has `value` or `perLevel`; `perLevel`/`minusPerLevel` only with `levels` | condition id |
| V6 | `combat.saves.checks` values exist in `checks`; `dcFrom` and every `damageTraits` path exist in `data_types` | the path |
| V7 | `rulesPhrases` templates unique, each with a literal word; slots from the closed list | phrase id |
| V8 | `ruling[].id` unique per condition | condition id |
| V9 | `critical.natural` faces and a `RulesBlock.critical.from` lie within the attack die's faces; `critical.rangeFrom` exists in `data_types`; `critical.damage` is `roll_dice_twice` or `double_total` | the value or path |

Tests: `crates/thunderforge-rules/src/manifest_tests.rs` (one failing
manifest per rule, V1–V9), and `bundled_manifests_tests.rs` keeps validating every
shipped pack.

## 5e conditions (SRD 5.2.1), as declared (FR-006, SC-001)

"d20 tests" = `kinds: [to_hit, check]` over all groups (`abilities`,
`saves`, `skills`); "ability checks" = `check` in `abilities` and `skills`.

| Condition | Effects (data) | `ruling` (reminders) | Status |
|---|---|---|---|
| Blinded | against: advantage; by `to_hit`: disadvantage | auto-fail checks needing sight | partly |
| Charmed | — | can't attack the charmer or target it with damaging effects; charmer has advantage on social checks | ruling |
| Deafened | — | auto-fail checks needing hearing | ruling |
| Exhaustion | `levels {max 6}`; d20 tests `penalty perLevel 2`; `speed minusPerLevel 5` | dies at level 6; a long rest removes a level | partly |
| Frightened | by `to_hit` and ability checks: disadvantage `when sourceInSight` | can't willingly move closer to the source | partly |
| Grappled | `speed set 0` | disadvantage on attacks against anyone but the grappler; the grappler can drag it | partly |
| Incapacitated | `restrict [actions, bonus_actions, reactions, speech, concentration]` | disadvantage on initiative | partly |
| Invisible | against: disadvantage; by `to_hit`: advantage | unless the other creature can see it; advantage on initiative; not affected by effects needing sight | partly |
| Paralyzed | `implies [incapacitated]`; `speed set 0`; `saves` strength/dexterity: `auto_fail`; against: advantage; against `withinFeet 5`: `crit_on_hit` | — | runs |
| Petrified | `implies [incapacitated]`; `speed set 0`; str/dex saves `auto_fail`; against: advantage; `damage.resistAll`; `damage.immuneConditions [poisoned]` | weight ×10, stops aging | partly |
| Poisoned | by `to_hit` and ability checks: disadvantage | — | runs |
| Prone | by `to_hit`: disadvantage; against `withinFeet 5`: advantage; against `beyondFeet 5`: disadvantage; `speed standUpCost half` | can only crawl | partly |
| Restrained | `speed set 0`; against: advantage; by `to_hit`: disadvantage; `saves` dexterity: disadvantage | — | runs |
| Stunned | `implies [incapacitated]`; str/dex saves `auto_fail`; against: advantage | — | runs |
| Unconscious | `implies [incapacitated, prone]`; `speed set 0`; str/dex saves `auto_fail`; against: advantage; against `withinFeet 5`: `crit_on_hit` | drops what it holds; unaware of surroundings | partly |

The status column is what R12 must compute from the data; the test
`dnd5e_conditions_status_tests.rs` asserts it, and SC-001's e2e proves each
row acts.

## 5e combat additions

```json
"critical": { "natural": [20], "rangeFrom": "trait_data.critical_range", "damage": "roll_dice_twice" },
"advantage": "cancel",
"saves": {
  "checks": { "strength": "saveStrength", "dexterity": "saveDexterity", "constitution": "saveConstitution",
              "intelligence": "saveIntelligence", "wisdom": "saveWisdom", "charisma": "saveCharisma" },
  "dcFrom": "spell_data.spell_save_dc",
  "modifiersFrom": "proficiency_data.saving_throw_modifiers",
  "concentration": { "ability": "constitution", "dc": { "base": 10, "halfDamage": true, "max": 30 } }
},
"damageTraits": {
  "resistances": "trait_data.resistances", "vulnerabilities": "trait_data.vulnerabilities",
  "immunities": "trait_data.immunities", "conditionImmunities": "trait_data.condition_immunities",
  "rounding": "down", "order": ["half_on_success", "resistance", "vulnerability"]
}
```

Owner decision O1 (2026-12-21): a natural 20 crits by default; a creature
widens the range through `trait_data.critical_range` (the lowest natural
roll that crits, its source in `trait_data.critical_range_source`), an
ability or item through its `rules.critical.from`; `damage` is the default
mode, which a world's Game Master may switch to `double_total` (research
R7b).

## 5e rulesPhrases (first set; the reader's tests own the list)

| id | kind | template | yields |
|---|---|---|---|
| `save-dc` | spell, ability | `each creature in {area} must make a {ability} saving throw` / `the target must succeed on a {ability} saving throw` | `save.ability` |
| `save-dc-fixed` | ability, item | `DC {dc} {ability} saving throw` | `save.dc.fixed` |
| `fail-damage` | spell, ability | `on a failed save, a creature takes {dice} {damageType} damage` | `onFail.damage: full` + damage part |
| `half-on-success` | spell, ability | `half as much damage on a successful one` / `on a successful save, a creature takes half as much damage` | `onSuccess.damage: half` |
| `fail-condition` | spell, ability | `on a failed save, the target has the {condition} condition` | `onFail.conditions` |
| `repeat-end` | spell, ability | `at the end of each of its turns, the target repeats the save, ending the effect on itself on a success` | `repeat {at: end_of_turn}` |
| `concentration` | spell | duration `Concentration, up to {n} minute(s)` (field) | `concentration`, `duration` |
| traits | creature | fields `Resistances`, `Vulnerabilities`, `Immunities` | split by `damageTypes` / `conditions` vocabularies |

Wording follows SRD 5.2.1 as printed; the reader tests take sentences from
the generated content (R16), never typed from memory.
