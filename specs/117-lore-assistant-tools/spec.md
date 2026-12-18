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

The owner again, the same day: "any additional tools that could make it more
robust add it to 117 as we go". Six more gaps, each one hit while an
assistant worked a world over the tools: it could not look at a generated
picture before accepting it (so it copied the files out of the image
worker's container), it kept hand-written ledgers of which entries still
lacked art, it spent its rate limit fetching entries one at a time, it could
not see what an edit would do before saving it, it could not see what
changed between two revisions, and it had to read whole hub pages to get at
one section.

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

Pictures had a gap of their own. Spec 112 lets an assistant ask the local AI
suite for a picture and accept or discard the result, but the candidate's
address only opens in a signed-in browser. An assistant asked to check a
picture for stray text or wrong anatomy before accepting it had no way to
see it.

So the assistant reached around the tools. This feature closes those gaps
in nine stories, each shippable alone, and lists what the audit found as
candidate scope:

| Priority | Story                                                               |
| -------- | ------------------------------------------------------------------- |
| P1       | 1. Read an entry by id, as the person may see it.                   |
| P1       | 2. Search that comes back: light, paged hits; bodies fetched by id. |
| P1       | 3. Edit in place: exact text replacements against a base revision.  |
| P1       | 4. Look at a generated picture before accepting it.                 |
| P1       | 5. Find what is missing: a light, filtered index of a world's lore. |
| P2       | 6. Read several entries at once, light.                             |
| P2       | 7. Try an edit without saving it.                                   |
| P3       | 8. See what changed between two revisions.                          |
| P3       | 9. Read one section of an entry.                                    |

Every tool here is a GraphQL field first, exposed to assistants the way
every other tool is. Lore reads need `world:read`; lore edits need
`lore:write`; the picture link needs `images:generate`, as the other image
generation tools do. Nothing here lets an assistant see more than the person
it acts for, and nothing here deletes, runs the table or changes a paused
world.

## Clarifications

### Session 2026-12-17

The owner answered all five on 2026-12-17, each time choosing the
recommended option.

- Q: Should the light search be a new tool beside `searchLore`, or should
  `searchLore` itself become light and paged? → A: A new light, paged tool;
  `searchLore` is no longer offered to assistants, and the web app is
  untouched.
- Q: Which of the remaining audit candidates does this feature take on? →
  A: C2 and C3: light answers from lore writes, and light entries nested in
  other answers. C4 and C5 are left for later.
- Q: Should the picture link come from a new tool that mints it on request,
  or appear on every answer about the job, and should it also cover a
  smaller preview? → A: A new tool that mints a link to the full picture on
  request: one fetch, 10 minutes, the requester only. No preview.
- Q: In what form should a dry run and a revision comparison show what
  changed? → A: A unified line diff of the Markdown.
- Q: Should a section read include the sub-sections under its heading? →
  A: Yes: a section runs to the next heading of the same or a higher level.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An assistant reads an entry from its id (Priority: P1)

A Game Master asks an assistant to tidy the lore about the Humming Order.
The assistant's relationship tool says the Order rules the Tower Quarter and
gives the Tower Quarter's id. The assistant reads the Tower Quarter by that
id: its Markdown, title, kind, parent, aliases, tags, whether it is hidden,
its current revision and its imagery. It never needs the slug, and never
needs the database.

**Why this priority**: Every other lore tool hands out ids, so without this
read the rest of the toolset dead-ends. Stories 2, 3, 5 and 6 all assume a
body can be fetched by id.

**Independent Test**: As a Game Master's assistant connection, take an id
from any lore tool's answer (a search hit, a relationship, an unlinked
mention), read the entry by that id, and get the entry. As a player's
connection, read a hidden entry's id and an entry with a secret, and see
exactly what that player sees in the app.

**Acceptance Scenarios**:

