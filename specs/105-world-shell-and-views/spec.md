# Feature Specification: A World You Can Find Your Way Around

**Feature Branch**: `105-world-shell-and-views`

**Created**: 2026-12-12

**Status**: Draft

**Input**: The owner, after spec 104 upgraded the shared components:

> "with these upgraded components can we work on the world page … i think a
> more rich navigation might be in order because something like lore
> deserves its own destination page thoughts? and we want to split a gm's
> view and a players view bc a gm should see significantly more but a player
> more restrictive and sort of all about them and things related to them but
> let them branch out from there for rich context linking"
>
> "please spec kit it then clarify and ask me questions then plan and task
> then implement"

## Overview

A world today is one long page with ten sections (Overview, Scenes,
Players, NPCs, Lore, Items, Books, Abilities, Brought by players,
Settings). The Game Master and a player get the same page; sections only
hide pieces from a player. Single things have pages of their own (a lore
entry, a character, an item, an ability), but no area does: the only list
of a world's lore is a section of that one page, and stepping from it to an
entry leaves the world's navigation behind.

This feature gives a world:

1. **One frame around every world page.** The world's navigation stays in
   place from the home page to the lore, to an entry, to a character, and
   back.
2. **Destinations for the areas that deserve them**, starting with lore: a
   page of its own, browsable as the wiki it already is.
3. **Two homes.** The Game Master's is for running the game. A player's is
   about their character, and branches out from there.
4. **Links across kinds.** A character, an item, a scene or an ability shows
   what links to it, as a lore entry already does, and a player follows
   those links only as far as they may see.

Each of the four ships alone, in that order.

## Clarifications

### Session 2026-12-12

- Q: Is "shown" recorded per character or for the whole party? → A: Both: showing the party is the default, and the Game Master can show only chosen characters for a secret; a character's home lists what the party knows and what it alone knows.
- Q: Where does the players' recap of last time come from? → A: A new recap the Game Master writes for players, separate from their own session notes; players see only the recap.
- Q: Build all six stories in one run, or pause after phase 1? → A: All six straight through, in order, each pushed as its proof goes green; one review at the end.
- Q: What does a player's world navigation hold? → A: Both: their own sections first (My character, Party, People I've met, What I know, What I carry), then the world's areas filtered to what they may see, with empty areas and Settings hidden.
- Q: Who may write links, and to what? → A: Anyone who may edit a text may link from it, to what they themselves may see; a link typed to something hidden stays plain words for every reader until the Game Master relinks it.
- Owner, with that answer: the Game Master may also give the world a map, shown front and centre on the lore page, and a background, a header image and an icon for the world's look. All optional. → Added as User Story 7. Worlds are private to their members today, so "helps SEO" is met by link previews the Game Master opts into per world (off by default), never by indexing a private world.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The world stays around you (Priority: P1)

A member opens a world, reads the overview, opens a lore entry from it,
follows a link to a character, then goes back. At every step the world's
name and navigation are where they were: a rail beside the page on a wide
screen, a strip under the header on a phone. The entry that is open is
marked. Back returns to where they were on the page before.

**Why this priority**: Every other story lands inside this frame. Without
it a destination page is another island, which is the problem today.

**Independent Test**: With nothing else in this spec built, open a world,
then a lore entry, a character and an item from it: each shows the same
world navigation with the right entry marked, and Back returns to the
previous page at the place it was left.

**Acceptance Scenarios**:

1. **Given** a member on the world's home, **When** they open a lore entry,
   **Then** the world's navigation is still shown, with Lore marked.
2. **Given** a member on a character's page, **When** they pick another
   entry in the world's navigation, **Then** they arrive there without the
   world reloading around them.
3. **Given** a member who scrolled halfway down the home page and opened an
   entry, **When** they go back, **Then** the home page is where they left
   it.
4. **Given** a phone-width screen, **When** a member moves between world
   pages, **Then** the strip stays under the header and shows the current
   entry.

---

### User Story 2 - Lore has a home of its own (Priority: P1)

A member opens the world's lore and finds a wiki: entries arranged as the
authors nested them, filterable by tag, searchable by title and text, with
the recently changed ones to hand. Opening an entry shows it with what
links to it. The world's home keeps a short lore preview that leads here.

**Why this priority**: The owner named it. Lore is the area with the most
to browse, and it already has the structure (nesting, tags, links) that a
section of one page cannot show.

