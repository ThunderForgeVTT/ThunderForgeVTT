# Feature Specification: Lore Tools That Need No Database

**Feature Branch**: `117-lore-assistant-tools`

**Created**: 2026-12-17

**Status**: Draft

**Input**: The owner, 2026-12-17: "we need more tools if you are having to
call into postgres". While enriching a world's lore through ThunderForge's
assistant tools, an assistant had to read the vtt-dev database directly to
get its work done. An assistant should never need database access. Three
gaps were found: no way to read one lore entry by its id, search results too
heavy to come back at all, and no way to change a few words of an entry
without resending all of it. A fourth item asks for an audit of the rest of
the lore and assistant tools for the same two patterns: something only
reachable by slug, or only by reading a whole body.

## Overview

Spec 107 gave assistants tools generated from ThunderForge's own GraphQL
schema, and specs 108, 110 and 113 gave them a lore wiki to work in: links,
aliases, tags, relationships, unlinked mentions, imports. Every one of those
tools hands out entry **ids**. The only tool that reads one entry,
`loreEntry`, takes a world and a **slug**. An assistant holding an id from a
search hit, a relationship or a mention has no tool that turns it into the
entry.

Search does not fill the gap. A tool's answer is every plain field of what it
returns and of each thing one level down, so each `searchLore` hit carries
the entry's whole Markdown and its rendered HTML. Three hits passed 30 KB.
Under the size cap an assistant sets (`max_bytes`, 40 000 by default) the
answer came back as an empty list with "9 skipped": the search worked and
the assistant saw nothing.

Writing has the matching problem. `updateLoreEntry` replaces the whole body.
To fix one word, an assistant reads the entry, resends all of it with the
revision it read, and hopes nothing was cut on the way. On a long entry
that is where text gets lost.

So the assistant read the database. This feature closes the gap in three
stories, each shippable alone, and lists what the audit found as candidate
scope:

1. **Read an entry by id**, as the person may see it.
2. **Search that comes back**: light, paged hits; bodies fetched by id.
3. **Edit in place**: exact text replacements against a base revision,
   saved as one revision.

Every tool here is a GraphQL field first, exposed to assistants the way
every other tool is. Reads need `world:read`; the edit needs `lore:write`.
Nothing here lets an assistant see more than the person it acts for, and
nothing here deletes, runs the table or touches a paused world.

## Clarifications

### Session 2026-12-17

No answers yet: the owner was not reachable in the session that wrote this
spec. Five questions are open, each with a recommendation; three of them
stand as open markers in the text (FR-014, FR-040, and the long-body
edge case). The answers go here as `Q → A` lines before planning.

- Open Q1 (FR-014): Should the light search be a new tool beside
  `searchLore`, or should `searchLore` itself become light and paged?
  Recommended: a new light, paged tool; `searchLore` keeps serving the web
  app but is no longer offered to assistants.
- Open Q2 (FR-040): Which audit candidates does this feature take on?
  Recommended: C1-C3 (light lore index, light write answers, light nested
  entries); C4 and C5 later.
- Open Q3 (edge case, long bodies): When an entry's body is larger than the
  assistant's size cap, should the read by id offer a way to read it in
  parts? Recommended: no; the body is dropped whole with the standard
  footer, the description tells the assistant to raise `max_bytes`, and
  nothing is ever cut mid-text.
- Open Q4 (FR-021): Should a replacement be able to change every occurrence
  of its text, for renames, or only exactly one? Recommended: exactly one,
  as the owner described; renames stay a sequence of unique replacements.
- Open Q5 (FR-001): Should the read by id also return the entry's infobox
  field values, dates and map pin? Recommended: yes; they are small, and an
  assistant enriching lore needs them or it is back to the database.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An assistant reads an entry from its id (Priority: P1)

A Game Master asks an assistant to tidy the lore about the Humming Order.
The assistant's relationship tool says the Order rules the Tower Quarter and
gives the Tower Quarter's id. The assistant reads the Tower Quarter by that
id: its Markdown, title, kind, parent, aliases, tags, whether it is hidden,
its current revision and its imagery. It never needs the slug, and never
needs the database.

**Why this priority**: Every other lore tool hands out ids, so without this
read the rest of the toolset dead-ends. It is also what makes stories 2 and
3 work: light search hits and partial edits both assume a body can be
fetched by id.

**Independent Test**: As a Game Master's assistant connection, take an id
from any lore tool's answer (a search hit, a relationship, an unlinked
mention), read the entry by that id, and get the entry. As a player's
connection, read a hidden entry's id and an entry with a secret, and see
exactly what that player sees in the app.

**Acceptance Scenarios**:

1. **Given** an entry the person may read, **When** the assistant reads it
   by id, **Then** the answer holds its Markdown, title, slug, kind, parent,
   aliases, tags, hidden flag, current revision id and imagery, and no
   rendered HTML.