1. **Given** an entry the person may read, **When** the assistant reads it
   by id, **Then** the answer holds its Markdown, title, slug, kind, parent,
   aliases, tags, hidden flag, current revision id, imagery, infobox field
   values, dates and map pin, and no rendered HTML.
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

### User Story 3 - An assistant changes a few words without resending the entry (Priority: P1)

The assistant has read the Tower Quarter (story 1) and wants to change
"three bridges" to "four bridges" and add a sentence after a heading. It
sends the entry's id, the revision it read, and two replacements: each an
exact piece of the current text and what should stand in its place. The
entry is saved once, as one new revision, with everything else untouched.
Links in the changed text become links, and auto-linking (spec 113) runs as
on any save.

**Why this priority**: It removes the read-everything, resend-everything
round trip, and with it the risk of losing the end of a long entry.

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

### User Story 4 - An assistant looks at a generated picture before accepting it (Priority: P1)

A Game Master asks an assistant for a cover picture for the Tower Quarter.
The local AI suite finishes the picture and the job says a candidate is
waiting. The assistant asks for a link to the candidate and gets a short-
lived address it can fetch like any other file, with no browser session.
It looks at the picture, sees lettering in the sky, discards it and asks for
another. The next one is clean, and it accepts it.

**Why this priority**: An assistant that accepts pictures it cannot see puts
garbled text and wrong anatomy on a world's lore, and the only workaround
was reaching into the image worker's container.

**Independent Test**: As the connection that asked for a picture, once the
job has a candidate, get a link and fetch it without any cookie or token:
the picture's bytes come back. Fetch the same link again: refused. Get a
link as another person's connection, or after the candidate was accepted,
discarded or expired: refused.

**Acceptance Scenarios**:

1. **Given** a job with a candidate waiting, **When** the person who asked
   for it requests a link, **Then** they get an address that returns the
   picture with no other credential, good for a short time (10 minutes, as
   an upload link is) and for one fetch.
2. **Given** a link already fetched once, **When** it is fetched again,
   **Then** it is refused, and a new link can be requested while the
   candidate is still waiting.
3. **Given** any person other than the one who asked for the picture,
   including the world's Game Master and a site administrator, **When**
   they request a link, **Then** it is refused as if the job did not exist.
4. **Given** a candidate that has been accepted, discarded or has expired,
   or a job that has no candidate yet, **When** a link is requested or an
   unfetched link is used, **Then** it is refused.
5. **Given** a link, **When** traces and logs are written, **Then** the
   secret part of the address never appears in them.

---

### User Story 5 - An assistant finds what is missing (Priority: P1)

An assistant doing a round of art for a world asks for the entries with no
cover, then for the entries of kind "Location" under the Tower Quarter
whose lead picture has no caption. Each answer is a light, paged list it can
work through, with no ledger of its own.

**Why this priority**: Art rounds needed hand-kept ledgers, and the only
alternative was reading every entry in full. This list is also the light
lore index the audit asked for (it supersedes audit candidate C1).

**Independent Test**: In a world with entries in each imagery state (no
cover, no lead, a lead with no caption, fully pictured), filter by each
state, by kind and by parent, and page through: each answer lists exactly
the matching entries the person may see, light.

**Acceptance Scenarios**:

1. **Given** a world's lore, **When** the assistant lists entries with no
   cover, no lead picture, or a lead picture with no caption, **Then** it
   gets exactly the entries in that state, paged.
2. **Given** the list, **When** it filters by kind, by parent (direct
   children only), or both, together with an imagery state or with none,
   **Then** the filters combine.
3. **Given** no filter at all, **When** the assistant lists, **Then** it
   gets every entry it may see, paged: a light index of the world's lore.
4. **Given** a player's connection, **When** it lists, **Then** hidden
   entries the player may not see are neither listed nor counted.
5. **Given** any item, **Then** it carries the entry's id, slug, title,
   kind, parent id, hidden flag, updated time and imagery state, and never
   its body.

---