**Independent Test**: In a world with nested, tagged lore, open the lore
page: the nesting is shown, a tag narrows the list, a search finds an entry
by a word in its text, and only entries the member may see appear.

**Acceptance Scenarios**:

1. **Given** lore nested three deep, **When** a member opens the lore page,
   **Then** they can expand the nesting to any entry.
2. **Given** entries tagged "faction", **When** a member picks that tag,
   **Then** only those entries are listed.
3. **Given** an entry whose text mentions "Veldrath", **When** a member
   searches for "veldrath", **Then** the entry is found.
4. **Given** an entry a player has no access to, **When** that player
   browses, searches or filters the lore, **Then** it never appears, nor
   does any count, title or excerpt that would reveal it.
5. **Given** the world's home, **When** a member looks at its lore preview,
   **Then** it shows a few entries and leads to the lore page.
6. **Given** a Game Master, **When** they open the lore page, **Then** they
   can start a new entry from it.

---

### User Story 3 - The Game Master and the player each get their own home (Priority: P2)

The Game Master opens the world and sees what running it needs: the next
session and where the last one ended, the scenes, the roster and who has
claimed which character, the NPCs, what players have brought in, lore
drafts, and the world's settings.

A player opens the same world and sees their character first: its card and
sheet, a recap of last time written for players, the party, and what their
character carries, knows and has met. Every name leads to its page.

**Why this priority**: It is the owner's second ask, and it changes what
each person sees first. It depends on the frame (US1) to hold both homes.

**Independent Test**: Open one world as its Game Master and as a player:
the two homes differ as described, the player's names its character first,
and nothing on the player's home is something that player may not see.

**Acceptance Scenarios**:

1. **Given** a Game Master, **When** they open the world, **Then** their
   home shows the next session, scenes, roster, NPCs, what players brought,
   lore drafts and settings.
2. **Given** a player with a claimed character, **When** they open the
   world, **Then** their home leads with that character's card and a way to
   its sheet.
3. **Given** a player with no character yet, **When** they open the world,
   **Then** their home leads with choosing or claiming one.
4. **Given** a player who plays two characters in the world, **When** they
   open it, **Then** they can switch which character their home is about.
5. **Given** a Game Master, **When** they ask to see the world as a given
   player sees it, **Then** they see that player's home and nothing more,
   and can return to their own.
6. **Given** a player, **When** they look at their home, **Then** it has no
   setting, draft or entry the player may not see.

---

### User Story 4 - A player's world is about their character (Priority: P2)

On the player's home, "what my character knows and has met" lists the lore
entries and NPCs that character has been shown, and "what I carry" lists
its inventory. The Game Master decides what a player has been shown.

**Why this priority**: It is what makes the player's home theirs rather
than a smaller copy of the Game Master's. It needs a decision the world
does not record today (who has been shown what), so it follows US3.

**Independent Test**: As the Game Master, show one player an NPC and a lore
entry; that player's home lists both, another player's does not.

**Acceptance Scenarios**:

1. **Given** the Game Master shows the party an NPC, **When** any player
   opens their home, **Then** the NPC is listed under who they have met.
1. **Given** the Game Master shows one character a lore entry as a secret,
   **When** that character's player and another player open their homes,
   **Then** only the first lists it.
2. **Given** an NPC no one has been shown, **When** any player looks,
   **Then** it appears nowhere for them.
3. **Given** a character carrying three items, **When** its player opens
   their home, **Then** the three items are listed and lead to their pages.
4. **Given** the Game Master withdraws something they showed, **When** the
   player next looks, **Then** it is gone from their home and its page no
   longer opens for them.

---

### User Story 5 - Everything links to everything it touches (Priority: P3)

A character's page shows the lore entries, items and scenes that link to
it; an item's page shows the characters carrying it and the lore that
mentions it; a scene's page shows who and what appears in it. A player
follows these links only as far as they may see.

**Why this priority**: The owner's "rich context linking". Lore already
links outward and shows what links to an entry; this spreads that to every
kind. It is the widest change and is worth most once US1–US4 exist.

**Independent Test**: Write a lore entry linking a character and an item;
both pages list the entry under what links to them, and a player who cannot
see the entry does not see it listed.

**Acceptance Scenarios**:

1. **Given** a lore entry links a character, **When** a member opens the
   character, **Then** the entry is listed under what links to it.
2. **Given** a character carries an item, **When** a member opens the item,
   **Then** the character is listed as carrying it, if the member may see
   the character.
3. **Given** a link to something a player may not see, **When** that player
   reads the text holding it, **Then** they see the words the author wrote,
   not a link, and not the target's title.
4. **Given** the target of a link is deleted, **When** anyone reads the
   text, **Then** the words remain and the link is marked as leading
   nowhere for those who may edit it.

---

### User Story 6 - The compendium gets destinations too (Priority: P3)

NPCs, items, abilities and books each get a destination page like lore's:
browsable, filterable, searchable, previewed on the home page.

**Why this priority**: The same treatment for the other browsable areas,
once lore has proved it. They already share one compendium page, so each
is a smaller step than lore.

**Independent Test**: Open the items destination: it lists the world's
items a member may see, narrows by a filter and a search, and each leads to
its page inside the world's frame.

**Acceptance Scenarios**:

1. **Given** a world with forty items, **When** a member opens the items
   destination, **Then** they can narrow them by search and by kind.
2. **Given** an NPC not shown to players, **When** a player opens the NPCs
   destination, **Then** it is not listed.

---

### User Story 7 - A world that looks like itself (Priority: P2)

The Game Master gives the world its look: an icon, a header image, a
background, and a map of the world. The icon and header sit in the world's
frame; the background lies behind its pages; the map leads the lore page,
where a member can open it full-size and zoom in. None of it is required:
a world without them looks as worlds do today.

If the Game Master chooses, a link to the world shared in a chat shows a
card with the world's name, icon or header, and its short description.

**Why this priority**: The owner asked for it with the new structure: it
is what makes the frame and the lore page feel like this world rather
than any world. It needs the frame (US1) and the lore page (US2) to have
somewhere to sit, and is independent of the two homes.

**Independent Test**: As the Game Master, upload an icon, a header, a
background and a map; every world page shows the icon and header, the
lore page leads with the map, and removing them returns the plain look.

**Acceptance Scenarios**:

1. **Given** a Game Master on the world's settings, **When** they upload
   an icon, a header, a background and a map, **Then** each appears where
   described for every member, at every width.
2. **Given** a world with a map, **When** a member opens the lore page,
   **Then** the map is the first thing on it, and opens full-size and
   zoomable.
3. **Given** a world with none of these, **When** anyone opens it, **Then**
   it looks as it does today, with no empty frames or broken images.
4. **Given** an image too large or of a kind not accepted, **When** the
   Game Master uploads it, **Then** they are told why, and the world keeps
   what it had.
5. **Given** a Game Master who turned link previews on, **When** a link to
   the world is pasted into a chat, **Then** the chat shows the world's
   name, image and short description.
6. **Given** link previews left off (the default), **When** a link to the
   world is pasted anywhere, **Then** the preview shows ThunderForge's own
   card and nothing of the world.

---

### Edge Cases

- **A Game Master who also plays a character.** They get the Game Master's
  home, and can open their character's player view from it.
- **Owner and TrustedPlayer roles.** An Owner gets the Game Master's home.
  A TrustedPlayer gets the player's home with whatever more their role
  already grants elsewhere.
- **A large world.** Lore with 500 entries stays browsable: the nesting
  opens a level at a time, and search answers without loading every entry.
- **Nothing yet.** A world with no lore, no NPCs or no items shows each
  destination's empty state, with a way to add one for those who may.
- **Access changes while a page is open.** An entry a player loses access
  to stops opening for them; a list refreshes on its next load without it.
- **A link from outside.** Someone who is not a member opening a world page
  link is told they cannot see it, without learning whether the target
  exists.
- **Mapless play.** A world with no maps still has both homes; nothing here
  requires a scene to have a map.
- **Branding and readability.** A busy or bright background MUST NOT make
  a page's text hard to read, in either theme; the background is laid
  under the page, never behind text without a surface between.
- **A replaced image.** Uploading a new header, icon, background or map
  replaces the old one for everyone on their next page load.

## Requirements *(mandatory)*

### Functional Requirements

**The frame (US1)**

- **FR-001**: Every page under a world MUST be shown inside one frame
  holding the world's name and navigation.
