# Contract: the MCP endpoint

## Address and transport

- `POST|GET|DELETE /mcp`: MCP streamable HTTP (rmcp through
  `mbr-mcp-http`), one per instance (FR-007).
- Host check: the instance's public host (from `PUBLIC_ORIGIN`), plus
  loopback in development. No browser origins (assistants are not pages).
- Body limit 1 MiB.
- Without a valid bearer: `401` with
  `WWW-Authenticate: Bearer resource_metadata="<origin>/.well-known/oauth-protected-resource"`.
- Feature off (`feature.ai_assistants`): `403` with a JSON-RPC-free body
  `{"error":"assistants are switched off on this instance"}` (FR-030).

## initialize

`serverInfo.name = "thunderforge"`, version = the server's. Capabilities:
`tools` only (no resources, prompts or subscriptions; FR-006).

`instructions` (generated per connection, never hand-written tools):

```
ThunderForge, for <person's display name>, via <client name>.
Worlds you may use:
- Hollowmere (id 7f…): as Game Master
- Saltmarsh (id 2c…): as Brother Aldo (character id 9a…), reading only:
  its Game Master has not allowed assistants to write there
Pass these ids as worldId. Lists are paged: pass `after` from the last
page's nextCursor. Results over max_bytes are cut with a footer saying so.
You cannot delete anything, and you cannot run the table: no turns, rolls,
tokens, combat, scenes in play, objective progress or rewards.
```

## tools/list

One tool per root field tagged `@mcp` whose scope is in the connection's
scopes (FR-017). Shape (example generated from `createLoreEntry`):

```json
{
  "name": "createLoreEntry",
  "description": "<the field's schema description>\n\nScope: lore:write.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "worldId": { "type": "string", "description": "…" },
      "input": { "type": "object", "properties": { "title": {"type": "string"}, "body": {"type": "string"} }, "required": ["title"] }
    },
    "required": ["worldId", "input"]
  },
  "annotations": { "readOnlyHint": false, "destructiveHint": false }
}
```

Every tool also accepts an optional `max_bytes` (integer), explained once
in `instructions`, never per tool.

## tools/call

1. Rate limit (per connection) → refused as
   `isError: true`, text `refused: rate limited; retry in 12s`.
2. Scope: the tool must be listed for this connection, else
   `unknown tool` (no hint that it exists).
3. Reach (research R5): every world reached by the arguments is granted
   and its capabilities allow the call, and a character perspective's
   `actorId` is its character, else `refused: <world> is not one of this
   connection's worlds` (naming the id the assistant sent, nothing about
   the world). A write the world's capabilities do not allow is refused
   with `refused: this world's Game Master has not allowed assistants to
   write here`.
4. Execute on `AppSchema` as the person (`is_admin = false`). Under a
   Game Master's character perspective, queries run with `SelfAsPlayer`
   and allowed writes run as the Game Master; such a write returns only
   `{"id": …, "written": true}` (research R6).
5. GraphQL errors → `isError: true`, the error messages joined; the
   app's own wording (FR-005). Play pause gives its pause reason.
6. Success → `content: [{type: "text", text: <JSON of data.<field>>}]`
   cut to the budget with `[N skipped: raise max_bytes or narrow the request]`.
7. A write scope's success → provenance, `content_ai_writes`, event 45
   (data-model), in one transaction after the mutation committed.
8. Every call → one `assistant_calls` row and `last_used_at` update.

## What is never a tool

Subscriptions; untagged fields; any field in `TABLE_RUNNING`, `DELETING`
or `ACCOUNT_AND_ADMIN`; any field with an `Upload` argument. The build
fails if one is tagged (research R2).

## Scopes

See research R9. The consent page shows the "Lets an assistant" column.
