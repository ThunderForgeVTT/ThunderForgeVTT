# Contract: GraphQL die outcome (additive)

```graphql
enum DieSidesKind { NUMERIC FATE COIN FACES }      # FACES new
enum DieStep { REROLL EXPLODE PENETRATE IMPLODE }   # PENETRATE, IMPLODE new

type GraphQLDieOutcome {
  sidesKind: DieSidesKind!
  numericSides: Int        # set iff NUMERIC
  faces: [Int!]            # new: set iff FACES, as written
  rolls: [Int!]!
  steps: [DieStep!]!
  kept: Boolean!
  finalValue: Int!
  label: String            # new: the die's term label, user text; escape when shown
}
```

Old records produce exactly the values they did. Clients that do not know the
new enum values never receive them for formulas written before this spec.