### User Story 6 - An assistant reads several entries at once (Priority: P2)

The assistant has thirty ids from a relationship list and wants to know
which are places and which already have pictures. It asks for all thirty in
one call and gets each entry's title, slug, kind, hidden flag, current
revision, imagery and alias count.

**Why this priority**: One read per id spends the rate limit (60 calls a
minute) on bookkeeping. Without it the work still gets done, slower.

**Independent Test**: Read 50 ids in one call, some of them hidden from the
caller, deleted or from another world: the answer has one item per readable
id, and the rest are reported as not found without saying why.

**Acceptance Scenarios**:

1. **Given** up to 50 entry ids, **When** the assistant reads them at once,
   **Then** it gets, in the order asked, each readable entry's id, title,
   slug, kind, hidden flag, current revision id, imagery and alias count,
   and no body.
2. **Given** ids the person may not read (hidden from them, in another
   world, deleted, never existing), **When** they are among those asked,
   **Then** they are listed as not found, all alike.
3. **Given** more than 50 ids, **When** the assistant asks, **Then** the
   call is refused and says the limit.
4. **Given** the same id twice, **When** the assistant asks, **Then** it is
   answered once.

---

### User Story 7 - An assistant tries an edit before saving it (Priority: P2)

Before changing a long entry, the assistant sends its replacements as a dry
run. It gets back the change as it would be saved, with links resolved and
any replacement that would fail named, and nothing is saved. It adjusts one
replacement and sends the edit for real.

**Why this priority**: It catches a wrong replacement before it lands in the
history. Story 3's refusals already keep a bad edit out, so this is a
convenience on top.

**Independent Test**: Send a dry run of an edit that would succeed and of
one that would be refused; the first returns the change and the second
returns the same refusal a real edit would, and in both cases the entry and
its history are unchanged.

**Acceptance Scenarios**:

1. **Given** an edit that would succeed, **When** it is sent as a dry run,
   **Then** the answer shows what would change, which links in the changed
   text would resolve to which entries and which would be broken, and no
   revision is created, no event is sent and nothing is marked AI-assisted.
2. **Given** an edit that would be refused (stale base, missing or
   ambiguous text, no permission, paused world), **When** it is sent as a
   dry run, **Then** it is refused exactly as the real edit would be.
3. **Given** an entry with a secret the person may not see, **When** a dry
   run is sent, **Then** the change it shows never includes that secret.

---

### User Story 8 - An assistant sees what changed in a revision (Priority: P3)

Before overwriting a paragraph, the assistant checks the entry's history and
asks what changed between the revision it last read and the current one. It
sees that someone else rewrote the paragraph an hour ago, and leaves it.

**Why this priority**: It lets an assistant check its own work and respect
other people's, but stories 3 and 7 already stop it from overwriting a
revision it has not seen.

**Independent Test**: Make three revisions of an entry; compare the first
with the third, and the second with the current text: each comparison shows
exactly the changes between them.

**Acceptance Scenarios**:

1. **Given** two revisions of the same entry, **When** the assistant
   compares them, **Then** it sees what changed from the first to the
   second.
2. **Given** one revision, **When** the assistant compares it with the
   current text, **Then** it sees what changed since that revision.
3. **Given** revisions of two different entries, **When** compared, **Then**
   the comparison is refused.
4. **Given** a player's connection, **When** it compares revisions, **Then**
   neither side includes secrets the player may not see, and a revision of
   an entry the player may not read is not found.

---

### User Story 9 - An assistant reads one section of an entry (Priority: P3)

A hub page about the city runs to 60 KB. The assistant needs only its
"Districts" section. It asks for that section by heading and gets just that
part of the Markdown, with the revision it came from.

**Why this priority**: Long hub pages are rare but expensive; the read by id
already returns them whole if the size cap is raised.

**Independent Test**: In an entry with several headings, some nested and two
sharing a title, read a section by heading text and by anchor: each returns
exactly that section; the shared title is refused as ambiguous unless asked
by anchor.

