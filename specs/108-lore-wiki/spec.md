# Feature Specification: Lore as a Wiki, Read Like a Book

**Feature Branch**: `108-lore-wiki`

**Created**: 2026-12-15

**Status**: Draft

**Input**: The owner:

> "For lore I want to see if we can beef it up: add photo upload for page
> cover photos, and a header photo, so a photo that displays before the
> lore entry, and a photo that the words wrap around on the first header,
> like a fancy book. And could we beef up the UI of the lore page to make
> it more functional, like a wiki almost? With auto indexing and so on.
> Help me brainstorm ways to make world lore more robust."

## Overview

Lore today is a capable notebook: Markdown with `[[links]]` and the list
of what links back, pasted images, revisions with restore, a tree of
parents and children, tags, search, hidden drafts, a "recently changed"
list on the world's lore page, and optional sync to a repository. What it
is not yet is a place people *want* to read. An entry opens as a column of
text; nothing says where it sits in the world, what is near it, or what is
missing; and the only way to keep a secret from players is to hide the
whole entry.

This feature makes lore read like a well-made book and work like a wiki,
in five parts, each shippable alone and built in this order:

1. **The book look**: a cover image across the top of an entry, a lead
   image the opening paragraph wraps around, a drop cap, and in-world
   documents (letters, notices, handouts) set apart as what they are.
2. **The wiki structure**: a table of contents, breadcrumbs and
   neighbours, automatic indexes, links to entries not yet written,
   alternative names, previews on hover, and the upkeep views a Game
   Master needs to keep a growing world tidy.
3. **Infoboxes**: the facts about a place, a person or a faction in a
   panel beside the text, from a template for its kind, and indexes built
   from those facts.
4. **Secrets**: parts of an entry only the Game Master sees until they
   reveal them, to everyone or to one player at a time, with a record of
   what was revealed to whom; and players' own private notes.
5. **Time and place**: a timeline of dated events on the world's own
   calendar, lore pinned to places on scene maps, and session recaps that
   say where each entry last came up.

ThunderForge never runs a game for anyone, and lore stays the Game
Master's. Assistants (spec 107) may write everything here that does not
need a file sent, and what they write carries the AI-assisted mark.

## Clarifications

### Session 2026-12-15

- Q: Where may the image the text wraps around go? → A: Beside the
  opening paragraph only: one lead image per entry, like a book's first
  page.
- Q: May a cover image be seen differently by the Game Master and by
  players? → A: No. Whoever may see the entry sees its cover; hiding the
  entry hides the cover. No new visibility rule.
- Q: Which comes first after the book look: wiki structure or secrets? →
  A: Wiki structure.
- Q: How much is in this round? → A: Everything brainstormed, in one
  spec, built as five stories in order, each shippable alone.
