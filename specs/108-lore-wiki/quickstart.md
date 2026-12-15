# Quickstart: proving spec 108

Run against a per-checkout e2e stack (`make e2e-stacks`), with
`THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`.

## Server

```bash
CARGO_INCREMENTAL=0 cargo test -p thunderforge-server --lib -- \
  markdown:: graphql::lore graphql::queries::lore lore_ mcp::
cargo test -p thunderforge -- mcp     # tool count, reach honesty over the new tools
node scripts/check-graphql-contract.mjs --schema
```

Expected: the secret-stripping tests show no secret word in `content`,
`renderedHtml`, `searchLore` excerpts, `loreLinkPreview`, revisions,
`linkedFrom`/`backlinks` or the wanted list for a player; per-story tests
pass.

## Web

```bash
pnpm --filter web test -- lore
LAYOUT_ROUTE='/world/:id/lore' node scripts/layout-full.mjs
LAYOUT_ROUTE='/world/:id/lore/:slug/view' node scripts/layout-full.mjs
```

## End to end (one spec file per story)

```bash
pnpm e2e:lore -- lore-book.spec.ts       # US1
pnpm e2e:lore -- lore-wiki-structure.spec.ts   # US2
pnpm e2e:lore -- lore-infobox.spec.ts    # US3
pnpm e2e:lore -- lore-secrets.spec.ts    # US4
pnpm e2e:lore -- lore-time-place.spec.ts # US5
```

Each spec signs in a Game Master and a player, does the story's
acceptance scenarios, and reads as the player to check nothing leaks.

## By hand on vtt-dev

The Apprentices' *The Cracked Cauldron* (written through MCP) is the
sample: give it a cover and lead image, a drop cap, a secret about the
cellar door, the Location kind, a date and a pin, then read it as a
player.
