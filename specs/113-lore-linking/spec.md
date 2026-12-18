# Feature Specification: Lore That Links Itself

**Feature Branch**: `113-lore-linking`

**Created**: 2026-12-17

**Status**: Draft

**Input**: The owner, choosing all four on 2026-12-17: "Make a world's lore
wiki richer and better connected." (1) Link as you write: when an entry is
saved, any title or alias of another entry it mentions becomes a link, a
per-world setting the Game Master can turn off, with a single auto-made link
undoable without it coming back on the next save, and hidden or GM-only
entries never linked from text players can see. (2) Link the whole world:
one action that finds every unlinked mention across a world's lore and
previews each proposed link to accept or reject, in the web app and as an
assistant tool. (3) A relationship graph: typed, directional relationships
between entries, shown on each entry and as a filterable graph of the world,
readable and writable by assistants. (4) Deeper wiki import: importing a
Wiki.js Markdown wiki through the existing assistant tools keeps aliases,
page-to-page links, stated relationships, images and session notes.

## Overview

Spec 108 made lore a wiki: `[[links]]` with backlinks, aliases, link
previews, a wanted list, upkeep views, kinds with infoboxes, secret blocks,
session recaps, and, for one entry at a time, **unlinked mentions**: the
Game Master opens an entry, sees which other entries name it without
linking, and turns each mention into a link as a revision of the mentioning
entry (`loreUnlinkedMentions`, `linkLoreMention`). Assistants (spec 107) can
do the same through their tools.

That is still one entry, one mention, one click at a time, and it only
happens when someone thinks to look. A world of two hundred entries stays
mostly unlinked. Links also say only that two entries are connected, never
how: nothing records that the Humming Order _rules_ the Tower Quarter or that
Mother Hesk is an _enemy of_ the Order. And a Game Master arriving with an
existing wiki can have an assistant copy the pages in, but the aliases, the
links between pages, the images inside the text and the session notes fall
away on the way.

This feature extends what spec 108 built, in four stories, each shippable
alone and built in this order:

1. **Link as you write**: the mention finder from spec 108 runs on every
   save, so names become links without anyone asking.
2. **Link the whole world**: the same finder runs across every entry at
   once and shows its proposals for review.
3. **Relationships**: typed connections between entries, on each entry and
   as a graph of the world.
4. **Deeper wiki import**: what the assistant tools need so a Wiki.js wiki
   arrives with its connections intact.

It reuses the existing mention rules (whole words, case ignored, never
inside code, links or block fences, longest name first) rather than
defining a second set.

ThunderForge never runs a game for anyone. Assistants help a human Game
Master: they propose links, record relationships the Game Master or the
source states, and import what the Game Master asks them to. What they write
carries the AI-assisted mark, and nothing here writes lore on its own
initiative outside a save someone made.

## Clarifications

### Session 2026-12-17

- Q: Should a save link every unlinked mention of another entry, or only the first in each entry? → A: Only the first mention of each target in an entry, and none when the entry already links that target.
- Q: May a Game Master add their own relationship types per world? → A: Yes, per world, each with a wording for both directions and a both-ways flag, modelled on custom entry kinds; the rules for renaming and retiring a type are FR-035 to FR-039.
- Q: What does importing the same source again do to entries a previous import made? → A: It updates only entries nobody has edited since that import, and reports the rest.
- Q: An import of 120 pages spends about 4 minutes waiting on spec 107's limit of 60 calls a minute. Should imports go faster? → A (owner, 2026-12-17): Yes. The import tools get their own allowance of about 300 calls a minute per connection, and every other tool keeps 60 (FR-040). This amends spec 107's limit for the import tools only.
- Planning (2026-12-17) found that a non-hidden entry is seen by every member, while hidden entries and secret blocks can each be shown to chosen players later. So "never linked from text players can see" becomes: hidden entries are never the target of an automatic link or a proposal, wherever the mention is (FR-004).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Names become links as the Game Master writes (Priority: P1)

The Game Master writes a new entry, _The Cellar Door_: "Mother Hesk keeps the
key, though the Humming Order has tried twice to take it from the Cracked
Cauldron." They save. _Mother Hesk_, _Humming Order_ and _Cracked Cauldron_
are all entries in the world, so each name is now a link, and each target's
backlinks list _The Cellar Door_. Nobody had to type brackets.