**Acceptance Scenarios**:

1. **Given** an entry with a heading "Districts", **When** the assistant
   reads that section by its text or by its anchor (`h-districts`), **Then**
   it gets the Markdown from that heading to the end of the section, and
   the entry's current revision id.
2. **Given** no heading by that text or anchor, **When** asked, **Then** the
   answer lists the entry's headings so the assistant can choose.
3. **Given** two headings with the same text, **When** asked by text,
   **Then** it is refused as ambiguous and the answer lists the anchors.
4. **Given** a heading inside a secret the person may not see, **When**
   asked, **Then** it is not found and not listed.

---

### Edge Cases

- **Empty `old_text`**: refused; it would match everywhere.
- **`old_text` equal to `new_text`**: allowed as a no-op replacement; if
  every replacement is a no-op, nothing is saved and the answer says so.
- **Later replacement matches text an earlier one inserted**: replacements
  apply in order, each to the result of the one before, so this is allowed;
  the uniqueness check is made at the moment each one applies.
- **No replacements sent**: refused.
- **Whitespace and line endings**: matching is exact, character for
  character, against the stored Markdown.
- **An edit that leaves the body empty**: allowed, as the ordinary update
  allows it.
- **Reading by id an entry the person can see only part of** (a player
  with a secret hidden from them): the body is the one they see; nothing
  in the answer reveals that something was left out.
- **Search with an empty query**: an empty page, as search answers it today.
- **A cursor from an older search or list** after entries changed: the next
  page is still valid (no repeats, no errors); entries changed meanwhile
  may move.
- **A body larger than the size cap** on a read by id: the body is dropped
  whole (never cut mid-text) and the standard footer says a field was
  skipped, as for any tool; the description points to story 9's section
  read and to raising `max_bytes`.
- **A picture link fetched while the candidate is being accepted**: either
  the fetch returns the picture or it is refused; it never returns a
  partial file.
- **A picture job whose requester's connection was revoked**: links already
  issued stop working.
- **A heading in a code block**: not a heading. A heading inside a block
  fence the caller sees (a letter, a secret they may see) is one.
- **Rate limits**: the new tools draw on the ordinary allowance of 60 calls
  a minute (spec 107 FR-032), not the import allowance of spec 113 FR-040.
  Fetching a picture link is not a tool call and does not draw on it.

## Requirements _(mandatory)_

### Functional Requirements

**Reading an entry by id (US1)**

- **FR-001**: There MUST be a read, offered to assistants, that takes a lore
  entry id and returns that entry: id, world id, slug, title, Markdown body,
  kind, parent id, aliases, tags, hidden flag, current revision id, updated
  time, imagery (cover and lead image references, lead caption), infobox
  field values, dates and map pin. It MUST NOT return rendered HTML.
- **FR-002**: The body MUST be the one the caller sees in the app: secrets
  the caller may not see are left out, exactly as the existing reads leave
  them out (spec 108 FR-028).
- **FR-003**: An entry the caller may not read (hidden from them,
  moderation-disabled, in a world the connection was not granted, deleted,
  or never existing) MUST be answered identically: no entry. The answer
  MUST NOT reveal which case it was. Every lore read in this feature
  follows this rule.
- **FR-004**: Lore reads in this feature MUST require the `world:read`
  scope and the person's own access to the world, as every assistant read
  does.

**Light search (US2)**

- **FR-010**: Assistants MUST have a lore search whose hits carry only: id,
  slug, title, kind, a plain-text excerpt around the first match (the
  opening of the body when only the title matched), hidden flag and updated
  time. Hits MUST NOT carry the body or rendered HTML.
- **FR-011**: The search MUST be paged with the cursor convention the other
  paged tools use (`first`, `after`, `nextCursor`), with a default page of
  20 and a maximum of 50 (light hits are well under 1 KB each). The same
  paging applies to every list in this feature.
