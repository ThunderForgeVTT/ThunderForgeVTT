# Feature Specification: Actors Gallery

**Feature Branch**: `132-actors-gallery`

**Created**: 2026-12-31

**Status**: Draft

**Input**: Owner, 2026-12-31, after a play test: "we dont have nice ui to
view unassigned player characters which makes finding the timed run
difficult"; "a gallery of actors instead of just npcs with tags of npc or
player character and a tag of assigned or unassigned and the ability to
convert a player character unassigned to an npc and an npc to a player
character"; "on the ui replace NPCs with Actors and have it build the ui
intelligently for npcs and pcs and assigned and unassigned and allow sorting
and filtering setting home towns and other useful things for sorting and
searching". Extra filters: "level, class, race / type, faction, yes". On
players setting their own home town: "yes players can set their own lore".

## Overview

A world's NPCs have a page. Its player characters do not: they appear on the
overview and the Players page, and one that no player holds is hard to find.
This feature replaces the NPCs area with **Actors**, one gallery of both. A
Game Master can find any actor, see at a glance what it is and who plays it,
turn an NPC into a player character or back, and say where it comes from and
whom it belongs to.

It lands in two parts, each complete by itself:

1. **The gallery**: stories 1 to 4.
2. **Home towns and factions**: stories 5 to 7.

### Decisions (owner, 2026-12-31)

- A player may set the home town **and** the faction of the character they
  play, and of nothing else.
- A Game Master can give an unassigned character to a player from the gallery.
- A player character turned into an NPC is hidden from players until shown.
- An NPC turned into a player character is unassigned and offered to players
  for picking right away.
- A missing-portrait filter was offered and not chosen.
- The gallery's layout is **"Party first"**, chosen from three mockups: player
  characters lead in large cards, unassigned ones first, and NPCs follow in a
  compact section. With it, the owner asked for portraits that can be hidden,
  a table view and a grid view, and a gallery other pages can reuse.

### Words used here

- **Actor**: a player character or an NPC. Creatures are NPCs.
- **Assigned**: a player character that a player holds. Otherwise
  **unassigned**.
- **Offered**: unassigned, and players may pick it themselves.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find the character nobody plays (Priority: P1)

A Game Master opens **Actors** and sees every NPC and player character in
the world. Each is tagged "NPC" or "Player character", and a player
character shows its player's name or "Unassigned". One tap shows only the
unassigned player characters. Any card opens its actor.

**Why this priority**: it is the fault the play test found.

**Independent Test**: in a world with NPCs, assigned and unassigned player
characters, open Actors, tap once, and open an unassigned character.

**Acceptance Scenarios**:

1. **Given** such a world, **When** the Game Master opens Actors, **Then**
   every actor is there with the right tags.
2. **Given** the gallery, **When** they tap "Unassigned characters", **Then**
   exactly the player characters without a player remain.
3. **Given** a player character, **When** its card shows, **Then** it carries
   the player's name or an unassigned mark, and its class and level where the
   game system has them.
4. **Given** an NPC, **When** its card shows to a Game Master, **Then** it
   carries its type where the system has one and whether players can see it.
5. **Given** an old link to the NPCs page, **When** it is opened, **Then** it
   arrives at Actors showing NPCs.
6. **Given** the overview, **When** someone taps a character in "The party",
   **Then** that character opens.
7. **Given** an unassigned character, **When** the Game Master chooses "Give
   to a player" and picks a player without a character, **Then** the card
   shows that player's name.
8. **Given** any action the NPCs area had (new NPC, quick NPC, bestiary,
   portrait, build look, edit, preview), **When** the Game Master looks for
   it in Actors, **Then** it is there.

---

### User Story 2 - Turn a character into an NPC and back (Priority: P1)

A Game Master turns an unassigned player character into an NPC, or an NPC
into a player character. The app says beforehand what players will see.

**Why this priority**: asked for in the owner's first message, and it writes
data others see, so its rules must be right from the start.

