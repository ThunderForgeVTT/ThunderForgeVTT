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

The tool count is unchanged at 170. Names, descriptions and input schemas are unchanged.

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