2. **Given** an entry with a `:::secret` block the person may not see,
   **When** the assistant reads it by id, **Then** the Markdown is the one
   the person sees in the app, without that secret.
3. **Given** a hidden entry and a player's connection, **When** the
   assistant reads it by id, **Then** the answer is the same as for an entry
   that does not exist: nothing says a hidden entry is there.
4. **Given** an id from a world the connection was not granted, **When** the
   assistant reads it, **Then** the answer is the same as for an id that
   does not exist.
5. **Given** the id of a deleted entry, **When** the assistant reads it,
   **Then** the answer says there is no such entry.

---

### User Story 2 - An assistant's search comes back (Priority: P1)

The assistant searches the world's lore for "Hesk". It gets a page of light
hits, each with the entry's id, slug, title, kind, a short excerpt around
the match, whether it is hidden and when it was last changed, plus a cursor
for the next page. A page of twenty fits easily under the default size cap.
For the two hits it cares about it reads the bodies by id (story 1).

**Why this priority**: Search is how an assistant finds what to work on.
Today it returns nothing usable on any world big enough to need searching,
which is what pushed an assistant into the database.

**Independent Test**: In a world with at least 25 entries that mention a
word, each with a long body, search as an assistant with the default size
cap: the first page comes back with hits and a cursor, the next page comes
back with the rest, and no hit carries a body.

**Acceptance Scenarios**:

1. **Given** a world whose matching entries each have a body of 10 KB or
   more, **When** the assistant searches with the default size cap, **Then**
   it gets a non-empty page of hits and nothing is skipped for size.
2. **Given** more matches than fit on one page, **When** the assistant asks
   for the next page with the cursor, **Then** it gets the following hits,
   none repeated and none missed, most recently changed first, as search
   orders them today.
3. **Given** a player's connection, **When** it searches, **Then** hidden
   entries the player may not see are not among the hits and are not
   counted, and an excerpt never shows text from a secret the player may
   not see.
4. **Given** a match only in the title, **When** the assistant searches,
   **Then** the excerpt is the opening of the body, as search does today.
5. **Given** the web app's own search, **When** this story ships, **Then**
   it works as before.

---

### User Story 3 - An assistant changes a few words without resending the entry (Priority: P2)

The assistant has read the Tower Quarter (story 1) and wants to change
"three bridges" to "four bridges" and add a sentence after a heading. It
sends the entry's id, the revision it read, and two replacements: each an
exact piece of the current text and what should stand in its place. The
entry is saved once, as one new revision, with everything else untouched.
Links in the changed text become links, and auto-linking (spec 113) runs as
on any save.

**Why this priority**: It removes the read-everything, resend-everything
round trip, and with it the risk of losing the end of a long entry. It comes
after stories 1 and 2 because an assistant can still edit, at a cost,
without it.

**Independent Test**: Edit a 20 KB entry with one replacement as an
assistant; the entry gains one revision, differs from the old body only in
the replaced text, and the call carried well under 1 KB of entry text.
Repeat with a stale base revision, a missing `old_text` and an ambiguous
`old_text`; each is refused and the entry is unchanged.

**Acceptance Scenarios**:

1. **Given** an entry at revision R, **When** the assistant sends base
   revision R and replacements whose `old_text` each occurs exactly once,
   **Then** they are applied in the order given and saved as one revision,
   and the answer names the new revision.
2. **Given** an entry whose current revision is no longer R, **When** the
   assistant sends base revision R, **Then** the edit is refused as a
   conflict, says the current revision, and nothing is saved.
3. **Given** a replacement whose `old_text` does not occur, or occurs more
   than once, **When** the assistant sends it, **Then** the whole edit is
   refused, the refusal names which replacement and why, and nothing is
   saved, including the replacements that would have applied.
4. **Given** an entry with a secret the person may not see, **When** the
   assistant edits it, **Then** `old_text` is matched against the text the
   person sees, can never match inside that secret, and the secret is kept
   exactly as it was.
5. **Given** a replacement that adds `[[Mother Hesk]]` or a `:::secret`
   block, **When** it is saved, **Then** the link and the secret behave
   exactly as if the whole body had been saved through the ordinary update.
6. **Given** a paused world, or a person who may not edit the entry, or a
   connection without `lore:write`, **When** the assistant edits, **Then**
   it is refused as the ordinary update would be.
7. **Given** a successful edit, **When** the entry is viewed in the app,
   **Then** it shows as AI-assisted and the revision is attributed as any
   assistant write is.

---

### Edge Cases

- **Empty `old_text`**: refused; it would match everywhere.
- **`old_text` equal to `new_text`**: allowed as a no-op replacement; if
  every replacement is a no-op, nothing is saved and the answer says so.