**Independent Test**: convert one of each and back; compare sheet, inventory,
pictures, lore links and tokens before and after.

**Acceptance Scenarios**:

1. **Given** an unassigned player character, **When** the Game Master
   confirms turning it into an NPC, **Then** it is an NPC, hidden from
   players, and no longer offered.
2. **Given** an NPC, **When** the Game Master confirms turning it into a
   player character, **Then** it is an unassigned player character, visible
   to every member and offered for picking.
3. **Given** either conversion, **When** it is done, **Then** the sheet,
   inventory, pictures, lore links, tokens, "one of a kind" setting and the
   access given by hand are unchanged.
4. **Given** an assigned player character, **When** anyone tries to convert
   it by any route, **Then** it is refused with a message that says to free
   it from its player first.
5. **Given** a player, even one with edit access to the actor, **When** they
   try to convert it, **Then** it is refused.
6. **Given** a player picking a character at the same moment as the Game
   Master converts it, **When** both arrive, **Then** exactly one succeeds
   and the other is told why.

---

### User Story 3 - Narrow it down (Priority: P2)

A Game Master with dozens of actors searches, filters and sorts, then sends
the address to a co-Game Master, who sees the same selection.

**Why this priority**: it makes the gallery useful in a large world.

**Independent Test**: combine a search, two filters and a sort; reload; the
same actors show in the same order.

**Acceptance Scenarios**:

1. **Given** the gallery, **When** filters are combined, **Then** only actors
   that match every filter remain; several values in one filter match any.
2. **Given** a selection, **When** the page is reloaded or its address opened
   by someone else, **Then** the same choices apply to what that person may
   see.
3. **Given** a game system with no classes, **When** the filters show,
   **Then** there is no class filter.
4. **Given** nothing matches, **When** the gallery shows, **Then** it says so
   and offers to clear the search and filters.
5. **Given** the gallery, **When** someone switches between grid and table,
   **Then** the same actors show with the same tags, details and actions, and
   that person's browser remembers the choice.
6. **Given** either view, **When** someone hides portraits, **Then** no
   portrait shows, everything else stays, and the browser remembers it.

---

### User Story 4 - A player looks at Actors (Priority: P1)

A player opens the area and sees the party and the NPCs they have met, and
nothing that hints at the rest.

**Why this priority**: a leak spoils the game and cannot be undone.

**Independent Test**: as a player in a world with hidden NPCs, look for them
by list, search, count, filter options and live updates.

**Acceptance Scenarios**:

1. **Given** a hidden NPC, **When** a player lists, searches, filters or
   counts actors, **Then** nothing shows that it exists.
2. **Given** a player, **When** they view the gallery, **Then** it offers no
   Game Master action and no filter on what players can see.
3. **Given** a player watching the gallery, **When** a player character is
   turned into an NPC, **Then** it leaves their view.

---

### User Story 5 - Say where someone belongs (Priority: P2)

A Game Master sets an actor's home town and faction, by picking a location
or faction from the world's lore or by typing a name. They can do it for
several actors at once. Cards show both, and both can be searched, filtered
and sorted by.

**Why this priority**: explicitly asked for; it builds on the gallery.

**Independent Test**: set one from lore and one typed, for one actor and for
several, then find them by each.

**Acceptance Scenarios**:

1. **Given** an actor of either kind, **When** a lore entry of the right kind
   is picked, **Then** the card shows the entry's name and leads to it, and
   follows a later rename.
2. **Given** no such entry, **When** a name is typed, **Then** it is kept as
   text.
3. **Given** several selected actors, **When** a home town is set, **Then**
   all of them have it, or none do and the reason is shown.
4. **Given** a home town that is a lore entry a player may not read, **When**
   that player views the actor, lists filters, searches or types in the
   picker, **Then** nothing shows the entry's name or that one is set.
5. **Given** a linked lore entry, **When** it is deleted, **Then** actors no
   longer show it.

---

### User Story 6 - A player fills in their own background (Priority: P2)

