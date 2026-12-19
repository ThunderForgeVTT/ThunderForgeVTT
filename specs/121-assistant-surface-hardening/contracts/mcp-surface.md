# Contract changes: `/mcp`

These are the only changes a client can observe. Everything else in
`specs/107-mcp-from-graphql/contracts/mcp.md` stands.

## `tools/list`: annotations

| Tool | readOnlyHint | destructiveHint |
|---|---|---|
| any query | true | (as `mbr_mcp_core::guard::annotations::read_only`) |
| mutation under `content:delete` | false | **true** (was false) |
| `discardGeneratedImage`, `cancelImageGeneration` | false | **true** (was false) |
| any other mutation | false | false |

Spec 121 US7 adds `adoptStagedContent(id)` and `adoptAllStagedContent(worldId, playerId)`
under `items:write`, neither of them destructive. The tool count goes from 170 to 172.
Other names, descriptions and input schemas are unchanged, apart from `stagedContent`'s
description, which no longer says every decision is made in the app.

## `tools/call`: adopt (US7)

- Allowed only for a connection granted the world as Game Master, by a person who runs it,
  in a world that allows Game Masters' assistants. Anything else is refused before it
  runs: "refused: only the world's Game Master's own assistant may adopt staged content".
  A character connection gets the existing "may change only its own character" refusal.
- On success, the answer is the resolver's own (`StagedContent`, or a list of them). Each
  adopted piece is marked AI-assisted, as its ability or item.

## `initialize`: instructions

The closing paragraph depends on the granted scopes:

- Without `content:delete`: "… You cannot delete anything, and you cannot run the table:
  no turns, rolls, tokens, combat, scenes in play, objective progress or rewards." This is
  unchanged.
- With `content:delete`: "… You may remove lore, items, abilities, objectives, inventory
  entries and images you may delete; ask the person before you do. You cannot run the
  table: no turns, rolls, tokens, combat, scenes in play, objective progress or rewards."

## `tools/call`: audit

Answers are unchanged. A call that is refused before it runs leaves an `assistant_calls`
row with outcome `refused`. Such calls are an unknown tool name, a tool outside the grant,
and arguments that cannot be built into a request (an unknown or missing argument).

## Rate limit

Answers to callers within their allowance are unchanged. If the limiter's lock is
poisoned, that one call is refused with "refused: too many calls; try again in 1
seconds", and later calls are judged normally.