- Planning (2026-12-15) found three things that change the spec: the
  repository sync is the Game Master's own copy and already exports
  hidden entries, so secret blocks travel with it rather than being left
  out; links to a duplicated title keep going to the older entry, with
  duplicates listed for upkeep; and map pins go on the world's map (drawn
  by the page) rather than scene maps (drawn by the engine, where spec
  030's map objects already open lore).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An entry opens like the page of a book (Priority: P1)

A Game Master gives *The Cracked Cauldron* a cover: a painting of the
crooked tavern, uploaded from their computer. It runs across the top of
the entry, behind the title, and fades into the page. They drag a focal
point onto the cracked sign so that on a phone, where the cover is
narrow, the sign is what stays in frame. They add a lead image, a sketch
of Mother Hesk, which sits beside the opening paragraph with the text
flowing around it and a caption beneath: "Mother Hesk, drawn by Pell".
They switch on a drop cap, so the first letter is set large like an
illuminated page. Further down, Hesk's credit notice is written as an
in-world document and is set apart on the page as a pinned notice, not
as more of the Game Master's prose.

Everywhere the entry appears small (the world's lore page, search
results, a link's preview, an index), its cover appears as a thumbnail.

**Why this priority**: It is what the owner asked for first, and it is
self-contained: every entry that gains a cover is better at once, with
nothing else built.

**Independent Test**: Give one entry a cover with a focal point, a lead
image with a caption, a drop cap and one in-world document. Open it at a
phone's width and a desktop's, in both themes; open the world's lore page
and search; check what a player sees.

**Acceptance Scenarios**:

1. **Given** an entry with no images, **When** the Game Master uploads a
   cover, **Then** it shows across the top of the entry, behind or above
   the title, and fades into the page.
2. **Given** a cover, **When** the Game Master sets its focal point and
   the entry is opened at a phone's width, **Then** the focal point is
   within the visible crop.
3. **Given** an entry, **When** the Game Master adds a lead image with a
   caption, **Then** the opening paragraph wraps around it on a wide
   screen, and on a narrow screen the image sits above the paragraph at
   full width with its caption, never squeezing the text into a sliver.
4. **Given** the drop cap is on, **When** the entry is read, **Then** the
   first letter of the opening paragraph is set large across several
   lines; **And** when the opening paragraph is not text (a list, an
   image, a heading), no drop cap is drawn.
5. **Given** an in-world document in an entry (a letter, a notice or a
   handout), **When** it is read, **Then** it is visibly set apart in the
   style of its kind, and can be opened on its own to show a player.
6. **Given** an entry with a cover, **When** it is listed on the lore
   page, in search, in an index or in a link's preview, **Then** its cover
   appears as a thumbnail cropped around the same focal point.
7. **Given** a player who may see the entry, **When** they open it,
   **Then** they see the same cover, lead image and documents as the Game
   Master; **And** a player who may not see the entry sees none of its
   images anywhere.
8. **Given** the Game Master removes or replaces a cover or lead image,
   **When** the entry is read, **Then** the old image is gone everywhere,
   thumbnails included.

---

### User Story 2 - Lore works like a wiki (Priority: P2)

A player in the middle of a long entry about the mages' tower uses the
table of contents beside the text to jump to "The Cellar", and the
contents follow along as they scroll. Breadcrumbs above the title say
*The Apprentices › The Cracked Cauldron › The Cellar Under the Cauldron*,
and "previous" and "next" step to the entries beside it. At the bottom of
*The Cracked Cauldron*, an "In this section" list shows every entry filed
under it, each with its thumbnail.

The Game Master writes "the cellar door bears the mark of the
[[Humming Order]]", and *Humming Order* has no entry yet. The link shows
as not yet written; one click opens a new entry titled "Humming Order",
filed where the Game Master chooses. Their "Wanted" list shows every such
link across the world, with how many entries ask for it.

They give *Mother Hesk* the alias "Hesk", so `[[Hesk]]` goes to her
page. On her page, "Unlinked mentions" lists four entries that name her
without linking; one click makes each a link.

Hovering a link (or pressing and holding on a phone) shows a preview: the
cover thumbnail, the title and the opening lines. The world's lore page
offers an A–Z index, an index per tag ("Taverns", "Locations"), and a
"Random entry" button. The Game Master also sees upkeep views: orphans
(entries nothing links to and that link to nothing), drafts untouched for
weeks, and the wanted list.

**Why this priority**: A world with fifty entries is lost without
structure. Every reader, player or Game Master, gains from it, and it
builds on the links and tree that already exist.

**Independent Test**: In a world with a tree of entries, links between
them, a link to an unwritten title and an alias, check the contents,
breadcrumbs, neighbours, child list, wanted list, red link creation,
alias resolution, unlinked mentions, previews, indexes and upkeep views,
as the Game Master and as a player.

**Acceptance Scenarios**:

1. **Given** an entry with headings, **When** it is opened on a wide
   screen, **Then** a table of contents beside the text lists its
   headings, jumps to each, and marks the one being read; **And** on a
   narrow screen it is a collapsed list at the top.
2. **Given** an entry filed under others, **When** it is opened, **Then**
   breadcrumbs show its path from the top, each step a link, and
   "previous" and "next" step to its neighbours under the same parent.
3. **Given** an entry with entries filed under it, **When** it is opened,
   **Then** an "In this section" list shows them with thumbnails, in the
   tree's order.
4. **Given** a link to a title no entry has (and no alias names), **When**
   the entry is read, **Then** the link is shown as not yet written;
   **And** the Game Master can create the entry from it in one step, with
   the title filled in; **And** a player sees the words without a
   working link.
5. **Given** links to unwritten titles anywhere in the world, **When** the
   Game Master opens the wanted list, **Then** each title is listed once,
   with the entries asking for it.
6. **Given** an entry with aliases, **When** any alias is written as a
   link, **Then** the link goes to that entry; **And** an alias that would
   name two entries is refused with the entry that already has it.
7. **Given** entries that name another entry's title or alias in their
   text without linking, **When** the Game Master opens its unlinked
   mentions, **Then** each is listed with the sentence, and one action
   turns that mention into a link, as a revision of the mentioning
   entry.
8. **Given** a link, **When** a reader hovers or presses and holds it,
   **Then** a preview shows the target's thumbnail, title and opening
   lines; **And** a player never sees a preview of an entry they may not
   see.
9. **Given** the lore page, **When** a reader opens the A–Z index, a tag's
   index or "Random entry", **Then** each lists or picks only entries that
   reader may see.
10. **Given** the Game Master, **When** they open the upkeep views,
    **Then** orphans, drafts not edited for 30 days, and the wanted list
    are shown; **And** players never see the upkeep views.

---

### User Story 3 - The facts at a glance (Priority: P3)

The Game Master marks *The Cracked Cauldron* as a Location. A panel
appears beside the text with the Location's fields: region, ruler or
keeper, population, notable for. They fill "keeper" with a link to
[[Mother Hesk]] and "region" with "Tower Quarter". They mark Mother Hesk
a Person (role, faction, whereabouts, status) and the Humming Order a
Faction. On the lore page, the "Locations" index lists every location,
and filtering by region "Tower Quarter" lists the Cauldron and its
neighbours. A Game Master who needs a kind ThunderForge does not offer
("Ship", "Deity") makes their own, with their own fields.

**Why this priority**: It turns prose into facts that indexes can use,
and it depends on the wiki structure's indexes being there.

**Independent Test**: Give entries the built-in kinds and one custom
kind, fill their fields (including links), and check the panel, the
kind's index and a field filter, as the Game Master and as a player.

**Acceptance Scenarios**:

1. **Given** an entry, **When** the Game Master gives it a kind, **Then**
   a panel beside the text shows that kind's fields, blank until filled;
   **And** on a narrow screen the panel sits after the opening paragraph.
2. **Given** the built-in kinds (Location, Person, Faction, Item, Event),
   **When** a world is new, **Then** each is available with its fields.
3. **Given** a field holding a `[[link]]`, **When** it is shown, **Then**
   the link works as in the text, and counts as a link for backlinks,
   wanted pages and orphans.
4. **Given** a custom kind the Game Master made, **When** they add,
   rename or remove one of its fields, **Then** entries of that kind show
   the change, and values of a removed field are kept until the Game
   Master clears them, not silently lost.
5. **Given** entries of a kind, **When** a reader opens that kind's index
   and filters by a field's value, **Then** the matching entries the
   reader may see are listed.
6. **Given** a field the Game Master marks as theirs alone, **When** a
   player reads the entry, **Then** that field is not in the panel.

---

### User Story 4 - Secrets kept inside an entry (Priority: P4)

*The Cracked Cauldron* is open to the players, but its last paragraph
says what is behind the cellar door. The Game Master marks that
paragraph as a secret. Players read the entry without it, and nothing on
the page hints that anything is missing. When the apprentices open the
door, the Game Master reveals the secret to everyone, or only to Birdie,
whose character was the one who looked. The entry keeps a record:
"revealed to Birdie (as Ex), 15 December", and the Game Master can hide
it again.

Birdie keeps her own notes on the entry ("Hesk lied about the familiar"),
which only she sees.

**Why this priority**: It changes what a Game Master can safely write in
open entries, but it touches what players see everywhere, so it comes
after the structure it must respect.

**Independent Test**: In an open entry, mark a secret, read it as each of
two players, reveal it to one, then to all, then hide it; check search,
previews, indexes, unlinked mentions and history for leaks; write a
player note and read the entry as the other player and as the Game
Master.

**Acceptance Scenarios**:

1. **Given** a secret block in an open entry, **When** a player reads the
   entry, **Then** the block is absent, with no gap, marker or count that
   gives it away.
2. **Given** a secret block, **When** anything else shows the entry's
   words to a player (search, previews, revisions, link lists, the
   repository sync, an assistant reading as a player), **Then** the
   block's words are absent there too.
3. **Given** a secret block, **When** the Game Master reveals it to one
   player's character, **Then** that player sees it, and other players do
   not; **And** when revealed to everyone, every player who may see the
   entry sees it.
4. **Given** a revealed secret, **When** the Game Master hides it again,
   **Then** players lose it, and the record keeps both the reveal and the
   hiding, with who and when.
5. **Given** a link inside a secret block, **When** a player cannot see
   the block, **Then** the link does not appear in the target's backlinks
   for that player.
6. **Given** a player's note on an entry, **When** anyone else reads the
   entry, the Game Master included, **Then** the note is not shown.

---

### User Story 5 - Time and place (Priority: P5)

The Game Master sets up the world's calendar: twelve months with their own
names, and the year "1047 After the Sundering". They give *The Night the
Sign Split* a date, and it appears on the world's timeline among the other
dated entries, which a reader can step through by era or year.

They pin *The Cracked Cauldron* to the tavern on the world's map, the
one shown on the lore page. Players see a small marker there and open the
entry from the map, if they may see it.

After each session, the Game Master writes a short recap and links the
lore that came up. Each linked entry then says "Last came up: session 6,
the Cellar Door", and the recap list doubles as a log of the campaign.

**Why this priority**: It connects lore to the rest of play, but each
part stands on what the first four stories built.

**Independent Test**: Define a calendar, date three entries, check the
timeline; pin an entry to the world map and open it from the map as a
player; write two recaps linking entries and check "last came up".

**Acceptance Scenarios**:

1. **Given** a world calendar with named months and an era, **When**
   entries are given dates on it, **Then** the timeline lists them in
   order, grouped by year, showing dates the way the calendar names them.
2. **Given** an entry with a date range (a war, a reign), **When** the
   timeline is shown, **Then** the entry spans its range.
3. **Given** an entry pinned to a spot on the world's map, **When** a
   reader who may see both opens the map, **Then** a marker is there and
   opens the entry; **And** a player who may not see the entry sees no
   marker.
4. **Given** a session recap linking entries, **When** those entries are
   opened, **Then** each shows the most recent recap that mentioned it;
   **And** the recap list shows recaps newest first.
5. **Given** a world with no calendar set, **When** an entry is dated,
   **Then** the date is taken on a plain numbered calendar
   (year, month, day) that the Game Master can rename later without
   losing dates.

### Edge Cases

- An image that is too large, not an image, or fails to upload is refused
  with the reason, and the entry is unchanged.
- An entry's cover is set, then the entry is hidden: the cover disappears
  for players with the entry, from every listing and preview.
- A lead image on an entry whose text is empty: shown alone with its
  caption, nothing to wrap.
- A heading repeated twice in one entry: the contents list both, each
  jumping to its own place.
- An alias equal to another entry's title: refused, naming that entry.
- A red link whose title is later created by someone else: it becomes a
  normal link everywhere, and leaves the wanted list.
- Two entries with the same title (allowed today): a link to that title
  goes to the older entry, as today, and the Game Master's upkeep views
  list duplicate titles so they can rename one.
- Unlinked-mention detection must not match inside existing links, code,
  or partial words ("Hesk" inside "Heskett").
- A secret block that contains the entry's only mention of a link target:
  that link is invisible to players everywhere, backlinks included.
- A secret revealed to a player whose character is later unclaimed: the
  reveal follows the character, not the person.
- Deleting an entry pinned to the map, dated on the timeline or linked from
  recaps: the pins and timeline items go with it; recaps keep the words
  and lose the link.
- A custom kind deleted while entries use it: those entries keep their
  field values as plain facts until given another kind.
- An assistant connected as a player's character reads lore: it sees what
  that player sees, secrets included only when revealed to that
  character.

## Requirements *(mandatory)*

### Functional Requirements

**Book look (US1)**

- **FR-001**: The Game Master (and anyone allowed to edit the entry) MUST
  be able to upload, replace and remove a cover image for an entry.
- **FR-002**: A cover MUST carry a focal point, set by the editor, and
  every crop of the cover (banner at any width, thumbnails) MUST keep the
  focal point in frame.
- **FR-003**: The cover MUST be shown across the top of the entry and
  fade into the page in both themes.
- **FR-004**: An entry MUST be able to have one lead image with an
  optional caption, shown beside the opening paragraph with the text
  wrapping around it on wide screens, and above it at full width on
  narrow screens.
- **FR-005**: An entry MUST be able to have a drop cap on its opening
  paragraph, switched on or off per entry; it is drawn only when the
  opening is a paragraph of text.
- **FR-006**: The editor MUST offer in-world document blocks of at least
  three kinds (letter, notice, handout), each shown in a style of its
  kind, and each openable on its own for showing to players.
- **FR-007**: An entry's cover MUST be its thumbnail everywhere the entry
  is listed or previewed.
- **FR-008**: Images MUST be seen exactly by those who may see the entry,
  in the entry and in every listing, preview and direct request.
- **FR-009**: Images MUST be stored on the instance's own storage, with
  limits on size and type stated on refusal.

**Wiki structure (US2)**

- **FR-010**: An entry with two or more headings MUST show a table of
  contents, beside the text on wide screens and collapsed at the top on
  narrow ones, marking the heading being read.
- **FR-011**: An entry MUST show breadcrumbs of its place in the tree and
  links to its previous and next sibling.
- **FR-012**: An entry with children MUST list them, with thumbnails, in
  the tree's order.
- **FR-013**: A link to a title no entry or alias names MUST be shown as
  not yet written; an editor MUST be able to create the entry from it in
  one step; a reader without the right to create sees plain words.
- **FR-014**: The Game Master MUST have a wanted list of unwritten link
  titles with the entries asking for each.
- **FR-015**: An entry MUST be able to have aliases; a link to an alias
  goes to its entry; an alias may name only one entry in a world and
  never another entry's title.
- **FR-016**: The Game Master MUST be able to list an entry's unlinked
  mentions and turn any of them into a link, recorded as a revision of the
  mentioning entry.
- **FR-017**: Links MUST show a preview of their target on hover or press
  and hold, for readers who may see the target.
- **FR-018**: The lore page MUST offer an A–Z index, an index per tag and
  a random entry, each limited to what the reader may see.
- **FR-019**: The Game Master MUST have upkeep views: orphans, drafts not
  edited for 30 days, duplicate titles, and the wanted list.

**Infoboxes (US3)**

- **FR-020**: An entry MUST be able to have one kind; built-in kinds MUST
  include Location, Person, Faction, Item and Event, each with fields.
- **FR-021**: The Game Master MUST be able to create, rename and delete
  custom kinds and their fields, per world.
- **FR-022**: Field values MUST accept text and `[[links]]`; links in
  fields count as links everywhere links are counted.
- **FR-023**: A field MUST be markable as the Game Master's alone, never
  shown to players.
- **FR-024**: Each kind MUST have an index, filterable by a field's
  value, limited to what the reader may see.
- **FR-025**: Values of a removed field MUST be kept until cleared.

**Secrets (US4)**

- **FR-026**: An editor MUST be able to mark blocks of an entry as
  secret; secret blocks are shown only to those who run the world and to
  players they are revealed to.
- **FR-027**: A secret MUST be revealable to all players or to chosen
  characters, and hideable again; every reveal and hiding MUST be
  recorded with who, to whom and when.
- **FR-028**: A secret's words MUST be absent for a reader without it in
  every place lore's words reach that reader: the entry, search,
  previews, revisions, backlinks, unlinked mentions, indexes and
  assistants reading for them. (The repository sync is the Game Master's
  own copy and carries secret blocks marked as secret, so they survive a
  round trip.)
- **FR-029**: A player MUST be able to keep private notes on an entry,
  seen by no one else.

**Time and place (US5)**

- **FR-030**: The Game Master MUST be able to define the world's calendar:
  month names and lengths, and named eras; a world without one uses a
  plain numbered calendar.
- **FR-031**: An entry MUST be able to have a date or a date range on the
  world's calendar; the timeline MUST list dated entries in order, by
  year, as the reader may see them.
- **FR-032**: An editor MUST be able to pin an entry to a spot on the
  world's map (the map shown on the lore page); readers who may see both
  see a marker that opens the entry. On scene maps, the map objects of
  spec 030 already open a lore entry and stay the way to do it there.
- **FR-033**: The Game Master MUST be able to write session recaps that
  link entries; an entry MUST show the latest recap that linked it.

**Across all stories**

- **FR-034**: Every new surface MUST show a player only what that player
  may see, as lore already does.
- **FR-035**: Every new write that does not need a file MUST be
  reachable for assistants (spec 107) under the matching scope, and what
  an assistant writes MUST carry the AI-assisted mark; image uploads stay
  out of assistants' reach.
- **FR-036**: Every new page and panel MUST pass the layout suite (spec
  104) in both themes at all six widths.
- **FR-037**: Lore URLs MUST stay opaque identifiers (spec 012,
  FR-012a), aliases included: an alias resolves links, never addresses.
- **FR-038**: Nothing here runs the table: recaps, timelines and pins are
  written by people; ThunderForge never writes them on its own.

### Key Entities

- **Entry imagery**: an entry's cover (image, focal point) and lead image
  (image, caption), and the drop cap switch.
- **Document block**: a block in an entry's text of a kind (letter,
  notice, handout), with its own words.
- **Alias**: another name for an entry, unique within a world.
- **Wanted title**: a link target no entry or alias names, derived from
  links, with the entries asking for it.
- **Entry kind**: built-in or custom per world, with ordered fields (name,
  Game-Master-only or not).
- **Field value**: an entry's value for a field of its kind; may hold
  links.
- **Secret block**: a marked part of an entry's text, with its reveal
  record (to all, or to characters; who; when; hidden again).
- **Player note**: a player's private note on an entry.
- **World calendar**: months (names, lengths), eras.
- **Entry date**: a date or range on the calendar.
- **Map pin**: an entry at a point on the world's map.
- **Session recap**: a dated, numbered write-up by the Game Master with
  the entries it links.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A Game Master gives an entry a cover with a focal point, a
  lead image with a caption and a drop cap in under 2 minutes.
- **SC-002**: At every width the layout suite measures, the cover's focal
  point is inside the visible crop, and no text column is narrower than
  a readable measure beside a lead image.
- **SC-003**: From any entry in a world of 100 entries, a reader reaches
  any other entry they may see in 3 steps or fewer using breadcrumbs,
  section lists, indexes or links.
- **SC-004**: A link to an unwritten title becomes a new entry in one
  action, and leaves the wanted list as soon as the entry exists.
- **SC-005**: In a leak test across every new surface (entry, search,
  previews, indexes, wanted list, mentions, kinds, timeline, pins, recaps,
  revisions, assistants), a player sees no word, image or count
  from anything they may not see.
- **SC-006**: Opening an entry with a cover and a table of contents feels
  as quick as opening one without: the text is readable before the cover
  has finished loading.
- **SC-007**: Every new page passes the layout suite in both themes at
  all six widths.
- **SC-008**: An assistant can do every non-upload part of this feature
  through its tools, and each write it makes is marked AI-assisted.

## Assumptions

- Lead image placement is the opening paragraph only, one per entry
  (owner's decision); any further images stay inline as today.
- One cover per entry, visible exactly as the entry is (owner's
  decision).
- "Not edited for 30 days" defines a stale draft; it is a fixed number in
  this round.
- Built-in kinds and their fields are ThunderForge's own wording, not
  copied from any publisher (sheet sources are scope-only).
- Secret reveals follow characters, matching how lore is already shown to
  characters, so reveals survive a player swapping devices but follow the
  character if it changes hands.
- The world calendar is per world; a game system pack may later supply a
  default calendar, but none is required here.
- Session recaps here are a list of dated write-ups; the existing single
  "players' recap" on the world stays as it is and may later be folded in.
- Repository sync (spec 034) is the Game Master's own copy: it already
  exports hidden entries, and it carries secret blocks marked as secret
  so they survive a round trip.
- Image storage reuses the storage lore's pasted images already use.