- **FR-002**: The frame's navigation MUST mark the area the current page
  belongs to (an entry's page marks its area: a lore entry marks Lore).
- **FR-003**: Moving between pages of one world MUST NOT reload the frame,
  and Back MUST return to the previous page at the position it was left.
- **FR-004**: The frame MUST work from a 320 px phone to a 2560 px screen:
  a rail beside the page on wide screens, a strip under the header on
  narrow ones (the spec 104 layout suite holds it to this).
- **FR-005**: The play page, which is the board itself, MUST keep its own
  full-screen layout; the frame leads to it and back.

**Lore (US2)**

- **FR-006**: A world MUST have a lore destination page listing the lore
  entries the member may see.
- **FR-007**: The lore page MUST show entries as their authors nested them,
  opening a level at a time.
- **FR-008**: The lore page MUST narrow the list by tag and find entries by
  words in their title or text.
- **FR-009**: The lore page MUST list recently changed entries.
- **FR-010**: Nothing a member may not see (entries, titles, excerpts,
  counts, tags used only by hidden entries) MUST reach them through
  browsing, filtering or search.
- **FR-011**: Lore pages MUST be addressed by an opaque identifier, never
  by the entry's title (spec 012 FR-012a). Existing title-based addresses
  MUST keep working by sending the reader to the identifier's address.
- **FR-012**: The world's home MUST keep a short preview of each area that
  has a destination, leading to it.

**Two homes (US3)**

- **FR-013**: A world MUST show a Game Master's home to its Owner and Game
  Masters, and a player's home to its players.
- **FR-014**: The Game Master's home MUST show the next session and where
  the last ended, the scenes, the roster with claims, the NPCs, what
  players brought, lore drafts, and the world's settings.
- **FR-015**: The player's home MUST lead with the player's character
  (card and a way to its sheet), then a recap of last time for players,
  the party, and what the character carries, knows and has met.
- **FR-016**: A player with no character MUST be led to choose or claim
  one; a player with several MUST be able to switch which one their home
  is about.
- **FR-016a**: A player's navigation MUST lead with their own sections (My
  character, Party, People I've met, What I know, What I carry), followed
  by the world's areas (Lore, NPCs, Items, Scenes, and the rest) filtered
  to what that player may see. An area with nothing the player may see,
  and the Settings, MUST NOT appear for them.
- **FR-017**: A Game Master MUST be able to see the world as a chosen
  player sees it, without gaining or losing anything themselves.
- **FR-018**: The recap of last time for players MUST be a piece the Game
  Master writes for players, separate from the Game Master's own session
  notes, which no player ever sees. The latest recap leads the player's
  home; with none written yet, the home says so and shows when the party
  last played.

**About their character (US4)**

- **FR-019**: The Game Master MUST be able to keep a lore entry hidden from
  players, and to show a hidden NPC or lore entry to players' characters,
  and to withdraw it.
- **FR-020**: Showing MUST default to the whole party (every player's
  character in the world, including characters claimed later), in one
  action. The Game Master MUST also be able to show something to chosen
  characters only, for a secret. A character's home MUST list both, and
  MAY mark which it alone was shown.
- **FR-021**: The player's home MUST list what their character has been
  shown and what it carries, each leading to its page.

**Links (US5)**

- **FR-022**: Every character, item, scene and ability page MUST list what
  links to it, as a lore entry's does.
- **FR-023**: A link MUST be writable from lore text and from the
  descriptions of characters, items and scenes, to any of those kinds, by
  anyone who may edit that text. Suggestions offered while writing MUST
  list only what the writer may see.
- **FR-023a**: A link written to something its writer may not see MUST NOT
  resolve: it stays plain words for every reader, the Game Master
  included, until someone who may see the target links it. Typing a name
  MUST NOT reveal whether a hidden thing by that name exists.
- **FR-024**: A link to something the reader may not see MUST read as the
  words the author wrote, with no link and no title of the target.
- **FR-025**: A link whose target is gone MUST keep its words, and show
  those who may edit the text that it leads nowhere.

**Compendium destinations (US6)**

- **FR-026**: NPCs, items, abilities and books MUST each have a destination
  page that lists, narrows and searches what the member may see, previewed
  on the home page.

**The world's look (US7)**

- **FR-030**: A Game Master MUST be able to give a world an icon, a header
  image, a background image and a world map, each optional, and to
  replace or remove each.
- **FR-031**: The icon and header MUST appear in the world's frame on
  every world page; the background MUST lie behind the world's pages
  without lowering the readability of their text in either theme.
- **FR-032**: The world map MUST lead the lore page when set, and open
  full-size and zoomable.
- **FR-033**: Uploads MUST be limited by kind and size, with a plain reason
  on refusal, using the limits the app applies to other images.
- **FR-034**: A world's images MUST be seen only by its members, except
  as FR-035 allows.
- **FR-035**: A Game Master MAY turn on link previews for a world, off by
  default. When on, a link to any of the world's pages MUST unfurl as the
  world's name, its header or icon, and its short description, and
  nothing else of the world (no entry, character or player names). When
  off, a link MUST unfurl as ThunderForge's own card.
- **FR-036**: A world MUST NOT be indexed by search engines whatever its
  previews setting; previews are for links people share.

**Throughout**

- **FR-027**: What a member may see MUST be decided by the server for
  every page, list, search, count and link; hiding it in the page is not
  enough.
- **FR-028**: No part of this feature may act as a Game Master: it shows
  and links what people wrote and decided, and nothing decides for them.
- **FR-029**: Each story MUST ship with its own e2e proof, and every new
  page MUST be covered by the spec 104 layout suite in both themes and all
  six widths.

### Key Entities

- **World frame**: what stays around every page of a world: its name, its
  navigation, the current area.
- **Destination**: an area's own page (lore first, then NPCs, items,
  abilities, books) with its preview on the home page.
