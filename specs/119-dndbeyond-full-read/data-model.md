# Data Model: The Whole D&D Beyond Sheet, Read In (spec 119)

## The reading (`thunderforge-sheet-import`, `character.rs`)

Additions only; every new key defaults to unread or empty, so a reading
without them still deserialises (`deny_unknown_fields` stays).

| Where | New | Type | Meaning |
|---|---|---|---|
| `Identity` | `advancement` | `Field<String>` | `"xp"` or `"milestone"`. "(Milestone)" sets `"milestone"` and leaves `xp` unread; a number sets `"xp"` beside `xp`. |
| `ClassLevel` | `subclass` (exists) | `Field<String>` | Now read from a "<Class> Subclass" feature's choice line (source: that line). |
| `Proficiencies` | `save_modifiers` | `Field<Vec<SaveModifier>>` | One leaf: `proficiencies.save_modifiers`. Read when at least one sentence parses. |
| `ContentLink` | `choice` | `Option<String>` | A feature's choice ("Protector"). Per character, so on the link. |

`SaveModifier { mode: "advantage" | "disadvantage" | "bonus", amount:
Option<i32> (bonus only), ability: "str".."cha" | "all", condition: String }`.

### Content `fields` (what a piece is; enters the content hash)

| Kind | Key | Value |
|---|---|---|
| spell | `ritual` | `true` when the name ended in "[R]" (name without it) |
| spell | `concentration` | `true` when the duration starts with "Concentration" |
| spell | `save_ability`, `save_dc`, `attack_bonus` | from the save/hit cell; `save_hit` keeps the printed text |
| spell | `casting_time` | words ("1 action", "11 minutes", "1 hour + 10 minutes"); unknown codes as printed |
| feature, feat | `activation` | after "•" on a use line, prefixed "<Sub-feature>: " when the line names one other than the feature |
| item | `weight` | per item: row weight ÷ quantity, three decimals |

### Link rules (`plan.rs`)

- `merge_link`: for `kind == "item"`, quantities add (`None + n = n`).
  Other kinds keep the first non-empty value, as today. `choice` keeps the
  first non-empty.

## The 5e character (`packs/systems/dnd5e/system.json`)

| Path | Type | Mapped from |
|---|---|---|
| `trait_data.advancement` | enum `xp`, `milestone`; optional; label "Levelling" | `identity.advancement` |
| `proficiency_data.saving_throw_modifiers` | array of `{ mode, ability, amount?, condition }`; `ability` is the pack's name (`constitution`) or `all` | `proficiencies.save_modifiers` (refine renames abilities) |

Refine rule added: on a first import (`is_reimport == false`), when
`resources.hp_current` is unread and `resource_data.max_hp` is planned with a
value, plan `resource_data.current_hp` = that value, certainty uncertain,
reason "Assumed full: the sheet leaves current hit points blank."

## The actor's ability link (`world_actor_abilities`)

| Column | Type | Rule |
|---|---|---|
| `choice` | `varchar(200) NULL` | written from `link.choice`; kept in the before-snapshot and restored by rollback; exposed as `choice` on the actor ability GraphQL type |

Apply changes (`apply.rs`):

- ability link update: `prepared = COALESCE($new, prepared)` so a sheet that
  does not say keeps the table's.
- item link update: `equipped = COALESCE($new, equipped)`; a new row takes
  `false` when unsaid, as today.

## The plan as GraphQL (`SheetContentChange`)

| Field | Type |
|---|---|
| `link` | `SheetContentLink { prepared: Boolean, uses: Int, recharge: String, quantity: Int, attuned: Boolean, equipped: Boolean, choice: String, grantedBy: [String!]! }` |
| `fields` | `JSON` (the piece's own fields, as staged) |

## Reader stamp

`ddb-pdf` version `"2"`.
