# Quickstart: proving spec 107

How to see each story work. Contracts: [mcp.md](contracts/mcp.md),
[oauth.md](contracts/oauth.md), [graphql.md](contracts/graphql.md);
tables: [data-model.md](data-model.md).

## Prerequisites

- The checkout's own e2e stack (`make e2e-stacks`, spec 089) and a dev
  server: `cargo build -p thunderforge`, web on `pnpm dev`.
- `feature.ai_assistants` on: `THUNDERFORGE_FEATURE_AI_ASSISTANTS=true`
  in the stack's env (the registry's variable for the flag), or switch it
  on in admin settings.
- For US1/US2 before US3 exists: a debug build with
  `THUNDERFORGE_E2E_MINT_ASSISTANT=1` (research R15).

## Server tests (per story)

```sh
make test-rust STACK=checkout ARGS="-p thunderforge-mcp"
make test-rust STACK=checkout ARGS="-p thunderforge-server mcp::"
make test-rust STACK=checkout ARGS="-p thunderforge mcp_surface"
```

Expected: the surface tests list zero unclassified fields; the reach
honesty test refuses every tool against an ungranted world.

## US1: read tools

1. Mint a connection for the e2e GM with `world:read` on one world.
2. `tools/list`: one tool per `@mcp(scope: "world:read")` field; compare
   with `grep -c '@mcp(scope: "world:read"' apps/thunderforge/schema.graphql`.
3. `tools/call worldLoreEntries {worldId}`: same entries as the lore page.
4. Call it with another world's id: `refused: … not one of this
   connection's worlds`.

## US2: tagged writes

1. Mint with `lore:write`; call `createLoreEntry`.
2. In a second signed-in browser the entry appears within 2 s with
   "AI-assisted, via e2e-client, for <GM>".
3. `worldEvent` list shows code 45 for it.
4. Edit it in the app: the tag reads "AI-assisted, edited by <GM>".

## US3: consent

1. Point a stock MCP client (MCP Inspector, or Claude Code
   `claude mcp add --transport http thunderforge <origin>/mcp`) at the
   instance; it opens `/connect/assistant`.
2. Choose one world, Game Master, `world:read` + `lore:write`; approve.
3. The client lists only read and lore tools.
4. `/settings/assistants` shows it; revoke; the next call fails within 5 s.

## US4: player

As the Game Master, turn on players' assistants (and their writing) in
the world's settings, then connect as a player's character on a world
with hidden lore, NPCs and objectives; every read tool's output contains none of them
(`pnpm e2e:assistants` covers it).

## US5: source material

Call `assistantImportLink {worldId}`; open the URL as the same person:
the library's book import opens with the world chosen; as someone else it
does nothing.

## e2e

```sh
pnpm e2e:assistants          # the slice: assistants-* plus neighbours
```

Run with `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1` and one worker, as the
external stack requires.