The word "Order" in the next sentence was also linked, because "Order" is an
alias of the Humming Order, and here it means something else. The Game
Master undoes that one link. It goes back to plain words and stays plain on
every later save. Undoing is not a choice between links and no links: the
other links stay.

_The Sealed Vault_ is a hidden draft. The open entry mentions "the vault"
nowhere, but a later open entry says "the Sealed Vault", and that name is
not linked: a link would tell players the entry exists. Nor is it linked
inside a secret block or another hidden entry, because those can be shown
to players later; the Game Master can still link it by hand.

A Game Master who prefers to link by hand switches the world's setting off,
and saves leave text exactly as written.

**Why this priority**: It is the change every entry feels at once, it needs
nothing else from this spec, and it stops new lore being written unlinked.

**Independent Test**: In a world with linking on, save entries that name
other entries' titles and aliases, a hidden entry's title, a name shared by
two entries and a name inside code; undo one auto-made link and save again;
switch the setting off and save; read each entry as the Game Master and as a
player.

**Acceptance Scenarios**:

1. **Given** linking is on and an entry being saved names another entry's
   title or alias in its prose, **When** it is saved, **Then** the saved
   text links the first mention of that entry, written with the words the
   author used, later mentions stay plain, and the target's backlinks list
   the entry; **And** an entry that already links the target anywhere
   gains no second link to it.
2. **Given** an auto-made link, **When** an editor undoes it, **Then** the
   words go back to plain text as a new revision, and later saves of that
   entry do not link that name to that target again.
3. **Given** an undone link, **When** the editor later links the same name
   by hand, **Then** the hand-made link stays; undoing records a refusal of
   automatic links only, never of links people make.
4. **Given** a target that is hidden, **When** any entry names it,
   anywhere in its text (secret blocks and hidden entries included, since
   they may be shown to players later), **Then** no automatic link or
   proposal is made; a link typed by hand is kept as typed.
5. **Given** a name shared by two entries, an entry naming itself, or a name
   inside code, an existing link, a Markdown link or a block fence, **When**
   the entry is saved, **Then** no link is made there.
6. **Given** linking is off for the world, **When** anyone saves an entry,
   **Then** the text is saved exactly as written.
7. **Given** a save that made links, **When** the editor looks at the
   result, **Then** they are told how many names were linked, and the
   revision history shows the links as part of that save.
8. **Given** an entry saved by an assistant, **When** linking is on, **Then**
   the same rules apply, and the revision carries the AI-assisted mark as
   the assistant's other writes do.
9. **Given** another member has the entry open, **When** the save with its
   new links lands, **Then** their view updates to the saved text without a
   reload, as it would for any save.

---

### User Story 2 - The Game Master links the whole world at once (Priority: P2)

The Game Master imported forty entries last month, and almost none of them
link to each other. They open the lore upkeep page and choose **Link the
whole world**. A list comes back, grouped by entry: _The Tower Quarter_ would
link "Humming Order" in "The Humming Order holds the quarter by fear" to the
_Humming Order_; _Pell_ would link its first "Mother Hesk". Each proposal shows
the entry, the sentence with the name marked, and the target.

They reject the proposal that links "Order" in "in order to", accept the rest
of _The Tower Quarter_'s proposals together, and accept everything else with
one action. Each entry that changed gains one revision. The rejected
proposal does not come back the next time they run it.

Their assistant can do the same: asked to "tidy up the links in my world",
it lists the proposals, tells the Game Master what it found, and applies the
ones the Game Master agrees to.

**Why this priority**: Story 1 keeps new text linked; this one fixes the text
already there, including everything imported before this feature existed.

**Independent Test**: In a world of entries that name each other without
linking, including hidden entries, secret blocks and an undone link, run the
action as the Game Master; accept one proposal, reject one, accept an
entry's group and then the rest; change one entry between preview and
accept; run it again. Repeat through the assistant tools.

**Acceptance Scenarios**:

1. **Given** a world's lore, **When** whoever runs the world runs the
   action, **Then** every unlinked mention that Story 1's rules would link
   is proposed once, with its entry, its sentence and its target, grouped by
   entry.
2. **Given** proposals, **When** the Game Master accepts one, an entry's
   group, or all, **Then** each changed entry gains exactly one revision
   holding all its accepted links, and backlinks update.
