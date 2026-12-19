# Contract: what `ddb-pdf` v2 reads (spec 119)

Input text → reading. Every row is a test in `packs/systems/dnd5e/sheet/tests/read_full.rs`
against the generated fixture `wizard11-cleric1.pdf` (invented character).

## Features (`FeaturesTraits1..6`)

| Sheet text (under `* Name • Source`) | Reading |
|---|---|
| `* Wizard Subclass • PHB-2024 167` then `\| Chronurgy Magic (EGtW)` | feature `Wizard Subclass`, `link.choice = "Chronurgy Magic (EGtW)"`; `classes[Wizard].subclass = "Chronurgy Magic (EGtW)"` |
| `* Divine Order • PHB-2024 70` then `\| Protector •` | `link.choice = "Protector"`, no `activation` |
| `\| 2 / Long Rest • 1 Reaction` | `uses 2`, `recharge "long_rest"`, `activation "1 Reaction"` |
| `\| 1 / Long Rest • Special` | `uses 1`, `recharge "long_rest"`, `activation "Special"` |
| `\| Arcane Abeyance : 1 / Short Rest • Special` under *Arcane Abeyance* | `uses 1`, `recharge "short_rest"`, `activation "Special"` |
| `\| Reactive Spell: 1 Reaction` under *War Caster* | `activation "Reactive Spell: 1 Reaction"`, no uses |
| `\| Proficiency Bonus / Long Rest • 1 Action` | `activation` as printed, uses unread (count not a number) |
| `* 8: Ability Score Improvement • PHB-2024 167` | name `Ability Score Improvement` |
| column ends "…to your initiative", next starts "rolls." | description "…to your initiative rolls." |
| `* Plug  of Speaking` (any content name) | spaces collapsed |
| `• BR 31`, `• EGtW`, `• PHB-2024 165` | `fields.source` as printed (already; pinned) |

## Spells (`spell*<n>`)

| Cell | Reading |
|---|---|
| name `Alarm [R]` | name `Alarm`, `fields.ritual = true` |
| duration `Concentration, up to 1 minute` | `fields.concentration = true`, duration kept |
| save/hit `CON 17 / +9` | `save_ability "con"`, `save_dc 17`, `attack_bonus 9`, `save_hit` kept |
| save/hit `WIS 12` / `+4` / `--` | save only / attack only / nothing extra |
| time `1A`, `1BA`, `1R`, `1m`, `11m`, `1h`, `1A + 10m`, `1h + 10m` | `1 action`, `1 bonus action`, `1 reaction`, `1 minute`, `11 minutes`, `1 hour`, `1 action + 10 minutes`, `1 hour + 10 minutes` |
| prepared: every cell `O`, no `P` on the sheet | `link.prepared = None` |
| prepared: some `P` on the sheet | `P` → `Some(true)`, `O` → `Some(false)` (spec 048 fixtures unchanged) |
| source, range, components, duration, page, notes | `granted_by`, `range`, `components`, `duration`, `source`, `notes` (already; pinned) |

## Items (`Eq Name/Qty/Weight<n>`, `Attuned Name/Qty/Weight<n>`)

| Rows | Reading |
|---|---|
| `Dagger 1 1 lb.` twice | one item `Dagger`, quantity 2, weight 1.0 |
| `Oil 10 10 lb.` | quantity 10, weight 1.0 |
| `Parchment 10 --` | quantity 10, no weight |
| `X 1 2 lb.` and `X 1 3 lb.` | one item, quantity 2, name uncertain: "The sheet lists X more than once with different weights (2 lb., 3 lb.); check its weight." weight 2.0 |
| attuned row also an equipment row | one item, `attuned = Some(true)` |
| no equipped column | `equipped = None` |

## Character

| Field | Sheet | Reading |
|---|---|---|
| `EXPERIENCE POINTS` | `(Milestone)` | `advancement "milestone"`, `xp` unread |
| `EXPERIENCE POINTS` | `6500` | `advancement "xp"`, `xp 6500` |
| `CurrentHP` | blank | unread (the 5e refine hook decides) |
| `SaveModifiers` | `Advantage on CON saving throws that you make to maintain Concentration.` | `[{advantage, con, "to maintain Concentration"}]`; note kept |
| `SaveModifiers` | `Advantage on saves against poison` (spec 048 fixture) | no modifier (not "saving throws"); note kept |
| `PersonalityTraits` etc. | ends on a lower-case word with no sentence mark ("…keeps a candle lit for") | value as printed, uncertain: "D&D Beyond's PDF may have cut this off; check it against the character on D&D Beyond." |
| `AlliesOrganizations` etc. | ends on a capitalised word ("The Quiet Library") | read: a name, not a cut sentence |
