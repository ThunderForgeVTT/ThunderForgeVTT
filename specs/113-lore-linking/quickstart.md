# Quickstart: Proving Lore That Links Itself

## Prerequisites

- A checkout with dependencies installed (`pnpm install --frozen-lockfile`).
- For server tests: the test database and the RustFS bucket
  `thunderforge-canvas-assets` (the storage tests need it).
- For e2e: a stack per checkout (`make e2e-stacks`), with
  `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`.

## Targeted checks while building

```sh
# The text work alone: first mentions, eligibility, undo, path rewriting.
cargo test -p thunderforge-server --lib markdown::mentions
cargo test -p thunderforge-server --lib lore_autolink
cargo test -p thunderforge-server --lib lore_link_proposals
cargo test -p thunderforge-server --lib lore_relationships
cargo test -p thunderforge-server --lib lore_import
cargo test -p thunderforge-server --lib lore_events
# Web units: the graph layout and the event matcher.
pnpm --filter @thunderforge/web exec vitest run src/pages/world/lore
```

## Scenarios (the slice proves these)

`pnpm e2e:lore-linking` runs the `lore-linking-*` specs and their
neighbours (see [plan.md](plan.md), Constitution Check VI).

1. **Link as you write** (`lore-linking-autolink.spec.ts`): GM saves *The
   Cellar Door* naming three entries twice each → three links, first
   mentions only; undo "Order" → plain, stays plain after two more saves;
   a hidden entry's title is not linked; the setting off → text saved as
   typed; a second browser context (a player) on *Mother Hesk* sees the new
   backlink without reloading.
2. **Link the whole world** (`lore-linking-proposals.spec.ts`): seeded
   unlinked world → grouped proposals; reject one, accept a group, accept
   all → one revision per entry; edit an entry between preview and accept →
   "changed since"; run again → rejected one absent; a player sees no action.
3. **Relationships** (`lore-linking-relationships.spec.ts`): add member of,
   enemy of, located in, child of, and one GM-only; check both panels and
   reverse wording; graph filters by kind and type, list view; player sees
   neither the GM-only one nor one to a hidden entry; create, rename, retire
   and move a world type; delete an entry → its relationships gone.
4. **Assistants** (`assistants-lore-linking.spec.ts`, in the assistants
   slice): through the MCP endpoint, list and apply proposals, add a
   relationship and a world type, import a fixture Wiki.js page set
   (`apps/web/e2e/fixtures/wikijs/`) with an image ticket, resolve links,
   re-import after one entry was edited → `SKIPPED_EDITED` for it and
   `UPDATED` for another; a character connection is refused.

## Leak check (SC-004)

`lore_linking_leak_tests.rs` (server) seeds a hidden entry, a secret block,
a GM-only relationship and a world type used only by it, then reads every
new surface as a player and as a player's assistant, and subscribes as a
player while each is written: no title, alias, note, wording or id of a
hidden entry reaches them.

## Expected outcomes

- All targeted tests green; `pnpm e2e:lore-linking` and
  `pnpm e2e:assistants` green on one shard each, within about ten minutes.
- `pnpm e2e:layout` (or the layout suite's lore pages) green for the graph,
  relationships panel, type manager and proposals list in both themes at
  six widths.