3. **Given** a rejected proposal, **When** the action runs again, **Then**
   it is not proposed again; rejecting and undoing an auto-made link are the
   same refusal.
4. **Given** an entry edited after the preview was made, **When** its
   proposals are accepted, **Then** that entry is left unchanged and
   reported as changed since, and the other entries' links are made.
5. **Given** a player, or an editor who does not run the world, **When**
   they look for the action, **Then** it is not offered and the tool refuses
   them.
6. **Given** an assistant with permission to write lore on a Game Master's
   connection, **When** it lists and applies proposals, **Then** the result
   is the same as in the app, and each revision carries the AI-assisted
   mark.
7. **Given** a world with nothing to link, **When** the action runs,
   **Then** it says so rather than showing an empty list.
8. **Given** linking is off for the world (Story 1), **When** the Game
   Master runs this action, **Then** it still works; the setting governs
   saves, not this review.

---

### User Story 3 - Entries say how they are related (Priority: P3)

On _Mother Hesk_'s page the Game Master adds three relationships: she is a
_member of_ the Apprentices, an _enemy of_ the Humming Order, and _located
in_ the Cracked Cauldron. A Relationships panel on her page lists them, and
each target's panel shows the other side: the Apprentices list her among
their members; the Humming Order lists her as an enemy; the Cauldron lists
her among those found there. One relationship, _serves_ the Pale Lady, is
marked as the Game Master's alone; players never see it, on either entry.

The world's **Graph** shows entries as points and relationships as arrows.
The Game Master filters it to Factions and Persons, and to _ally of_ and
_enemy of_, and sees the Humming Order's rivalries at a glance. A player
opening the same graph sees only the entries and relationships they may
see, and opening a point opens its entry.

**Why this priority**: It turns "these two are connected" into "this is how",
which links cannot say. It stands on its own but is more useful once Stories
1 and 2 have connected the world.

**Independent Test**: Add relationships of several types between entries of
several kinds, including one marked as the Game Master's, one to a hidden
entry and one inside a world with per-entry permissions; check each entry's
panel, the graph and its filters as the Game Master and as two players;
delete an entry and check its relationships are gone. Repeat the reads and
writes through the assistant tools.

**Acceptance Scenarios**:

1. **Given** two entries, **When** an editor of the first adds a
   relationship of a type to the second, **Then** both entries' panels show
   it, the first in the type's own wording and the second in its reverse
   wording.
2. **Given** a symmetric type (ally of, enemy of), **When** it is shown on
   either entry, **Then** it reads the same way on both.
3. **Given** the same relationship (same pair, same type, same direction)
   already exists, **When** it is added again, **Then** it is refused,
   naming the existing one.
4. **Given** a relationship, **When** an editor of its first entry removes
   it or changes its note, **Then** both panels and the graph show the
   change.
5. **Given** a relationship marked as the Game Master's alone, or one whose
   other entry a player may not see, **When** that player reads either
   entry, searches, or opens the graph, **Then** the relationship is not
   shown and nothing counts or hints at it.
6. **Given** the world's graph, **When** a reader filters by entry kind and
   by relationship type, **Then** only matching entries and relationships
   are drawn, and the filters can be cleared in one step.
7. **Given** the graph, **When** a reader opens a point, **Then** its entry
   opens; **And** the graph offers a list view of the same relationships for
   readers who cannot use the drawing.
8. **Given** an entry with relationships is deleted, **When** anyone looks
   at its former partners, **Then** the relationships are gone from their
   panels and the graph.
9. **Given** an assistant with permission to read lore, **When** it reads an
   entry's relationships or the world's, **Then** it gets what its
   connection may see; **And** with permission to write lore it can add,
   change and remove relationships, marked as AI-assisted.
10. **Given** a member has an entry or the graph open, **When** a
    relationship they may see is added, changed or removed, **Then** their
    view updates without a reload.
11. **Given** the Game Master creates a type "sworn to" / "has sworn",
    **When** they relate entries with it and later rename it, **Then** every
    relationship of that type reads the new wording; **And** when they
    retire it, its relationships stay, it leaves the pickers, and they can
    move its relationships to another type in one action.

---

### User Story 4 - A wiki arrives with its connections (Priority: P4)

