# Research: Actors Gallery

## R1. One batched read

**Decision**: a new root query `actorsGallery(worldId)` returns every fact
the gallery shows, for the page and for assistants. It selects the actors,
their claims and their sheet data in a fixed number of queries.

**Rationale**: the fields on `WorldActor` that a card needs (player,
permission, imagery right) each query once per actor: over 600 queries at 200
actors. The new read starts from the same two rules as `worldActors`
(`retain_visible_actors`, then moderation), so visibility has one source.

**Alternatives**: dataloaders on `WorldActor` (a larger change to a type many
pages use); joining in the browser from several lists (cannot say what a
viewer may do).

## R2. Where level, class, race and type come from

**Decision**: an optional `actor_summary` block in the system's manifest. Each
of `level`, `class`, `race` and `type` has a label and an ordered list of
sources; the first with a value wins. A source may name a property inside an
array's items, which gives several values. The query returns which facts the
system declares, and the filters follow.

| System | Level | Class | Race | Type |
|---|---|---|---|---|
| 5e | `level` | `classes[].name`, then `class` | `race` | `creature_type` |
| Cypher | `tier`, "Tier" | `type`, "Type" | – | – |
| Genie, template | `level` | – | – | – |
| Others | – | – | – | – |

Cypher's sheet already shows type and tier but its data types never declared
them; they are declared now. 5e's `level` is already the sum of its classes.

**Rationale**: `appearance.race` set the pattern, and a build check forbids
system words in shared code.

**Alternatives**: reading the `sheet` layout's labels (it is for display, and
nothing says which row is "the level").

## R3. Conversion is one locked step

**Decision**: `convertActor(actorId, isNpc)`. In one transaction: lock the
actor's row, refuse if play is paused, refuse if a player holds it, then set
kind, type, visibility and offer together. Picking, assigning and offering
take the same row lock before they check the kind. `updateActor` with a
changed `isNpc` goes through the same function and the same role check.

- To NPC: hidden, not offered.
- To player character: offered, unless an old claim already holds it (an NPC
  a player held before claims refused NPCs); then it stays that player's.
- Already that kind: succeeds and changes nothing.
- Hazards, props, lights and vehicles: refused.

`visible_to_players` has no effect on a player character (characters are
always visible), so converting to one leaves the flag alone. Converting back
hides it anyway.

**Rationale**: a claim row is unique per actor, but nothing stopped a claim
and a kind change from passing each other. The row lock orders them, and is
the pattern `set_token_link` uses.

**Alternatives**: a database constraint across two tables (needs a trigger);
serialisable transactions (every caller would need a retry).

## R4. What counts as "recently changed"

**Decision**: the later of the actor's and its sheet's `updated_at`.
Converting, assigning, freeing, offering, showing, editing, and in part 2
home town and faction, set the actor's.

**Alternatives**: the event log (not indexed by actor, and pruned).

## R5. Search and filters run in the browser

**Decision**: the page holds the whole list it may see and filters it in
memory, by plain substring without case or accents. The same function serves
the counts beside each filter value.

**Rationale**: at most a few hundred actors. FlexSearch's index is
asynchronous and adds nothing here.

## R6. Address and preferences

**Decision**: `show`, `q`, `sort`, `group`, `player`, `level`, `class`,
`race`, `type`, `visible` (and `home`, `faction`) in the address, several
values repeated as separate parameters. Grid or
table, and portraits on or off, are kept in the browser, as the worlds list
does.

**Rationale**: the address is what gets shared; a layout is one person's
taste. Default values are left out, so the plain address stays plain.

A value in the address that the reader may not see, such as a hidden lore
entry's id, matches nothing, exactly like one that does not exist, so it says
nothing. A parameter that isn't a choice at all (`sort=xyz`) is the default.

## R7. Old addresses

**Decision**: `/world/:id/npcs`, `/world/:id/compendium` and
`/world/:id/compendium?tab=npcs` redirect to `/world/:id/actors?show=npcs`.
The editor routes (`/compendium/npc/new`, `/compendium/npc/:id/edit`) stay.

## R8. A reusable gallery

**Decision**: `Gallery` in `packages/ui`: sections with groups, a card
renderer, table columns, grid or table, portraits or not, selection and an
empty state. It holds no data and no address. Actors is the first user.

**Rationale**: the owner asked for it. Other pages are not moved now.

## R9. Live updates

**Decision**: the page listens to world events and reads again, at most once
per 400 ms, on: sheet changed (26), names changed (18), access changed (31),
assistant wrote an actor (45), and in part 2 lore changed (46). Payloads carry
ids only; the read answers for this reader.

## R10. Home town and faction (part 2)

**Decision**: a table `world_actor_affiliations`, one row per actor and kind,
holding a lore entry or a text. Not columns on `world_actors`.

**Rationale**: about twenty queries name every column of `world_actors`, and
deleting a lore entry must clear the row, which a cascading foreign key does
by itself.

A copy to another world cannot keep the link, since the entry stays behind.
It keeps the entry's title as text, only if the person copying may read the
entry; otherwise nothing.

**Alternatives**: a lore relationship (that edits lore, which FR-033
forbids, and a player may not).
