# GraphQL contract changes (additive only)

## `ActorAbilityEntry` (`actorAbilities`, `attachAbilityToActor`)

```graphql
type ActorAbilityEntry {
  # … unchanged …
  "The feature as this character's sheet prints it, when it is the character's own (spec 122)."
  details: String
  "The character's own attack with this ability, from its sheet: replaces the ability's ATTACK_ROLL and DAMAGE effects for this actor. Empty when the link has none."
  attackEffects: [LinkAttackEffect!]!
}

type LinkAttackEffect {
  "ATTACK_ROLL or DAMAGE."
  effectType: String!
  formula: String!
}
```

## `SheetContentLink` (`sheetImportPreview`, `dndBeyondImportPlan`)

```graphql
type SheetContentLink {
  # … unchanged …
  "The piece as this character's sheet prints it, kept with the link."
  details: String
  "The character's own attack numbers, kept with the link."
  attack: JSON
}
```

No field is removed or retyped. The MCP surface (spec 107) picks the fields
up from the schema; no tool is added.