A Game Master has run their campaign on a Wiki.js wiki for two years: 180
pages in folders, with tags, page-to-page links, pictures inside the text,
a few pages with "also known as" lines, a folder of session notes, and a
"Relations" section on many faction pages. They export it as Markdown and
ask their assistant to bring it into their ThunderForge world.

The assistant reads the files where they are and uses its ThunderForge
tools. Each page becomes an entry, filed in the same tree, with its tags and
its alternative names as aliases. Unpublished pages arrive as hidden drafts.
Once every page exists, links between pages become lore links, and links to
pages that were never written are on the wanted list. Pictures arrive as the
entry's own images, in the places the text had them. Each session note
becomes a session recap with its date, linking the entries it names. Where a
page states a relationship ("Relations: Enemy of [[Humming Order]]"), the
assistant records it. When it is done it tells the Game Master what it could
not carry over: two broken links, one embedded video.

The assistant runs it again a week later, after the Game Master added pages
in the old wiki. The new pages arrive; the existing ones are matched to the
entries they made, not duplicated.

**Why this priority**: Most Game Masters who would move to ThunderForge
already keep their world somewhere. It depends on Story 3 for relationships
and benefits from Story 2 for the links the source never made.

**Independent Test**: Give an assistant a fixture Wiki.js export (folders,
tags, front matter, an unpublished page, aliases, page links including one
broken, inline images, session notes with dates, a stated relationship) and
have it import through the tools; compare the world with the source; run the
import again on a changed export.

**Acceptance Scenarios**:

1. **Given** a source page, **When** it is imported, **Then** it becomes an
   entry with its title, text, place in the tree, tags and aliases, and an
   unpublished page becomes a hidden entry.
2. **Given** page-to-page links in the source, **When** every page has been
   imported, **Then** each link to an imported page is a lore link to its
   entry, and each link to a page that does not exist is a link to an
   unwritten title on the wanted list.
3. **Given** images inside a page's text, **When** it is imported, **Then**
   each image is stored as one of that entry's images, without its bytes
   passing through the conversation, and shown where the text had it.
4. **Given** session notes in the source, **When** they are imported,
   **Then** each becomes a session recap with its date and title, linking
   the entries it names.
5. **Given** a relationship the source states in a recognisable form,
   **When** the page is imported, **Then** the relationship is recorded with
   the matching type; **And** a relationship the source does not state is
   never invented.
6. **Given** a source imported before, **When** it is imported again,
   **Then** entries whose current revision is still the one an import
   wrote are updated from the source as a new revision; entries anyone has
   edited since are left as they are and reported, with who edited them
   last; new pages become entries; and pages gone from the source are
   reported, never deleted.
7. **Given** an import, **When** it finishes, **Then** the assistant can
   report what was imported and what was not carried over, and everything
   it wrote carries the AI-assisted mark.
8. **Given** a large wiki, **When** it is imported, **Then** each page costs
   the assistant a small, fixed number of tool calls, not one per alias, tag
   or link.

### Edge Cases

- A name that is also an ordinary word ("Order", "Hope"): Story 1 links it;
  the undo refusal stops it returning, and Story 2's reject does the same.
  Names shorter than three letters are never linked automatically.
- Two names overlapping at one place ("Mother Hesk" and "Hesk"): the longer
  wins, as spec 108's mention finder already does.
- An entry's title changes after links to it were made: the links follow the
  entry, as today; the new title is linked from later saves; refusals still
  apply to the entry, not to the old words.
- A target entry is hidden after links to it were made: existing links are
  left as they are (a reader who may not see the target already sees plain
  words); new automatic links to it stop.
- A refusal's target entry is deleted: the refusal goes with it.
- Two editors save the same entry at once: the existing conflict rule
  (second save refused, reload) applies; automatic links never turn a save
  into a merge.
- An auto-link pass that would push an entry over its size limit: the entry
  is saved as written, without links, and the editor is told.
- A relationship from an entry to itself: refused.
- A relationship whose world type is renamed or retired: see FR-037 and
  FR-038.
- A relationship between two entries a player may each see, but marked as
  the Game Master's: hidden from that player on both entries, in the graph
  and from any count.
- A world graph with hundreds of entries: still readable, with filters and
  the list view; a world with no relationships shows an empty graph that
  says how to add one.
