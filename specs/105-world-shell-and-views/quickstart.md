# Quickstart: proving spec 105

Each check is listed with the story it proves. Run them from the
repository root.

## Iterating

```bash
# server: visibility, reveals, links, images, previews
cargo test -p thunderforge-server world_views     # STACK=checkout for the e2e stack's DB, see make test-rust
# web types and units
pnpm -F @thunderforge/web exec tsc --noEmit
pnpm -F @thunderforge/web exec vitest run src/pages/world
# the nav component alone (no stack)
pnpm -F @thunderforge/ui test:layout
# one e2e spec at a time
pnpm e2e:world-views -- world-views-frame.spec.ts
```

## The slice

```bash
pnpm e2e:world-views          # standalone (ui layout) then integration
pnpm e2e:layout               # every new route, GM and player, 6 widths x 2 themes
```

## Scenarios

1. **Frame (US1).** Sign in as the GM and open the world. Open Lore, then
   an entry, then a linked character. The nav stays mounted: the e2e
   checks that a node marked on first render keeps its identity. The
   current area is marked, and Back restores the home's scroll position.
   Repeat at 390 px, where the nav is the strip.
2. **Lore (US2).** In a world with nested, tagged lore, open
   `/world/:id/lore`. Expand three levels, filter by a tag, and search a
   word from a body. As a player, a hidden entry is in none of those, and
   its tag is not offered.
3. **Opaque addresses (FR-011).** Open `/world/:id/lore/<slug>/view`. The
   address becomes `/world/:id/lore/<uuid>/view`.
4. **Two homes (US3).** The GM home shows recap/notes, scenes, roster,
   NPCs, brought, drafts and settings. A player with a claim sees the
   character card first at every width (SC-005). A player without one is
   led to choose. "See as player" shows the player home and refuses edits.
5. **Notes guard (FR-018).** As a player, querying `world { sessionNotes
   }` returns null, and `playersRecap` holds the text that used to be in
   the notes.
6. **Shown (US4).** The GM shows the party an NPC, and both players list
   it under "People I've met". The GM shows one character a hidden lore
   entry: only that player lists it, and the other gets "not found" on
   its address. Withdrawing it removes it from the list and the address.
7. **Links (US5).** A lore entry links a character and an item, and both
   pages list it under "Linked from". A player types `[[Secret Name]]`
   for a hidden entry; it saves as plain words, and the GM's view of it
   is plain words too. Following a link keeps the frame.
8. **Compendium (US6).** `/world/:id/items` searches and filters. A
   player's `/npcs` omits hidden NPCs.
9. **Look (US7).** The GM uploads an icon, a header, a background and a
   map. The frame shows the icon and header, the lore page leads with the
   map (open full-size, zoom), and a 30 MB file is refused with a reason.
   Removing them restores the plain look.
10. **Previews (FR-035/036).**
    ```bash
    curl -s localhost:3000/world/<id>/lore | grep og:title    # ThunderForge's own, previews off
    # turn previews on in settings
    curl -s localhost:3000/world/<id>/lore | grep og:          # world name, description, header
    curl -sI localhost:3000/world/<id> | grep -i x-robots-tag  # noindex, nofollow
    ```

## Batch end

With the box free (message pcb-design first; ≤4 workers):

```bash
node scripts/e2e-parallel.mjs    # full suite: the frame and routes are cross-cutting
make ci
```
