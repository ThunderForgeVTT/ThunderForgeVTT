# World Event Contract: `EVENT_CODE_LORE_CHANGED` (46)

Closes the gap research R1 found: lore saved in the app reached no other
member until they reloaded.

## Payloads

```json
{ "scope": "entry",        "loreEntryId": "<uuid>",            "gmOnly": false }
{ "scope": "relationship", "loreEntryIds": ["<uuid>", "<uuid>"], "gmOnly": false }
{ "scope": "world",                                             "gmOnly": true }
```

Nothing else, ever: no title, alias, note, wording or text (FR-030).

| write | scope | `gmOnly` |
|---|---|---|
| create, update (auto-links included), restore, move, set hidden, delete, alias add/remove, tag add/remove, imagery, kind, `linkLoreMention`, `undoLoreAutoLink`, an entry changed by `applyLoreLinkProposals`, `importLorePage`, `resolveImportedLoreLinks` | `entry` (one event per entry) | the entry's `hidden` after the write (before it, for delete) |
| relationship add, update, remove, and each one `moveLoreRelationships` moves | `relationship` | `gm_only`, or either end hidden |
| relationship type create, update, retire, delete | `world` | `false` |
| `setLoreAutoLink` | `world` | `true` |

A refusal recorded by a reject alone (no entry changed) announces nothing:
only whoever runs the world sees refusals, and their own page refetches.

## Delivery (`graphql/subscriptions.rs`)

1. Whoever runs the world (asked per event, as GM-only rolls are): receives
   every code-46 event.
2. Anyone else, `gmOnly: false`: receives it without a query.
3. Anyone else, `gmOnly: true`, scope `entry` or `relationship`: receives it
   only if `is_lore_visible_pg` holds for every id named; scope `world`:
   never.

## Client

`useLoreChanged(worldId, match, onChanged)` in
`apps/web/src/pages/world/lore/useLoreChanged.ts`, built like
`useObjectivesChanged`: `match` picks events by scope and id (an entry page
listens for its own id and its relationship events; the graph and upkeep
pages for any), and `onChanged` refetches through the ordinary reads.
Debounced to one refetch per 250 ms so a batch of accepted proposals is one
reload.