- **Home**: the page a member lands on in a world; a Game Master's or a
  player's.
- **Players' recap**: what the Game Master writes for players about last
  time; separate from the Game Master's own notes, and the only part of
  them a player sees.
- **Shown record**: that the Game Master has shown an NPC or a lore entry
  to the whole party, or to chosen characters only; withdrawable.
- **Link**: a written reference from one thing's text to another thing in
  the world, of any kind, with the words the author used.
- **World look**: a world's optional icon, header, background and map,
  and whether its links unfurl as a preview.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From any page of a world, any other area of it is one choice
  away, on every width from 320 px to 2560 px.
- **SC-002**: A member finds a named lore entry in a world of 500 entries
  within 3 actions from the world's home.
- **SC-003**: Moving between pages of one world shows the new page within
  1 second on a typical connection, with the frame never disappearing.
- **SC-004**: In an audit of every page, list, search and link, a player
  sees nothing they may not see: zero leaks, checked by automated tests for
  each kind.
- **SC-005**: A player's home names their character within the first
  screen, at every width.
- **SC-006**: Every new page passes the spec 104 layout suite with no new
  known problems recorded.
- **SC-007**: A Game Master gives a world its icon, header, background and
  map in under 2 minutes, and every world page shows them on next load.
- **SC-008**: With previews off, a shared world link reveals nothing of
  the world; with them on, it reveals only the name, image and short
  description. Both checked by automated tests.

## Assumptions

- **Phasing.** The stories are built in order, each on its own: US1+US2
  first (the frame and lore), then US7 (the world's look, which dresses
  the frame and the lore page), then US3, US4, US5, US6. All six are built
  in one run, each pushed as its proof goes green, with the owner's review
  at the end.
- **Lore gains a hidden state.** Today every member reads every lore
  entry; spec 012's levels (Viewer, Editor, Owner) only raise who may edit.
  This feature lets the Game Master keep an entry hidden (a draft or a
  secret), visible to players only once shown (US4). Existing entries stay
  visible, so nothing a player reads today disappears.
- **The Game Master's notes become theirs.** The world's session notes can
  be read by any member today. Under FR-018 they become the Game Master's
  alone; the text they hold now is copied once into the players' recap, so
  players keep what they could already read.
- **The NPC switch stays.** An NPC's existing "visible to players" switch
  keeps meaning visible to every player; "shown" adds a finer grant on top.
- **The scrolling home stays.** The home page keeps the scroll-and-jump
  sections of spec 104's stream; its sections become previews.
- **Staging and play.** The front door spec 100 built (home, then play)
  stays; this changes what the home holds, not how a session starts.
- **Search** covers titles and text of what the member may see within one
  world; searching across worlds is out of scope.
- **Out of scope**: a player writing their own notes or journal (a natural
  follow-on for the player's home), anything that generates content for
  the Game Master, and changes to the board.
