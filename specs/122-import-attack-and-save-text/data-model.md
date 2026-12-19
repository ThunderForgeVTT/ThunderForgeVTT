# Data Model: spec 122

## Neutral reading (`thunderforge-sheet-import`)

- **ContentLink** (how this character has a piece), two new optional members,
  left out of JSON when absent so earlier plans hash as before:
  - `details: string?` — the piece as this character's sheet prints it: the
    choices' texts and activations (FR-061), or the whole description when
    it carries the character's numbers (FR-021).
  - `attack: object?` — the character's printed attack in spec 046's shape:
    `effects` (`ATTACK_ROLL`, `DAMAGE` with formulas), `to_hit`, `damage`,
    `damage_type`, `save_ability`, `save_dc`, `reach`, `range_normal`,
    `range_long`, `notes`.
  - `choice` (spec 119): now every choice, joined with "; ".
- **ContentChange.identity: object?** — what the piece is compared by when
  the system pack says it is not the whole of `fields`. Hashed in place of
  `fields`; absent otherwise.

## Identity rules (5e refine hook)

| Piece | Left out / changed in identity |
|---|---|
| any with `fields.attack` | `attack.to_hit`, `attack.damage`, `attack.effects`, `attack.save_dc` |
| an attack row of its own (Unarmed Strike) | also top-level `to_hit`, `damage`, `hit`, `save_dc` |
| spell | `save_dc`, `attack_bonus` |
| feature, feat, species trait, own attack row | `description` with each run of digits as `#` |

## Database

| Table | Column | Type | Meaning |
|---|---|---|---|
| `world_actor_abilities` | `details` | `text` null | the character's printed text (≤ 8,000 chars kept) |
| `world_actor_abilities` | `attack` | `jsonb` null | the character's printed attack (shape above) |
| `world_actor_inventory` | `attack` | `jsonb` null | the same, for an item's attack |

Written by a sheet import's apply on every link it writes (a re-import
included): the sheet's value, or null when the sheet has none. Kept in the
import's rollback snapshot. Null on every link written by hand.

## Reads

- Attack flow: for an attacker with an actor, the link (ability: the actor's
  `world_actor_abilities` row for that ability; item: its inventory row) with
  `attack.effects` non-empty replaces the entry's `attack_roll` and `damage`
  effects; other effects (heal, modifier) are the entry's.
- Play dock (`abilityRolls`): the same replacement, from the entry's
  `attackEffects`.
- Actor ability list: `details` in place of nothing (the list shows no world
  text today), under the name, with the choice.