- **FR-012**: The search MUST match and order entries as the existing lore
  search does (title or body, case ignored, most recently changed first),
  and see only what the caller may see: hidden and moderation-disabled
  entries the caller may not read are neither returned nor counted, an
  entry found only by words inside a secret the caller may not see is no
  hit, and excerpts never draw on such secrets. Paging MUST reach every
  match, not only the first 50 the existing search stops at.
- **FR-013**: The web app's existing search MUST keep working unchanged.
- **FR-014**: The light search MUST be a new tool beside `searchLore`.
  `searchLore` MUST no longer be offered to assistants (it is listed as not
  exposed, with the reason that the light search replaces it), and it MUST
  keep serving the web app unchanged.

**Edit in place (US3)**

- **FR-020**: Assistants MUST have an edit that takes a lore entry id, a
  base revision id (required) and a list of one or more replacements, each
  an exact `old_text` and a `new_text`.
- **FR-021**: Replacements MUST be applied in the order given, each to the
  text produced by the one before. Each `old_text` MUST be non-empty and
  occur exactly once in that text when it is applied. There is no
  replace-all.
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
  they come from, and how to recover from each refusal.
- **FR-031**: Every new root field MUST be classified in the assistant tool
  surface tables, and every new mutation in the play-pause surface tables,
  so the existing "every root field is classified once" checks keep
  passing.
- **FR-032**: The descriptions of `loreEntry`, `searchLore`,
  `worldLoreEntries`, `updateLoreEntry`, `loreEntryRevisions` and
  `imageGenerationJob` MUST point assistants to the new tools that replace
  or complete them.
- **FR-033**: The new tools MUST draw on the ordinary per-connection rate
  limit; spec 113's import allowance is unchanged and does not include them.
- **FR-034**: Players MUST see only what they may see through every new
  tool; the existing player-leak checks for assistant tools MUST cover them.

**Audit candidates**

- **FR-040**: The audit of the lore and assistant tools found the items
  below. C1 is taken on by story 5; C2 and C3 are taken on by FR-042 and
  FR-043; C4 and C5 are left for later.
  - **C1. Light lore index**: `worldLoreEntries` returns every entry in the
    world, unpaged, each with body and rendered HTML. Covered by story 5.
  - **C2. Light answers from lore writes**: `createLoreEntry`,
    `updateLoreEntry`, `moveLoreEntry`, `setLoreEntryKind`,
    `setLoreEntryDate`, `setLoreMapPin`, `setLoreEntryImagery`,
    `linkLoreMention`, `undoLoreAutoLink` and `restoreLoreRevision` each
    echo the whole entry with rendered HTML, so a write on a long entry can
    be cut or skipped in its own answer.
  - **C3. Entries nested in other answers**: `loreEntryRelationships`
    (`other`), `loreUnlinkedMentions` (`sourceEntry`), `loreUpkeep`
    (`orphans`, `staleDrafts`), `importLorePage` (`entry`) and the
    backlinks under `loreEntry` carry a full entry per item. A rule that a
    nested entry comes back light would fix them all at once.
    (`loreImportSource` was listed here first, but it answers with the one
    entry it is asked about, as `loreEntry` does, so it keeps its body.)
  - **C4. Revisions**: `loreEntryRevisions` returns every revision's
    Markdown and rendered HTML. A light list (id, author, time, restored
    from) would go with story 8's comparison.
  - **C5. The graph's nodes**: `worldLoreGraph` nodes carry only their
    kind, because the entry sits two levels down and is dropped, so an
    assistant cannot tell which node is which.
- **FR-041**: Out of scope: C4, C5, the non-lore lists
  (`worldActors`, `worldItems`, `worldAbilities`, `worldSessionRecaps`),
  which are unpaged but not the pattern reported; and any change to the
  size cap or its default.
