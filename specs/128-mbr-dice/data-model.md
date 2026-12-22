# Data Model: Spec 128

No table changes, no migration.

## RollResolution (stored as `world_roll_records.detail`)

Unchanged shape. Reads every stored form:

| Field | Before | After |
|---|---|---|
| `formula` | string | string |
| `dice[].sides` | `{"Numeric":n}`, `"Fate"`, `"Coin"` | also `{"Faces":[…]}` (new rolls only) |
| `dice[].rolls` | `[i64]` | same |
| `dice[].steps` | absent (pre-083) or `["Reroll"|"Explode"]` | also `"Penetrate"`, `"Implode"` (new rolls only) |
| `dice[].kept`, `final_value` | | same |
| `dice[].label` | absent | absent unless the formula has a label (skipped when none) |
| `kind` | `{"Total":f}` / `{"SuccessCount":n}` | same; a zero pool total may be `0.0` where `-0.0` was |

## GraphQL `GraphQLDieOutcome` (additive)

See [contracts/graphql-die-outcome.md](contracts/graphql-die-outcome.md).

## Fixtures

- `crates/thunderforge-dice/fixtures/old-engine.json`: `[{formula, bindings,
  seed, ok: {resolution, breakdown} | err: string}]`, recorded by the old
  engine.
- Stored-record shapes: synthetic JSON in `stored_tests.rs`, one per shape
  above; no instance data.