A player sets the home town and faction of the character they play.

**Why this priority**: decided by the owner; small once story 5 exists.

**Independent Test**: as a player, set both on their own character, then try
the same on another actor.

**Acceptance Scenarios**:

1. **Given** the character a player holds, **When** they set a home town or
   faction, **Then** it is saved and the table sees it.
2. **Given** any other actor, **When** the player tries, **Then** it is
   refused.
3. **Given** the picker, **When** a player types, **Then** it offers only
   entries they may read, and naming an unreadable entry by any other route
   is refused in the same words as one that does not exist.
4. **Given** any of this, **When** it is saved, **Then** no lore entry has
   changed.

---

### User Story 7 - See who lives there (Priority: P3)

The page of a location or faction in the lore lists the actors that belong
to it, limited to those the reader may see.

**Why this priority**: it repays linking, but the gallery works without it.

**Independent Test**: link a visible and a hidden NPC to a town; its page
lists both to the Game Master and one to a player.

**Acceptance Scenarios**:

1. **Given** a town with linked actors, **When** its page is opened, **Then**
   it lists those the reader may see, each opening its actor.

### Edge Cases

- A world with no actors, or none a player may see, says what will appear
  here, and to a Game Master how to add one.
- An actor without class, level, type, home town or faction shows no blank
  label; it can still be found under "No home town" and "No faction".
- An old record can be an NPC that a player holds. Turned into a player
  character it stays theirs and is not offered.
- A character converted to an NPC and back returns with everything except
  its earlier offered setting: it is offered.
- A player who had edit access by hand, or owns a token of the actor, still
  sees it after it becomes an NPC. The confirmation says so.
- An actor renamed, converted, assigned or removed by someone else updates in
  an open gallery without a reload.
- A shared address may name a filter value the reader may not see. The
  gallery then shows no match and does not confirm the value exists.
- A Game Master types the name of a secret faction as plain text: anyone who
  sees the actor sees the text. The field says so.
- A player sets a home town where the Game Master had linked an entry the
  player can't read: the player's value replaces it. The player is not told
  that there was one.
- Very long names, 200 actors, and a 320-pixel-wide screen all stay usable.

## Requirements *(mandatory)*

### Functional Requirements

**The area**

- **FR-001**: "Actors" MUST replace "NPCs" as the name of the area in
  navigation, headings, settings and guides, for Game Masters and players.
  Rules terms such as "damage to NPCs" stay.
- **FR-002**: Every earlier address of the NPCs area MUST lead to Actors.
- **FR-003**: Everything the NPCs area could do MUST remain available.
- **FR-004**: Every actor the viewer may see MUST appear, tagged by kind, and
  every card MUST open its actor. Tags MUST NOT rely on colour alone.
- **FR-005**: Cards MUST follow the actor's kind as in stories 1.3 and 1.4,
  and offer only actions the viewer may take on that actor.
- **FR-006**: Cards in the overview's party MUST open their character.
- **FR-007**: A Game Master MUST be able to give an unassigned character to a
  player who has none, from the gallery.

**Finding**

- **FR-010**: Unassigned player characters MUST be one tap away.
- **FR-011**: Filters MUST cover kind, assigned or not, player, level, class,
  race or creature type, and, for Game Masters, visible to players; with part
  2, also home town and faction.
- **FR-012**: Class, level, race and type MUST use the game system's own
  words, declared by that system. A filter the system has no data for MUST be
  left out.
- **FR-013**: Sorting MUST offer name, recently changed and level; with part
  2, home town. Converting, assigning, editing the sheet and changing home
  town or faction all count as a change.
- **FR-014**: Search MUST match names; with part 2, home towns and factions.
- **FR-015**: Search, filters and sort MUST be in the page's address.
- **FR-016**: The gallery MUST offer a grid and a table with the same actors,
  tags, details and actions, and MUST let portraits be hidden in both. Both
  choices are remembered per browser and are not in the address, since they
  are one person's taste and not part of what is shared.