- A source wiki page whose title equals an existing entry's title in the
  world: the import reports the clash and does not overwrite an entry it did
  not make.
- A source link to a page anchor (`/page#section`): becomes a link to the
  page's entry.
- A source image that cannot be fetched or is not an image: the text keeps a
  note of it, and the import report lists it.
- An assistant connected as a player's character: it may read relationships
  as that player sees them, and may not run Story 2's action or import.

## Requirements _(mandatory)_

### Functional Requirements

**Link as you write (US1)**

- **FR-001**: Each world MUST have a lore linking setting, on for every
  world, which whoever runs the world can switch off and on. Switching it on
  never rewrites existing entries; it applies to saves from then on.
- **FR-002**: While the setting is on, every save of an entry's text (by a
  person or an assistant) MUST link the unlinked mentions of other entries'
  titles and aliases in that text, using spec 108's mention rules, written
  with the words the author used. Only the first unlinked mention of each
  target in an entry is linked, and none when the entry already links that
  target anywhere in its text.
- **FR-003**: Automatic links MUST NOT be made to the entry itself, to a name
  shared by more than one entry, to names shorter than three letters, or
  inside code, existing links, Markdown links or block fences.
- **FR-004**: Automatic links and proposals MUST NOT target a hidden entry,
  wherever the mention is: text that only those who run the world see today
  (a hidden entry, a secret block) can be shown to players later. A link
  typed by hand to a hidden entry is kept, and is shown to a player as plain
  words, as today.
- **FR-005**: An editor MUST be able to undo an automatic link. Undoing
  restores the plain words as a new revision and records a refusal for that
  source entry and that target, so later saves and Story 2 never propose
  that link again. A refusal never removes or blocks a link a person types.
- **FR-006**: The editor MUST be told after a save how many names were
  linked, and automatic links MUST be recognisable as automatic in the
  editor until changed, so they can be undone.
- **FR-007**: Automatic linking MUST happen on the server as part of the
  save, in the same revision, so every client receives the saved text with
  its links through the usual fan-out.

**Link the whole world (US2)**

- **FR-008**: Whoever runs the world MUST be able to ask for every link
  proposal in the world in one action: each unlinked mention FR-002 to
  FR-005 would link, with its source entry, sentence and target, grouped by
  source entry.
- **FR-009**: They MUST be able to accept or reject proposals one at a time,
  an entry's group at a time, or all at once. Accepting writes one revision
  per changed entry; rejecting records the same refusal as FR-005.
- **FR-010**: An entry changed since the proposals were made MUST NOT be
  written; it MUST be reported as changed so the proposals can be fetched
  again.
- **FR-011**: The listing and the accepting MUST be available to assistants
  on a Game Master's connection with permission to write lore, with the
  same rules and the AI-assisted mark on what they write. They MUST be
  refused to players, to editors who do not run the world, and to
  assistants connected as a character.

**Relationships (US3)**

- **FR-012**: An editor of an entry MUST be able to add a relationship from
  it to another entry in the same world, of one type, with an optional short
  note, and to change the note or remove it.
- **FR-013**: The built-in types MUST include: member of, ally of, enemy
  of, located in, parent of, child of, rules, worships and serves. Each type
  has a wording for each direction ("member of" / "has member"); ally of and
  enemy of are symmetric; parent of and child of are each other's reverse
  and the same relationship is never stored both ways. Whoever runs the
  world MAY add the world's own types, each with a wording for each
  direction and a both-ways flag, as they add their own entry kinds
  (FR-035 to FR-039).
- **FR-014**: The same pair, type and direction MUST NOT exist twice, and an
  entry MUST NOT relate to itself.
- **FR-015**: Each entry MUST show its relationships in both directions,
  grouped by type, each opening the other entry.
- **FR-016**: A relationship MUST be markable as the Game Master's alone. A
  reader sees a relationship only when they may see both entries and it is
  not marked; otherwise it is absent from both entries, the graph, search,
  counts and assistants reading for them.
- **FR-017**: The world MUST have a graph view of the entries and
  relationships the reader may see, filterable by entry kind (spec 108) and
  by relationship type, where opening a point opens its entry, with a list
  view of the same relationships beside it.
- **FR-018**: Deleting an entry MUST delete its relationships. Retiring a
  world's own relationship type MUST keep its relationships readable until
  the Game Master moves or removes them (FR-038).