- **Later replacement matches text an earlier one inserted**: replacements
  apply in order, each to the result of the one before, so this is allowed;
  the uniqueness check is made at the moment each one applies.
- **Overlapping replacements**: follow from the rule above; the second
  sees the text after the first.
- **No replacements sent**: refused.
- **Whitespace and line endings**: matching is exact, character for
  character. Line endings are compared as the entry stores them.
- **An edit that leaves the body empty**: allowed, as the ordinary update
  allows it.
- **Reading by id an entry the person can see only part of** (a player
  with a secret hidden from them): the body is the one they see; nothing
  in the answer reveals that something was left out.
- **Search with an empty query**: an empty page, as search answers it today.
- **A cursor from an older search** after entries changed: the next page is
  still valid (no repeats, no errors); entries changed meanwhile may move.
- **A body larger than the size cap** on a read by id: the body is dropped
  whole (never cut mid-text) and the standard footer says a field was
  skipped, as for any tool. Whether the read also offers a way to read a
  long body in parts is [NEEDS CLARIFICATION: no parts (raise `max_bytes`),
  an optional range of the body, or the body paged with a cursor?]
- **Rate limits**: the new tools draw on the ordinary allowance of 60 calls
  a minute (spec 107 FR-032), not the import allowance of spec 113 FR-040.

## Requirements _(mandatory)_

### Functional Requirements

**Reading an entry by id (US1)**

- **FR-001**: There MUST be a read, offered to assistants, that takes a lore
  entry id and returns that entry: id, world id, slug, title, Markdown body,
  kind, parent id, aliases, tags, hidden flag, current revision id, updated
  time and imagery (cover and lead image references). It MUST NOT return
  rendered HTML.
- **FR-002**: The body MUST be the one the caller sees in the app: secrets
  the caller may not see are left out, exactly as the existing reads leave
  them out (spec 108 FR-028).
- **FR-003**: An entry the caller may not read (hidden from them, in a world
  the connection was not granted, deleted, or never existing) MUST be
  answered identically: no entry. The answer MUST NOT reveal which case it
  was.
- **FR-004**: The read MUST require the `world:read` scope and the person's
  own access to the world, as every assistant read does.

**Light search (US2)**

- **FR-010**: Assistants MUST have a lore search whose hits carry only: id,
  slug, title, kind, a plain-text excerpt around the first match (the
  opening of the body when only the title matched), hidden flag and updated
  time. Hits MUST NOT carry the body or rendered HTML.
- **FR-011**: The search MUST be paged with the cursor convention the other
  paged tools use (`first`, `after`, `nextCursor`), with a default page of
  20 and a maximum of 50 (light hits are well under 1 KB each).
- **FR-012**: The search MUST match and order entries as the existing lore
  search does (title or body, case ignored, most recently changed first),
  and see only what the caller may see: hidden and moderation-disabled
  entries the caller may not read are neither returned nor counted, an
  entry found only by words inside a secret the caller may not see is no
  hit, and excerpts never draw on such secrets. Paging MUST reach every
  match, not only the first 50 the existing search stops at.
- **FR-013**: The web app's existing search MUST keep working unchanged.
- **FR-014**: How the light search relates to the existing `searchLore` tool
  is [NEEDS CLARIFICATION: a new light tool beside `searchLore` (and
  `searchLore` no longer offered to assistants), or `searchLore` itself made
  light and paged for every caller, web app included?]

**Edit in place (US3)**

- **FR-020**: Assistants MUST have an edit that takes a lore entry id, a
  base revision id (required) and a list of one or more replacements, each
  an exact `old_text` and a `new_text`.
- **FR-021**: Replacements MUST be applied in the order given, each to the
  text produced by the one before. Each `old_text` MUST be non-empty and
  occur exactly once in that text when it is applied.
- **FR-022**: The edit MUST be all or nothing. If the base revision is not
  the entry's current revision, the edit MUST be refused as a conflict that
  names the current revision. If any `old_text` is missing or occurs more
  than once, the edit MUST be refused, naming the replacement (by position)
  and the reason. A refused edit saves nothing.
- **FR-023**: `old_text` MUST be matched against the body as the caller sees
  it. Secrets the caller may not see MUST be kept exactly as they were, as
  the ordinary save keeps them (spec 108 R2).
- **FR-024**: A successful edit MUST be saved as exactly one revision and go
  through the same save as the ordinary update: secret keys, link
  resolution, backlinks, auto-linking (spec 113), the world event, and the
  AI-assisted mark and provenance of an assistant write (spec 107).
- **FR-025**: The edit MUST require the `lore:write` scope and the same
  permission to edit the entry as the ordinary update, and MUST be refused
  in a paused world as the ordinary update is.
- **FR-026**: The answer MUST be light: the entry's id, the new current
  revision id, updated time, and how many replacements were applied. It
  MUST NOT echo the body or rendered HTML.