- **FR-017**: The gallery MUST be built so that another page can reuse it for
  other content. Changing other pages to use it is not included.

**Converting**

- **FR-020**: Only someone who runs the world MUST be able to convert an
  actor, by any route, including the existing edit form and assistants.
- **FR-021**: Converting an assigned character MUST be refused by the server
  with the way out in the message.
- **FR-022**: A character turned into an NPC MUST be hidden from players and
  not offered, in the same step.
- **FR-023**: An NPC turned into a player character MUST be visible to
  members, unassigned and offered, in the same step.
- **FR-024**: Nothing else about the actor MUST change (story 2.3).
- **FR-025**: A pick or assignment and a conversion at the same moment MUST
  resolve to exactly one of them, never to an NPC held by a player.
- **FR-026**: Before converting, the app MUST say what players will see.

**Home town and faction**

- **FR-030**: Each actor MUST be able to have one home town and one faction,
  each a lore entry of kind location or faction in the same world, or text.
- **FR-031**: Those who run the world MUST be able to
  set both, on one or several actors at once, all or nothing.
- **FR-032**: A player MUST be able to set both on the character they hold,
  and on no other actor.
- **FR-033**: Setting either MUST NOT change a lore entry.
- **FR-034**: Deleting a linked entry MUST clear it from its actors.
- **FR-035**: Location and faction pages MUST list their actors.
- **FR-036**: Both MUST travel with the world's export and with copies of the
  actor. A copy in another world keeps the name as text, and only if the
  person copying may read the entry.

**Secrecy**

- **FR-040**: A hidden NPC MUST NOT be revealed to a player by list, search,
  count, tag, filter option, address, message or live update.
- **FR-041**: A lore entry a player may not read MUST NOT be revealed as a
  home town or faction, by card, filter option, search, sort order, picker,
  export, copy, message or live update.
- **FR-042**: These rules MUST be enforced by the server.

**Assistants and telemetry**

- **FR-050**: An assistant MUST be able to do the same through its
  connection, under the same role checks: list with the same facts, convert,
  assign, offer, and read and set home town and faction. The screens are
  Actors and the actor's own page.
- **FR-051**: Usage counted MUST be limited to which action was used and
  whether it worked, never a name, search text or filter value.
- **FR-052**: The demo MUST show the same pages working.

### Key Entities

- **Actor**: gains a home town and a faction. Its kind, visibility and offered
  setting change together when converted.
- **Affiliation** (home town or faction): a lore entry or a text, never both.
- **Actor summary**: level, class and race or type as the game system
  declares them, read from the sheet and never stored twice.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From the world's overview, a Game Master reaches the list of
  unassigned characters in 2 taps, and the character in 3.
- **SC-002**: In a world of 200 actors, the gallery answers a filter, sort or
  search within 200 ms of the input, and first shows within 2 seconds.
- **SC-003**: Tests that look for a hidden NPC and an unreadable lore entry
  through every route in FR-040 and FR-041 find neither.
- **SC-004**: 100 repeated simultaneous pick-and-convert attempts never leave
  an NPC held by a player.
- **SC-005**: Converting there and back leaves sheet, inventory, pictures,
  lore links and tokens identical.
- **SC-006**: The gallery has no accessibility violation at WCAG 2.2 AA and
  no sideways page scroll at 320 pixels, in light and dark.
- **SC-007**: The owner chose the layout, and saw the finished screens at
  desktop and phone width before each merge.

## Assumptions

- "Who runs the world" means the owner and Game Masters, as elsewhere.
- One home town and one faction per actor are enough for now.
- A player reads "their own lore" as facts on their own character; the owner
  confirmed this. It gives no new right to edit lore entries.
- "Give to a player" uses the existing rule of one character per player.
- Converting several actors at once is not included.
- Items, vehicles and hazards stored as actors keep behaving as they do in
  today's NPCs area.
- Worlds have dozens to a few hundred actors, so no paging is needed.