- **FR-042** (C2): Every lore write listed under C2 MUST answer an
  assistant with a light entry: every field of the entry but its body and
  rendered HTML (so its id and current revision id among them). The web app's
  answers from the same writes MUST NOT change.
- **FR-043** (C3): An entry nested inside another tool's answer
  (`loreEntryRelationships`, `loreUnlinkedMentions`, `loreUpkeep`,
  `importLorePage`, an entry's backlinks) MUST come back to an assistant as a light entry, with
  the id the assistant needs to read it in full (story 1). The web app's
  answers MUST NOT change.

**Picture preview link (US4)**

- **FR-050**: The person who asked for a generated picture MUST be able to
  get, through an assistant tool, a link to its candidate that can be
  fetched with no other credential. The link MUST be good for 10 minutes
  and for one successful fetch, and its secret MUST be stored only as a
  hash and never written to traces or logs, as upload links are (spec 110).
- **FR-051**: The link MUST come from a new tool that takes the job's id
  and mints one link per call, to the full picture. The job's own answers
  MUST NOT carry such a link, and there is no smaller preview.
- **FR-052**: A link MUST be refused, and none issued, unless the job has a
  candidate that is still waiting (not accepted, discarded or expired) and
  the caller is the person who asked for it. Anyone else, the Game Master
  and site administrators included, MUST be answered as if the job did not
  exist.
- **FR-053**: Requesting a link MUST require the `images:generate` scope,
  as the other image generation tools do.
- **FR-054**: A fetched link MUST return the picture's bytes with its image
  content type and nothing else. Accepting, discarding or the candidate
  expiring MUST end every link to it.
- **FR-055**: The web app's own candidate address MUST keep working for a
  signed-in requester as it does today.

**Light, filtered lore index (US5)**

- **FR-060**: Assistants MUST have a paged, light list of a world's lore
  entries, filterable by imagery state (no cover, no lead picture, a lead
  picture with no caption), by kind and by parent (direct children), in any
  combination, or not filtered at all.
- **FR-061**: Each item MUST carry the entry's id, slug, title, kind, parent
  id, hidden flag, updated time and imagery state (cover set, lead set,
  lead caption set), and never its body.
- **FR-062**: The list MUST be ordered by title, case ignored, then id, so
  that paging is stable.

**Reading several entries (US6)**

- **FR-070**: Assistants MUST be able to read up to 50 entries by id in one
  call, getting for each its id, title, slug, kind, hidden flag, current
  revision id, imagery and alias count, and no body. More than 50 ids MUST
  be refused.
- **FR-071**: Ids that cannot be read MUST be returned as a list of not
  found ids, indistinguishable by cause (FR-003). Repeated ids are answered
  once; readable entries come back in the order first asked.

**Dry run (US7)**

- **FR-072**: The edit of story 3 MUST take an optional dry-run switch. A
  dry run MUST go through every check of a real edit (scope, permission,
  pause, base revision, each replacement) and MUST NOT save a revision,
  send an event, write provenance or mark anything AI-assisted.
- **FR-073**: A dry run that would succeed MUST answer with what would
  change as a unified line diff of the Markdown as the caller sees it, and
  with each link the change adds (in the new text, not in the old),
  resolved to its entry (id and title) or reported as broken, as the reader
  would see it.
- **FR-074**: A dry run that would be refused MUST be refused exactly as the
  real edit would be.

**Revision comparison (US8)**

- **FR-080**: Assistants MUST be able to compare two revisions of the same
  entry, or one revision with the entry's current text, and see what
  changed, in the same form as a dry run (FR-073).
- **FR-081**: Revisions of different entries MUST be refused. Both sides of
  a comparison MUST leave out secrets the caller may not see, as they are
  left out of the current text (FR-002); a revision of an entry the caller
  may not read MUST be answered as not found (FR-003).

**Section read (US9)**

- **FR-090**: Assistants MUST be able to read one section of an entry, named
  by its heading text (exact, case ignored) or by its anchor (the `h-...`
  id the rendered page gives it), getting that section's Markdown, the
  heading, its anchor and the entry's current revision id.
- **FR-091**: A section MUST begin at its heading and end before the next
  heading of the same or a higher level, sub-sections included.
- **FR-092**: A heading that is not found MUST be answered with the entry's
  headings (text, level, anchor); a heading text that occurs more than once
  MUST be refused as ambiguous with the matching anchors. Headings inside
  code or in secrets the caller may not see MUST NOT count; headings in a
  block the caller sees count, as they get anchors on the rendered page.

### Key Entities

- **Lore entry (as a reader sees it)**: an entry's body without the secrets
  this reader may not see, with its title, slug, kind, parent, aliases,
  tags, hidden flag, imagery, infobox fields, dates, map pin and current
  revision.
- **Light lore item**: an entry's id, slug, title, kind, parent, hidden
  flag, updated time and imagery state; a search hit adds an excerpt, a
  batch read adds revision id and alias count; never a body.
- **Imagery state**: whether an entry has a cover, a lead picture, and a
  caption on its lead picture.
- **Replacement**: an exact piece of text in an entry's body and the text to
  put in its place.
- **Base revision**: the revision an edit was written against; the edit
  applies only while it is still current.
- **Change view**: what differs between two texts of one entry, as a dry run
  or a revision comparison shows it.
- **Section**: the part of an entry's body under one heading.
- **Picture preview link**: a one-fetch, ten-minute address to a waiting
  candidate picture, issued only to the person who asked for the picture.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: The lore enrichment and art round that needed direct database
  or container access can be done end to end through the assistant tools
  alone: find entries, find what lacks pictures, read entries, follow their
  relationships and mentions, look at and accept pictures, and edit.
- **SC-002**: A search of a world whose 25 matching entries each have a
  10 KB body returns a full first page under the default size cap, with
  nothing skipped for size.
- **SC-003**: A one-word change to a 20 KB entry sends less than 1 KB of
  entry text and creates exactly one revision that differs from the old
  body only in that word.
- **SC-004**: Every refused edit or dry run (stale base, missing text,
  ambiguous text, no permission, paused world) leaves the entry and its
  revision history exactly as they were; so does every dry run that would
  succeed.
- **SC-005**: Through any new tool, a player's connection learns nothing a
  player cannot see in the app: no hidden entry, no secret, not even that
  one exists.
- **SC-006**: Every new field is classified in the assistant and play-pause
  surface tables; the classification checks pass with no exception added.
- **SC-007**: An assistant can check a candidate picture with one tool call
  and one fetch, and no one but the person who asked for it can see it
  before it is accepted.
- **SC-008**: Reading 50 entries' metadata costs one call against the rate
  limit, not 50.

## Assumptions

- The edit replaces body text only; titles, kinds, tags, aliases, parents
  and imagery keep their own tools.
- Matching is on the Markdown source, not on rendered text.
- The base revision is required: an edit without one is refused rather than
  applied to whatever is current.
- The 40 000-byte default size cap and its footer stay as they are.
- Reads return Markdown only; an assistant has no use for rendered HTML.
- Page size defaults (20, maximum 50) and the batch limit (50 ids) are this
  feature's choices for light items; the size cap fits a full page easily.
- Search ranking and matching are reused from the existing lore search; this
  feature does not change what matches.
- Assistant writes keep the provenance, AI-assisted marking and audit of
  spec 107; this feature adds no new kind of write.
- The picture link reuses the one-time link pattern of upload links (spec
  110), turned around to serve a file; the candidate stays where spec 112
  stores it and keeps its 24-hour life.
- Heading anchors are the ones the rendered page already gives headings
  (`h-` and the heading's text, made unique within the entry).
- A section read and a revision comparison are reads: they are answered in
  a paused world. A dry run is refused in a paused world, as the edit is,
  so its answer always matches what a real edit would do.