- **FR-027**: An edit whose replacements change nothing MUST NOT create a
  revision, and MUST say so.

**Every new tool**

- **FR-030**: Every new capability MUST be a GraphQL field first, offered to
  assistants through the existing tool generation, with a description
  written for an assistant: what it returns, which ids it takes and where
  they come from, and (for the edit) how to recover from each refusal.
- **FR-031**: Every new root field MUST be classified in the assistant tool
  surface tables, and every new mutation in the play-pause surface tables,
  so the existing "every root field is classified once" checks keep
  passing.
- **FR-032**: The descriptions of `loreEntry` and `searchLore` MUST point
  assistants to the new read and search.
- **FR-033**: The new tools MUST draw on the ordinary per-connection rate
  limit; spec 113's import allowance is unchanged and does not include them.
- **FR-034**: Players MUST see only what they may see through every new
  tool; the existing player-leak checks for assistant tools MUST cover them.

**Audit candidates (US4 scope)**

- **FR-040**: The audit of the lore and assistant tools found the items
  below. Which of them this feature takes on is [NEEDS CLARIFICATION: none
  (stories 1-3 only), the light list and the lighter write answers (C1 and
  C2), or all of C1-C5?]
  - **C1. Light lore index**: `worldLoreEntries` returns every entry in the
    world, unpaged, each with body and rendered HTML. A paged, light list
    (same fields as a search hit, without the excerpt) would let an
    assistant walk a world's lore.
  - **C2. Light answers from lore writes**: `createLoreEntry`,
    `updateLoreEntry`, `moveLoreEntry`, `setLoreEntryKind`,
    `setLoreEntryDate`, `setLoreMapPin`, `setLoreEntryImagery`,
    `linkLoreMention`, `undoLoreAutoLink` and `restoreLoreRevision` each
    echo the whole entry with rendered HTML, so a write on a long entry can
    be cut or skipped in its own answer.
  - **C3. Entries nested in other answers**: `loreEntryRelationships`
    (`other`), `loreUnlinkedMentions` (`sourceEntry`), `loreUpkeep`
    (`orphans`, `staleDrafts`) and `loreImportSource` carry a full entry per
    item. A rule that a nested entry comes back light would fix them all
    at once.
  - **C4. Revisions**: `loreEntryRevisions` returns every revision's
    Markdown and rendered HTML; a light list (id, author, time, restored
    from) plus a read of one revision by id would replace it.
  - **C5. The graph's nodes**: `worldLoreGraph` nodes carry only their
    kind, because the entry sits two levels down and is dropped, so an
    assistant cannot tell which node is which.
- **FR-041**: Out of scope whatever the answer above: the non-lore lists
  (`worldActors`, `worldItems`, `worldAbilities`, `worldSessionRecaps`),
  which are unpaged but not the pattern reported; and any change to the
  size cap or its default.

### Key Entities

- **Lore entry (as a reader sees it)**: an entry's body without the secrets
  this reader may not see, with its title, slug, kind, parent, aliases,
  tags, hidden flag, imagery and current revision.
- **Light search hit**: an entry's id, slug, title, kind, hidden flag,
  updated time and an excerpt; never its body.
- **Replacement**: an exact piece of text in an entry's body and the text to
  put in its place.
- **Base revision**: the revision an edit was written against; the edit
  applies only while it is still current.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: The lore enrichment that needed direct database access can be
  done end to end through the assistant tools alone: find entries, read
  them, follow their relationships and mentions, and edit them.
- **SC-002**: A search of a world whose 25 matching entries each have a
  10 KB body returns a full first page under the default size cap, with
  nothing skipped for size.
- **SC-003**: A one-word change to a 20 KB entry sends less than 1 KB of
  entry text and creates exactly one revision that differs from the old
  body only in that word.
- **SC-004**: Every refused edit (stale base, missing text, ambiguous text,
  no permission, paused world) leaves the entry and its revision history
  exactly as they were.
- **SC-005**: Through any new tool, a player's connection learns nothing a
  player cannot see in the app: no hidden entry, no secret, not even that
  one exists.
- **SC-006**: Every new field is classified in the assistant and play-pause
  surface tables; the classification checks pass with no exception added.

## Assumptions

- The edit replaces body text only; titles, kinds, tags, aliases, parents
  and imagery keep their own tools.
- Matching is on the Markdown source, not on rendered text.
- The base revision is required: an edit without one is refused rather than
  applied to whatever is current.
- The 40 000-byte default size cap and its footer stay as they are.
- A read by id returns Markdown only; an assistant has no use for rendered
  HTML.
- Page size defaults (20, maximum 50) follow the other paged assistant tools.
- Search ranking and matching are reused from the existing lore search; this
  feature does not change what matches.
- Assistant writes keep the provenance, AI-assisted marking and audit of
  spec 107; this feature adds no new kind of write.