- **FR-019**: Assistants MUST be able to read an entry's and a world's
  relationships as their connection may see them, and, with permission to
  write lore, add, change and remove them, marked as AI-assisted.
- **FR-020**: The parent of / child of types describe the world's people and
  things, and MUST stay separate from the lore tree (spec 108's filing of
  entries under others); neither changes the other.

**Deeper wiki import (US4)**

- **FR-021**: The assistant tools MUST let an assistant create an entry with
  its title, text, place in the tree, hidden state, tags, aliases and kind
  in one call, so a page costs a small, fixed number of calls.
- **FR-022**: An entry MUST be able to carry where it was imported from (the
  source page's path) and an assistant MUST be able to find entries by that
  path, so a re-run can match pages to entries it made and links can be
  resolved by path.
- **FR-023**: Once pages are imported, an assistant MUST be able to turn the
  source's page-to-page links into lore links by source path in one action
  per world (or per entry), without sending every entry's text back; links
  to unknown paths become links to unwritten titles.
- **FR-024**: An image uploaded through an entry's upload ticket (spec 110)
  MUST be placeable inside the entry's text, so the source's image
  references can be replaced by the entry's own images.
- **FR-025**: An assistant MUST be able to create a session recap with its
  played-on date, title and text, linking entries by `[[link]]` as the app
  does; the recap tools that exist MUST suffice or be extended to do so.
- **FR-026**: Relationships the source states in a recognisable form (a
  front-matter field or a section naming a type and a page) MUST be
  recordable through FR-019's tools; the guide MUST say an assistant records
  only stated relationships and never infers them from prose.
- **FR-027**: Importing MUST NOT overwrite an entry the import did not make;
  a title clash is reported. A re-run updates an entry (or recap) only while
  its current revision is the one an import wrote; one edited since by
  anyone, a person, an assistant outside the import, or Story 1 or 2's
  linking, is left alone and reported. Aliases and tags are added by a
  re-run, never removed; pages gone from the source are reported, never
  deleted.
- **FR-028**: The assistants guide (`docs/guides/ai-assistants.md`) MUST
  describe importing a Wiki.js wiki: what is carried over, what is not, and
  the order of steps (pages, then links, then images, relationships and
  recaps, then Story 2 for mentions the source never linked).

**The world's own relationship types (US3)**

- **FR-035**: Whoever runs the world MUST be able to create a relationship
  type with a wording for each direction and a both-ways flag; a both-ways
  type has one wording. Assistants on a Game Master's connection with
  permission to write lore MAY do the same.
- **FR-036**: A type's wordings MUST be unique within the world, ignoring
  case, across the built-in types and the world's own. Built-in types
  cannot be renamed, retired or deleted.
- **FR-037**: Renaming a world type MUST change its wording everywhere at
  once; its relationships belong to the type, not to the words. Its
  both-ways flag MAY change only while it has no relationships.
- **FR-038**: Retiring a world type that has relationships MUST keep them
  readable, editable and removable, and MUST stop new relationships of that
  type; the type leaves the pickers. The Game Master MUST be able to move a
  retired type's relationships to another type in one action, where any
  that would duplicate an existing relationship are left in place and
  reported. A retired type MAY be restored.
- **FR-039**: A world type with no relationships, retired or not, MUST be
  deletable outright. Players see a type's wording only on relationships
  they may see; the graph's type filter lists only types among those.
- **FR-040**: The wiki-import tools (`importLorePage`,
  `importSessionRecap`, `resolveImportedLoreLinks`, `loreImportSource`)
  MUST have their own per-connection allowance of 300 calls a minute,
  separate from the 60 a minute every other assistant tool keeps, so an
  import neither waits on nor spends the ordinary allowance. This amends
  spec 107's limit (its FR-032) for these tools only.

**Across all stories**

- **FR-029**: Every change here (a save with automatic links, an accepted
  batch, an undone link, a relationship or relationship type added, changed
  or removed, the setting switched) MUST go through the server, be
  authorised there, be persisted with who made it and when, and fan out to
  the world's other members as world events, so open entries, panels and
  the graph update without a reload. A rejection that changes no entry is
  persisted the same way but announces nothing: only those who run the
  world see refusals, and their own view refreshes.
- **FR-030**: World events and their payloads MUST carry identifiers, never
  titles, aliases, notes or text, so a player's client learns of a change
  only by reading it through the same visibility rules as any other read.
- **FR-031**: Surfaces added here (links, proposals, previews, panels,
  graph, counts, events, import reports, assistant reads for a player) MUST
  NOT show a player a title, alias, note, secret's words or relationship they
  may not see.
- **FR-032**: All writes MUST be refused while the world's play is paused,
  as other lore writes are.
- **FR-033**: Every new page and panel MUST pass the layout suite (spec 104)
  in both themes at all six widths.
- **FR-034**: The feature MUST ship its own slice, `pnpm e2e:lore-linking`
  (constitution principle VI), crossing lore editing, the upkeep page, the
  graph and the assistant tools.

### Key Entities

- **Lore linking setting**: per world; on or off; who changed it and when.
- **Automatic link**: a link made by a save rather than typed; known as
  automatic until someone edits it, so it can be undone.
- **Link refusal**: a source entry and a target entry between which
  automatic linking and proposals stop; made by undoing an automatic link or
  rejecting a proposal; who and when.
- **Link proposal**: derived, never stored: a source entry, the mention's
  place and sentence, a target entry, and the source's revision it was read
  from.
- **Relationship type**: a wording for each direction (one, if both-ways),
  the both-ways flag, built-in or the world's own, and for a world's own
  type whether it is retired; who made it and when.
- **Relationship**: a source entry, a target entry, a type, an optional
  note, whether it is the Game Master's alone, who made it and when.
- **Import source reference**: on an entry or recap, the source page path it
  came from and the revision the last import wrote, so a re-run can tell
  whether anyone has edited it since.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: In a world where entries name each other, a saved entry links
  every eligible name with no extra action, and a save with links feels as
  quick as one without.
- **SC-002**: A Game Master reviews and applies the link proposals for a
  world of 200 entries in under 10 minutes, and an accepted batch is in
  every other member's open view within 2 seconds.
- **SC-003**: An undone or rejected link never comes back, across at least
  10 further saves and runs of the whole-world action.
- **SC-004**: In a leak test across every surface (auto-links, proposals,
  previews, relationship panels, graph, counts, events, assistant reads as a
  player), a player sees no title, alias, note, secret or relationship they
  may not see.
- **SC-005**: A reader finds every relationship of one type among one kind
  of entry in a world of 300 entries in under 30 seconds using the graph's
  filters.
- **SC-006**: A fixture Wiki.js export of at least 100 pages imports with
  every page, tag, alias, image, session note and stated relationship
  present, and every link between existing pages resolved; what was not
  carried over is listed, none of it silently lost.
- **SC-007**: The import costs no more than 5 tool calls per page on
  average, links and images included.
- **SC-008**: `pnpm e2e:lore-linking` proves the feature in about ten
  minutes on one shard, and every new page passes the layout suite.

## Assumptions

- Spec 108's mention rules and its one-entry unlinked mentions stay as they
  are; this spec runs the same finder on save and across the world, and an
  entry's own unlinked mentions list honours the new refusals.
- Linking is on by default for every world, existing ones included, because
  the owner chose it as the default behaviour with a switch to turn it off;
  existing text changes only when next saved or when Story 2 is used.
- Automatic linking applies to an entry's body text. Infobox field values
  (spec 108) keep their hand-made links and are not linked automatically in
  this round.
- Relationships connect lore entries only. Characters (actors) already
  appear in lore through links; relationships to them are out of scope here.
- Who may add a relationship is anyone who may edit its source entry, as
  with tags and aliases.
- The graph shows relationships, not every `[[link]]`; links already have
  backlinks and upkeep views.
- "Wiki.js Markdown" means Wiki.js 2.x's Markdown pages with YAML front
  matter (title, description, published, tags, dates) and links written as
  page paths. Other Markdown wikis may import the same way, but Wiki.js is
  the one proved by a fixture.
- Import runs entirely through assistants' existing kind of tools; there is
  no server-side importer and no upload of a whole wiki. The assistant reads
  the files where they are, as with spec 110's upload tickets.
- Repository sync (spec 034) is unchanged; relationships are not written to
  the repository in this round.
- No new assistant permission is added: link proposals, relationships and
  import use the existing lore read and write permissions, with the Game
  Master connection required where whoever runs the world is required.
