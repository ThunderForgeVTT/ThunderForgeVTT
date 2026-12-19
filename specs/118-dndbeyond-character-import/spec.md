# Feature Specification: D&D Beyond Character Import and Assistant Actor Management

**Feature Branch**: `118-dndbeyond-character-import`

**Created**: 2026-12-18

**Status**: Draft

**Input**: Project owner (2026-12-18): "i want to expand the mcp to actor /
character management and the ui the ability if not existing to import
character pdfs from dndbeyond i want to fix my actors i added place holders but
i want full imports of whats expected i also want a dndbeyond link importer if
i give you this https://www.dndbeyond.com/characters/987654321 and my
dndbeyond username in the connections panel the character pdf url becomes ->
www.dndbeyond.com/sheet-pdfs/example_player_987654321.pdf which is why you need the
dndbeyond username in connections for character imports. this character is
~Nothing~ which is the character sheet for Ex - Birdie which ex was the place
holder text i did. this should be a full spec since its multiple connection
points"

## Context

### What already exists, and is not respecified here

Spec 048 (*Bringing a Character In*) built the D&D Beyond PDF importer, and
everything below builds on it unchanged:

- a game-neutral PDF crate, and a 5e reader of D&D Beyond exports built on it;
- a **preview**: the sheet is read, mapped through the 5e game system's declared
  mapping, and shown field by field as read, uncertain or unread, with what it
  will overwrite, before anything is written;
- an **apply** that re-reads the file on the server, refuses if the plan is not
  the one reviewed, and lands completely or not at all;
- **versioned imports** with the file kept, a re-import that shows differences
  and leaves play state alone, and a Game Master's **rollback**;
- **character-added content** staged in a compendium named for the player, with
  adoption, decline and revisit by a Game Master or Trusted Player, withheld
  from play until adopted;
- the actor screen's "Bring a character in" entry, behind the runtime switch
  `feature.sheet_import`.

The import always lands on an **existing** actor, opened from that actor's own
screen. The browser reads the file and the server reads it again on apply.

### What is missing

1. **A link instead of a file.** A player who plays on D&D Beyond has to export
   the PDF, download it and upload it. D&D Beyond serves the same PDF at a
   predictable address, `https://www.dndbeyond.com/sheet-pdfs/<username>_<id>.pdf`,
   built from the character's id (in its link,
   `https://www.dndbeyond.com/characters/<id>`) and the D&D Beyond username
   of the account that holds it. ThunderForge does not know that username.
2. **Somewhere to keep the username.** The Connections page (spec 114) gathers
   what a person has connected to their account, and is built to take a new
   kind of connection as one more section.
3. **Filling a placeholder.** The owner made placeholder actors before the
   sheets were ready. The case in point: in the world *The Apprentices*, the
   actor labelled **"ex"** is claimed by the player **Birdie** and already has
   a portrait and a token; its D&D Beyond sheet is the character
   **"~Nothing~"**. Spec 048 can already import onto "ex", and its plan already
   proposes the sheet's name as the actor's label. What it does not do is let
   the person decide, per import, what happens to the placeholder's own name,
   pictures and description, or start from a link, or start from anywhere but
   that actor's screen.
4. **Assistants cannot manage characters.** Spec 107 exposes GraphQL as
   assistant (MCP) tools by tagging an operation with a scope. Actor tools
   today: list, search and read actors and their sheets, system data, declared
   values, conditions, abilities, inventory and images; create an actor;
   update an actor; update its system data; set it unique; attach and detach
   abilities; add and adjust inventory; request an image upload; remove an
   image. There is no assistant tool for importing a sheet, reading an
   actor's import history, showing or hiding an actor, locking its art,
   offering it for claim, assigning it to a player, or removing an inventory
   entry. Deleting an actor exists nowhere in the product, not even in the UI.

### What a D&D Beyond sheet carries, against what spec 048 imports

Measured against the 5e game system's declared mapping and the D&D Beyond reader on
2026-12-18. Most of a sheet already lands in a field of its own (identity,
classes and subclasses, abilities, saves, skills with expertise, armour,
weapon, tool and language proficiencies, armour class, defences, speeds,
senses, hit points, hit dice, death saves, coins, inspiration, spellcasting
classes, spell slots and pact slots, persona and backstory, spells with their
casting details, feats, class features, species traits, equipment with
weight, quantity, equipped and attunement, attacks). The gaps:

| # | On the sheet | Today | This spec |
|---|---|---|---|
| G1 | The character's portrait (and, where present, a faction symbol) | Not read | Offered as the actor's portrait, if the export carries it (FR-034). Needs confirmation that the export embeds the picture. |
| G2 | Appearance (the details page's free text) | Read, but unmapped: lands in the actor's notes | A field of its own on the 5e actor (FR-031). |
| G3 | The 2024 character sheet layout | The reader was built on the owner's seven exports; whether those cover the 2024 sheet D&D Beyond now produces is unrecorded | The "~Nothing~" sheet joins the reference corpus and reads to spec 048's SC-002 standard (FR-030). |
| G4 | Weapon masteries (2024 rules) | Not read | Read and held, if the export carries them (FR-032). Needs confirmation. |
| G5 | Equipment containers and the "other possessions" / treasure text | Not read as such | Read into the inventory or the notes, whichever the export allows (FR-033). Needs confirmation of what the export carries. |
| G6 | Actions page, saving throw modifiers, additional notes | Land in the notes under their labels | Unchanged, by decision: free text stays text. |
| G7 | Current conditions and exhaustion level | Not read | Out of scope: play state, owned by the table. |

## Clarifications

### Session 2026-12-18 (owner decisions)

1. **One feature flag.** The whole D&D Beyond import, meaning the username
   connection, the link importer and the assistant import tools, sits behind
   one runtime switch, `feature.dndbeyond_import`, listed in spec 115's admin
   Features section. FR-020.
2. **A background job.** Downloading and importing run as a server-side
   background job, never inside the request. The UI never fetches from
   D&D Beyond and never sees the fetch; it only reads the job's state as it
   moves: queued, downloading PDF, parsing, importing, then done (or failed
   with a reason, or cancelled). FR-040 to FR-046.
3. **Postgres jobs, not NATS.** A job is a row claimed with `SKIP LOCKED`,
   the same pattern as spec 112's image generation
   (`crates/thunderforge-server/src/image_generation/`, ADR-123). FR-041.
4. **Live state over the existing subscription.** A job's state changes reach
   the UI as events over the existing subscription (AGENTS.md's circular
   flow), so the UI updates without polling; polling is only a fallback.
   FR-044.
5. **The pilot is the owner's own data.** Once shipped: the owner's D&D Beyond
   username on Connections, then the character "~Nothing~"
   (`https://www.dndbeyond.com/characters/987654321`) imported into the
   existing placeholder actor "Ex" (the PC Birdie) in The Apprentices. User
   Story 2 and SC-008 cover exactly that.

**How decision 2 meets spec 048's review rule.** Spec 048 writes nothing until
the person accepts what they were shown (FR-020). The job therefore pauses
between parsing and importing: queued, downloading PDF, parsing, **ready for
review**, then, once the person accepts, importing and done. Declining or
leaving the review ends the job as cancelled. Nothing in decision 2 is
weakened; the pause is the review.

### Session 2026-12-18 (owner answers)

- Q: Who accepts an import an assistant started? → A: The assistant applies
  it itself, with the plan fingerprint, once the person has seen the review
  in the conversation. For an assistant's import, spec 048's "nothing written
  until the person accepts" becomes "nothing written until the person has
  seen the review". The import is just as reversible (rollback) and is
  recorded as AI-assisted. A player's assistant may apply only to that
  player's own claimed actor. FR-061.
- Q: May an assistant assign or reassign an actor to a player? → A: Yes, for
  Game Masters' assistants only, under `characters:write`. Players'
  assistants may not. FR-066.
- Q: Is actor deletion in this spec, and who may do it? → A: Yes. A Game
  Master deletes an actor in the UI after a confirmation. An assistant may
  delete under `content:delete`, but only actors no player holds or claims.
  FR-070.
- Q: Where does an actor remember which D&D Beyond character it is, and can
  it be brought up to date later? → A: Each actor holds its D&D Beyond
  character link as a plain field, filled in by a link import and settable
  or clearable by hand by a Game Master or the owning player. "Resync from
  D&D Beyond" runs the same background job as a re-import, through spec 048's
  re-import and rollback path, with an assistant tool under the Q1 and Q2
  rules and the same feature flag. FR-100 to FR-106.
- Q: What about a private character whose PDF needs a signed-in D&D Beyond
  session? → A: The person may save their D&D Beyond `CobaltSession` cookie
  on the D&D Beyond connection. It is optional, a full login session (said
  plainly in the UI, with how to remove it and that it expires), used only
  as a cookie on the job's fetch to the exact allowed host, never in a URL.
  It is stored with envelope encryption in the application (a per-secret
  data key under a key derived from the instance secret, bound to the user
  and the credential kind), in a table of its own under Postgres row-level
  security, write-only (only "set", when, and at most the last 4 characters
  ever come back), never logged, never an assistant tool, deleted with the
  connection or the account, and named but never included in the data
  export. An expired or refused session ends the job with "sign-in to D&D
  Beyond expired: update it on Connections" and no retry loop. FR-110 to
  FR-124.

### Session 2026-12-18 (owner direction: the Connections page)

- Q: The Connections page is "all sorta just slammed in there"; what should it
  be? → A: Redesigned inside this spec and shipped with it, "much more
  extensible": one registry of connection kinds, grouped by purpose
  (assistants, the AI worker, accounts at other services), each showing a
  clear status and one primary action, in the visual language of spec 115's
  admin pages. A kind declares its flag and is hidden while it is off
  (ADR-125 section 6). Credential handling is unchanged (ADR-125). → US9,
  FR-130 to FR-139, SC-012 to SC-014.

### Measured during planning (2026-12-18)

The owner's own export of "~Nothing~", fetched once by hand without signing
in: HTTP 200, `application/pdf`, 1,259,716 bytes, 6 pages, the 2024 layout
(its labels say SPECIES). It carries an Appearance field and an empty
CHARACTER IMAGE field: no portrait, no weapon masteries, no containers or
treasure text. So FR-032, FR-033 and FR-034 have nothing to read in today's
export and are not built; FR-024 therefore keeps the actor's pictures
untouched, always (research.md R2).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Bring a character in from its D&D Beyond link (Priority: P1)

A player who keeps their character on D&D Beyond opens their actor, chooses
to bring a character in, pastes the character's link, and sees the same
review spec 048 shows for an uploaded file. They accept it and their
character is complete.

**Why this priority**: The heart of the request. It removes the export,
download and upload, which is where people give up.

**Independent Test**: With a D&D Beyond username saved on Connections, paste
`https://www.dndbeyond.com/characters/987654321` on an actor's import screen.
Within a minute the review shows the sheet "~Nothing~" read field by field;
accepting writes it, and the import history shows it came from a link.

**Acceptance Scenarios**:

1. **Given** a person who may import onto an actor and has a D&D Beyond
   username saved, **When** they paste a character link (with or without a
   trailing name in it, with or without `www.`), **Then** an import job is
   queued, the screen shows it move live through queued, downloading PDF and
   parsing, and the review then shows what was read, exactly as for an
   uploaded file.
2. **Given** that review, **When** they accept, **Then** the job moves through
   importing to done, the import is applied from the same file that was
   reviewed, recorded as a version, and its record says it came from a D&D
   Beyond link and which character id.
3. **Given** that review, **When** they decline or leave, **Then** the job ends
   cancelled, nothing is written and the fetched file is discarded.
4. **Given** a person with no D&D Beyond username saved, **When** they open the
   link field, **Then** it says a username is needed and links to the
   Connections page section for it; uploading a file still works.
5. **Given** a direct sheet address
   (`https://www.dndbeyond.com/sheet-pdfs/<username>_<id>.pdf`), **When** it is
   pasted, **Then** it is accepted as it is, without needing a saved username.
6. **Given** any other address, **When** it is pasted, **Then** it is refused
   before anything is fetched or queued, saying which links are accepted.
7. **Given** a job in progress, **When** the person closes the page and comes
   back, **Then** the actor's import screen shows the job where it now is.
8. **Given** a job that fails (D&D Beyond refused, timed out, not a sheet),
   **Then** the screen shows it failed with the reason in plain words, and
   nothing was written.

---

### User Story 2 - Fill a placeholder actor from a sheet (Priority: P1)

The Game Master made "ex" as a placeholder for Birdie's character. They import
"~Nothing~" onto it and decide, in the review, what happens to the
placeholder's name, pictures and description. This is the owner's pilot
(Clarifications, decision 5): the owner saves their own D&D Beyond username
on Connections, pastes `https://www.dndbeyond.com/characters/987654321` on
"ex" in The Apprentices, and fills the placeholder with "~Nothing~".

**Why this priority**: It is the owner's immediate need ("i want to fix my
actors"), and without it an import onto a placeholder either keeps the
placeholder name silently or throws away art the table already uses.

**Independent Test**: On an actor labelled "ex", claimed by a player, with a
portrait, a token and a placeholder description, import the "~Nothing~" sheet
through a D&D Beyond link (against a stand-in in tests). The review offers the
name "~Nothing~" against "ex", the sheet's portrait (if it has one) against
the existing one, and the placeholder description; the person keeps the token,
takes the new name, and clears the description; the result is exactly that,
the claim is unchanged, and the staged content is under the claiming
player's name.

**Acceptance Scenarios**:

1. **Given** an import onto an existing actor, **When** the review is shown,
   **Then** the actor's name, its pictures and its description each appear as
   their own decision: keep what the actor has, take the sheet's, or (for the
   name) type another.
2. **Given** the default choices, **When** the person accepts without
   changing them, **Then** the name is the sheet's, pictures the actor already
   has are kept, and the description is kept.
3. **Given** an actor with no import yet, **When** it is imported onto, **Then**
   the review calls it a first import onto an existing actor and lists every
   current value that will be overwritten, as spec 048 already does.
4. **Given** the actor is claimed by a player (as "ex" is by Birdie), **When**
   the Game Master imports onto it, **Then** the claim, the actor's owner and
   its permissions are unchanged, and the character-added content is staged
   under the claiming player's name, not the Game Master's.
5. **Given** a placeholder actor, **When** the person rolls back the first
   import (Game Master), **Then** the actor returns to the placeholder,
   including its name, pictures and description as they were.

---

### User Story 3 - Keep a D&D Beyond username on Connections (Priority: P1)

A person opens Profile → Connections and finds a **D&D Beyond** section where
they save, change or remove their D&D Beyond username.

**Why this priority**: The link importer needs it, and it is the first piece of
personal data stored about another service, so it has to be visible,
removable and covered by export and deletion from the start.

**Independent Test**: Save a username, see it listed with when it was saved;
change it; remove it; export account data and find it; delete the account and
find it gone.

**Acceptance Scenarios**:

1. **Given** the link importer is switched on, **When** a signed-in person
   opens Connections, **Then** a D&D Beyond section explains in one sentence
   what the username is used for and lets them save one.
2. **Given** a username saved, **When** they change or remove it, **Then** the
   next link import uses the new one, or asks for one.
3. **Given** an entered value, **When** it is not a plausible D&D Beyond
   username (empty, too long, or with characters D&D Beyond does not allow),
   **Then** it is refused with the reason, and nothing is saved.
4. **Given** the account's data export, **When** it is produced, **Then** it
   includes the D&D Beyond username and when it was saved.
5. **Given** the account is deleted, **Then** the username is deleted with it.
6. **Given** the link importer is switched off, **Then** the section is absent,
   and a saved username stays stored, unused, until it is switched back on or
   removed.

---

### User Story 4 - The whole sheet arrives (Priority: P2)

A character imported from D&D Beyond carries everything the sheet does that
the 5e game system can hold, and what it cannot hold is in the notes, named.

**Why this priority**: The owner asked for "full imports of what's expected".
Spec 048 already imports most of a sheet; this story closes the gaps (G1-G5)
and proves it on the owner's real sheet.

**Independent Test**: Import "~Nothing~" and compare the actor with the sheet:
every field of SC-002 is right; the appearance has its own field; the
portrait, weapon masteries and containers are present where the export
carries them; nothing on the sheet is missing from both the actor and its
notes.

**Acceptance Scenarios**:

1. **Given** the "~Nothing~" sheet, **When** it is previewed, **Then** every
   value spec 048's SC-002 names is read, and every unread field is listed.
2. **Given** a sheet with an appearance text, **Then** it lands in the actor's
   appearance field, not its notes.
3. **Given** a sheet whose export carries a portrait, **Then** the review offers
   it as the actor's portrait (User Story 2 decides whether it replaces one).
4. **Given** any value the system cannot hold, **Then** it is in the notes under
   the import heading, as today, never dropped.

---

### User Story 5 - An assistant helps a Game Master or player bring a character in (Priority: P2)

A Game Master says to their assistant "bring Birdie's character in from this
link onto ex". The assistant starts the import, shows what the sheet holds and
what would change, and the import is applied once the human has accepted it.

**Why this priority**: The owner asked to "expand the mcp to actor / character
management". Imports are the largest piece of character work and the easiest
to get wrong silently, so the assistant's path must keep the human review.

**Independent Test**: Through an assistant connection with the characters
scope, start an import from a link onto an actor the person may import onto,
read the preview (fields, uncertain values, what is overwritten, content that
would be staged), apply it with the fingerprint (FR-061), and see the record say an
assistant acting for that person made it.

**Acceptance Scenarios**:

1. **Given** an assistant connection with the characters scope, **When** it
   starts an import from a D&D Beyond link onto an actor its person may import
   onto, **Then** it receives the same review a person sees, with an import id
   and a plan fingerprint, and nothing is written.
2. **Given** that review, **When** the import is applied under FR-061, **Then**
   it lands exactly as reviewed, or is refused as changed if the actor or the
   world's content changed in between.
3. **Given** a person who wants to upload a PDF rather than use a link, **When**
   their assistant is asked to import it, **Then** the assistant gives a
   one-time link that opens the actor's import screen in the person's browser;
   the assistant never handles the file.
4. **Given** an actor the person may not import onto (a player and someone
   else's character), **When** the assistant tries, **Then** it is refused,
   exactly as the person would be.
5. **Given** a new actor is wanted, **When** the assistant asks to import as a
   new actor, **Then** the actor is created and imported onto in one step, with
   the same review first.

---

### User Story 6 - An assistant manages actors for a Game Master (Priority: P3)

The assistant can do the actor upkeep a Game Master does between sessions:
rename and describe, show or hide from players, lock art, offer for claim,
read an actor's import history, and the
assigning an actor to a player (Game Masters' assistants only), and
deleting an actor no player holds or claims.

**Why this priority**: Useful upkeep, but each piece already works in the UI.

**Independent Test**: For each new tool, call it through an assistant with and
without the needed scope, as a Game Master and as a player, and check it is
allowed or refused exactly as the same person in the UI.

**Acceptance Scenarios**:

1. **Given** an assistant with the characters scope connected as a Game
   Master, **When** it shows or hides an actor, locks its art, or offers it for
   claim, **Then** the change lands and every connected client sees it, as if
   the Game Master had done it.
2. **Given** an assistant connected as a player, **When** it asks for any of
   those on an actor the player does not run, **Then** it is refused.
3. **Given** any assistant, **When** it asks to roll back an import, or adopt
   or decline staged content, **Then** there is no such tool: those are a Game
   Master's judgement and stay in the UI.
4. **Given** a Game Master's assistant, **When** it assigns an actor to a
   player of the world, **Then** the player holds it exactly as if the Game
   Master had assigned it, and the change is recorded as AI-assisted; a
   player's assistant asking the same is refused.
5. **Given** a Game Master's assistant with `content:delete`, **When** it
   deletes an actor no player holds or claims, **Then** the actor is gone
   for everyone; **When** the actor is held or claimed (as "ex" is by
   Birdie), **Then** it is refused with that reason.
6. **Given** a Game Master on an actor's screen, **When** they choose Delete
   and confirm, **Then** the actor is deleted; choosing Cancel changes
   nothing.

---

### User Story 7 - The actor remembers its D&D Beyond character, and resyncs (Priority: P2)

After "~Nothing~" is imported onto "ex", the actor's settings show its D&D
Beyond link. When Birdie levels up on D&D Beyond, the Game Master (or Birdie)
chooses **Resync from D&D Beyond**, sees only what changed, and accepts.

**Why this priority**: Sheets change every session (spec 048 US5). Pasting
the link again each time is the friction a link import exists to remove.

**Independent Test**: Import from a link; check the actor's settings show
that link. Change the stand-in sheet; choose Resync; the job runs, the review
shows the differences only, and accepting it records a new version that a
Game Master can roll back. Clear the link by hand; Resync is no longer
offered.

**Acceptance Scenarios**:

1. **Given** an applied link import, **Then** the actor's settings show the
   character's canonical D&D Beyond link.
2. **Given** a Game Master or the holding player, **When** they set or clear
   the link by hand, **Then** it is saved; anyone else cannot change it.
3. **Given** an actor with a link, **When** someone who may import onto it
   chooses Resync, **Then** the same background job runs and its review is
   the re-import review: differences only, play state kept.
4. **Given** an assistant with `characters:write`, **When** it resyncs an
   actor, **Then** it may apply the result under the same rules as any
   assistant import (FR-061, FR-061a).

---

### User Story 8 - A private character, through the person's own D&D Beyond sign-in (Priority: P3)

Birdie's character is private on D&D Beyond. Birdie saves their D&D Beyond
`CobaltSession` on Connections, reads plainly that it is a full sign-in to
their D&D Beyond account that expires, and the import works. ThunderForge
never shows it again, to anyone.

**Why this priority**: Most characters can be made public; a private one is
the minority case, and it carries the highest-risk data this feature holds.

**Independent Test**: With the stand-in refusing a character unless a given
cookie is sent, save that session; import succeeds. Read the connection back
through every interface (page, GraphQL, assistant, export): only "set",
when, and the last 4 characters appear. Expire it in the stand-in: the job
fails with the "sign-in expired" reason and does not retry. Remove it: it is
gone from the database.

**Acceptance Scenarios**:

1. **Given** the D&D Beyond section, **When** the person adds a session,
   **Then** they are told it is a full sign-in to their D&D Beyond account,
   how to remove it, and that it expires, before it is saved.
2. **Given** a saved session, **When** any page, assistant or export reads the
   connection, **Then** only that it is set, when it was saved, and at most its
   last 4 characters come back.
3. **Given** a private character and a valid saved session, **When** it is
   imported, **Then** the fetch carries the session as a cookie to the
   allowed host only, and the import proceeds as for a public one.
4. **Given** an expired session, **When** an import needs it, **Then** the job
   fails with "Sign-in to D&D Beyond expired: update it on Connections", and
   nothing retries.
5. **Given** the person removes the session or the connection, or deletes
   their account, **Then** the stored session is deleted.

---

### User Story 9 - Connections is one tidy place, and grows by one entry (Priority: P2)

Birdie opens Profile → Connections and sees, grouped by what they are for,
everything outside ThunderForge that can be connected: assistants, the AI
worker on their own computer, and accounts at other services such as D&D
Beyond. Each one says at a glance whether it is connected, not set, or needs
attention, and offers one obvious next step. A developer adding the next
integration adds one registry entry and one small panel, and touches nothing
else on the page.

**Why this priority**: US3 and US8 add a third kind of connection, the first
that holds a credential, to a page that grew by appending sections. The owner
asked for the redesign to ship with this spec so the new kind lands in a
page built to take it.

**Independent Test**: With every connection feature on, the page shows three
groups, each kind in its group with a status and one primary action, at
desktop and 375 px. Turn one kind's flag off: it and its group (if emptied)
disappear, and nothing else changes. Add a kind to the registry in a unit
test: it appears in its group without any other change; with its flag off it
does not.

**Acceptance Scenarios**:

1. **Given** the Connections page with every connection feature on, **When**
   it loads, **Then** kinds appear under their group's heading (assistants,
   AI worker, accounts at other services), in registry order, each with its
   description and a line saying what it holds.
2. **Given** a kind, **When** its panel has loaded, **Then** its card shows
   one status (connected, not set, or needs attention) in words and colour,
   and exactly one primary action.
3. **Given** a saved D&D Beyond sign-in that D&D Beyond refused, **When** the
   page loads, **Then** the D&D Beyond card says it needs attention and its
   primary action leads to replacing the sign-in.
4. **Given** a kind whose flag is off, **When** the page loads, **Then**
   neither the kind nor an empty group heading is shown, and an address naming
   it says it is switched off here (spec 114 FR-013).
5. **Given** a 375 px wide screen, **When** the page is used, **Then** nothing
   scrolls sideways and every control is reachable.

---

### Edge Cases

- **A Connections panel fails to load** (US9): its card says it couldn't
  load; every other kind's card and status is unaffected.

- **Link with a name slug, query string or fragment**
  (`/characters/987654321/abc-name?x=1#y`): only the numeric id is kept.
- **A link to another D&D Beyond page** (a campaign, a monster, the character
  builder): refused before any fetch.
- **No username saved**: the link import is refused with a pointer to
  Connections; a direct `sheet-pdfs` address still works.
- **The username is not the character's owner, or the character is private**:
  D&D Beyond answers with an error page, a login page, or a redirect away
  from the PDF. The import says plainly that D&D Beyond did not give a sheet
  for that character and username, and suggests: check the username on
  Connections, make the character public on D&D Beyond, or use D&D Beyond's
  "Export to PDF" once and try again. Nothing is written.
- **D&D Beyond has never generated the PDF**: treated as the case above.
- **The answer is not a PDF, or is a PDF that is not a character sheet**:
  refused with spec 048's own refusals (not a sheet, unreadable), nothing
  written.
- **Too large or too many pages**: refused at spec 048's bounds (10 MB, 20
  pages), and the download stops at the byte limit rather than reading on.
- **Slow or silent**: the fetch gives up after a bounded time and says D&D
  Beyond did not answer in time.
- **Redirects**: followed only while they stay on the exact allowed host and
  path shape, and only a few times; any other redirect is refused.
- **Many imports in a burst**: a person's link imports are rate limited, and the
  refusal says when they may try again.
- **Two people import the same character into two worlds**: two independent
  imports; each world stages its own content (spec 048 decision 4).
- **A fetched file waiting for review is never accepted**: it is discarded
  after a short time and is never kept as an import version.
- **A GM importing a player's D&D Beyond character**: the GM's own saved
  username is used, which is right only if the character is in the GM's D&D
  Beyond account; otherwise the GM pastes the direct sheet address, or the
  player imports it. A player's saved username is never used for anyone else.
- **Switched off mid-review**: an apply after the link importer or
  `feature.sheet_import` is switched off is refused, nothing written.
- **The saved D&D Beyond session has expired or been signed out**: the job
  fails with "Sign-in to D&D Beyond expired: update it on Connections", the
  Connections section shows the session as refused, and nothing retries
  until the person updates it or starts another import.
- **A session saved but the character is public**: the fetch is made without
  it first; the session is not sent where it is not needed.
- **An actor's link points at a character the person cannot fetch**: resync
  fails like any link import, and the link stays as it was.
- **The system is not 5e**: a link import onto an actor of a system with no
  D&D Beyond reader is refused, as spec 048 refuses an unmapped system.

## Requirements *(mandatory)*

### Functional Requirements

**The D&D Beyond connection (US3)**

- **FR-001**: The Connections page MUST gain a **D&D Beyond** section, as a new
  connection kind in the page's one list (spec 114 FR-014), with its own
  heading, one-sentence description, anchor (`#dndbeyond`), list, empty state
  and remove control.
- **FR-002**: A person MUST be able to save, change and remove one D&D Beyond
  username for their account. The section MUST show it and when it was saved.
- **FR-003**: A username MUST be checked before it is saved: not empty, of a
  bounded length, and made only of the characters D&D Beyond usernames allow.
  A failing value MUST be refused with the reason.
- **FR-004**: The username MUST NOT be checked against D&D Beyond when saved;
  it is first used, and found right or wrong, at the first link import.
- **FR-005**: The username is personal data, though not a secret. It MUST be
  visible only to its own person (never to a Game Master, other players or
  assistants other than as FR-062 allows), MUST be included in the account's
  data export, and MUST be deleted with the account.
- **FR-006**: The section MUST be shown only while the link importer is
  switched on (FR-020), following spec 114 FR-005 and FR-013.
- **FR-007**: The Connections page section MUST be usable at 375 px wide and by
  keyboard and screen reader, as spec 114 FR-010 and FR-011 require.

**The link importer (US1)**

- **FR-010**: The import screen MUST accept, beside a file, a D&D Beyond link
  of the form `https://www.dndbeyond.com/characters/<id>` (optionally without
  `www.`, optionally followed by a name slug, query or fragment), and the
  direct form `https://www.dndbeyond.com/sheet-pdfs/<username>_<id>.pdf`.
- **FR-011**: From a character link, the sheet's address MUST be built as
  `https://www.dndbeyond.com/sheet-pdfs/<username>_<id>.pdf`, using the
  importing person's own saved username. Nobody else's username MAY be used.
- **FR-012**: The server MUST fetch only that exact host over HTTPS and only
  that path shape (`/sheet-pdfs/` then a username and a numeric id, ending in
  `.pdf`). It MUST refuse any other address before connecting, MUST NOT follow
  a redirect to any other host or path shape, MUST follow at most three
  redirects, MUST refuse to connect to a private, loopback or link-local
  address whatever the name resolves to, and MUST NOT send any ThunderForge
  session or credential with the request. The only credential it MAY carry is
  the person's own D&D Beyond session (FR-110), as a cookie, to that exact
  host.
- **FR-013**: A fetch MUST stop at spec 048's size bound (reading no further
  than the bound plus one byte) and MUST give up after a bounded total time
  (assumed 20 seconds), with a refusal that says which happened.
- **FR-014**: What comes back MUST be checked as a PDF before it is read; a
  login page, error page or empty answer MUST be refused with the
  "D&D Beyond did not give a sheet" reason and the suggestions in Edge Cases.
- **FR-015**: A fetched sheet MUST go through spec 048's pipeline unchanged:
  read on the server with the system's reader, mapped, previewed, and applied
  only after the person accepts the plan they saw. Nothing MAY be written
  before acceptance (spec 048 FR-020).
- **FR-016**: The fetched file MUST be held for the review only, for a bounded
  time (assumed 30 minutes), reachable only by the person who started the job,
  and discarded on decline, cancellation, expiry or once applied. On apply it
  becomes the import's kept file, exactly as an uploaded one does (spec 048
  FR-043).
- **FR-017**: The import record MUST say the sheet came from a D&D Beyond link
  and which character id, and MUST NOT store the username in the record.
- **FR-018**: A person's link imports MUST be rate limited (assumed 10 fetches
  per person per hour, and at most a few fetches at once across the instance).
  A refusal MUST say when they may try again. A refused fetch MUST NOT count
  as a D&D Beyond failure in the person's eyes.
- **FR-019**: Who may import MUST stay spec 048's rule (FR-040 to FR-042): a
  player onto an actor they hold, a Game Master onto any actor in their world,
  nobody else. The link adds no permission.
- **FR-020** (owner, 2026-12-18): The whole D&D Beyond import MUST sit behind
  one runtime switch, `feature.dndbeyond_import`: the username connection on
  Connections, the link importer, and the assistant import tools. It MUST be
  listed in spec 115's admin Features section, changeable without a restart,
  default **off**, and MUST also require `feature.sheet_import`. Switched off,
  the Connections section, the link field and the assistant import tools MUST
  be absent, the server MUST refuse a link import and new jobs, and jobs not
  yet applied MUST end as cancelled. A saved username stays stored, unused.
- **FR-021**: Telemetry MUST follow constitution Principle VII: link imports
  MUST be counted by outcome (applied, declined, cancelled, failed) and
  failure reason (bad link, no username, not found or private, not a PDF, too
  large, timed out, rate limited, not a sheet), with time spent in each job
  state. No username, character id, link, file content or name MAY be sent.

**The import job (owner decisions 2 to 4)**

- **FR-040**: A link import MUST run as a server-side background job, never
  inside the request that starts it. Starting one MUST only check the link,
  the username, the permission and the rate limit, queue the job and return
  its id. The browser MUST never contact D&D Beyond and MUST never be given
  the sheet's D&D Beyond address.
- **FR-041**: Jobs MUST be rows in the database claimed by a worker with
  `SKIP LOCKED`, following spec 112's image-generation jobs (ADR-123). No new
  message broker MAY be introduced.
- **FR-042**: A job MUST move through these states, in order: **queued**,
  **downloading PDF**, **parsing**, **ready for review**, **importing**,
  **done**; or end as **failed** (with a reason the person can read),
  **cancelled** or **expired**. Ready for review is where spec 048's review
  happens; the job reaches importing only when the person accepts.
- **FR-043**: The person who started a job MUST be able to cancel it in any
  state before importing. Cancelling MUST discard the fetched file and write
  nothing.
- **FR-044**: Every change of a job's state MUST reach the person who started
  it as an event over the existing subscription, so the screen updates
  without polling. Reading the job's state directly MUST also work, as the
  fallback after a reconnect and for assistants (spec 107 exposes no
  subscriptions as tools).
- **FR-045**: A job's state and its events MUST be visible only to the person
  who started it. Its review (ready for review) MUST carry the same plan the
  person would see for an uploaded file.
- **FR-046**: A job left in ready for review past the bound of FR-016 MUST end
  as expired; a job whose worker stops mid-step MUST be picked up again or
  failed after a bounded time, never left running forever, as spec 112's
  sweep does for its jobs. One person MUST have at most a few jobs open at
  once (assumed 3).

**Filling an existing actor (US2)**

- **FR-022**: The review of an import onto an existing actor MUST present the
  actor's **name** as a decision: keep the current name, take the sheet's, or
  type one. The default is the sheet's name.
- **FR-023**: The review MUST present the actor's **description** as a
  decision: keep it (default) or clear it. The sheet's backstory lands in its
  own field either way.
- **FR-024**: An import MUST NOT change the actor's pictures. D&D Beyond's
  export carries no portrait today (Measured during planning); should
  FR-034 ever find one, the review MUST offer it as a decision (keep the
  actor's, by default, or take the sheet's), and the token MUST never be
  replaced by an import.
- **FR-025**: A Game Master importing onto a claimed or player-owned actor MUST
  leave its claim, owner and permissions unchanged, and MUST stage
  character-added content under the claiming or owning player's name, not the
  Game Master's.
- **FR-026**: A rollback (spec 048 FR-044) MUST restore the name, description
  and pictures the import changed, as it restores the sheet.
- **FR-027**: An import MUST be startable from the actor's screen, and, for a
  Game Master, from the world's actor list onto a chosen actor, or as a new
  actor created in the same step. Creating and importing together MUST either
  both land or neither.

**The whole sheet (US4)**

- **FR-030**: The owner's "~Nothing~" sheet MUST read to spec 048's SC-002
  standard in a local corpus run that never enters the repository (the file
  carries personal data and Wizards' text, research.md R3). What the run
  shows about the 2024 layout MUST be proved in CI by a synthetic fixture
  built on the same field names, holding none of the sheet's text. Any layout
  difference MUST be read, not worked around.
- **FR-031**: The 5e game system MUST hold the sheet's **appearance** text in a field
  of its own, shown on the sheet, instead of in the notes.
- **FR-032**: If the export carries **weapon masteries**, the reader MUST read
  them and the 5e game system MUST hold them on the character. *(Needs confirmation:
  whether D&D Beyond's PDF carries them.)*
- **FR-033**: If the export carries **containers** or an **other possessions /
  treasure** text, the reader MUST read them: containers into the inventory
  with what they hold, the text into the notes under its label. *(Needs
  confirmation: what the PDF carries.)*
- **FR-034**: If the export embeds the character's **portrait**, the reader
  MUST extract it and the review MUST offer it under FR-024. An extracted
  picture MUST go through the same checks as an uploaded actor image, and is
  uploaded content (spec 049 origin rules). *(Needs confirmation: whether the
  PDF embeds the picture.)*
- **FR-035**: Every value on the sheet MUST end in a field of the actor, its
  content, or its notes under the import heading. A test over the corpus MUST
  fail if a read value lands nowhere.

**Assistant tools: imports (US5)**

- **FR-050**: Assistant tools MUST be made the way spec 107 makes every tool:
  from GraphQL operations, each classified with one scope, and the
  classification test MUST cover each one.
- **FR-051**: An assistant with `characters:write` MUST be able to start an
  import job from a D&D Beyond link onto an actor its person may import onto,
  read the job's state, cancel it, and, once it is ready for review, read the
  review: fields with read, uncertain and unread states, what will be
  overwritten, what play state is kept, content that would be staged, the
  FR-022 to FR-024 decisions, and a plan fingerprint. The job is its
  person's: it shows on that person's import screen too.
- **FR-052**: The assistant MUST be able to pass corrections for uncertain
  values and the FR-022 to FR-024 choices, and receive a new review.
- **FR-053**: For a file the person holds, the assistant MUST be able to ask
  for a one-time link that opens that actor's import screen in the person's
  browser, working only for that person, once, for a short time, as spec 107
  FR-034 does for source material. The assistant MUST never receive or send a
  PDF.
- **FR-054**: An assistant MUST be able to read an actor's import history (who,
  when, from a file or a link, and what changed), as its person may.
- **FR-055**: An assistant MUST NOT be able to roll an import back, or adopt,
  decline or revisit staged content. These are a Game Master's judgement about
  the table and stay human-only (spec 048 decision 2 and 4). They MUST be
  classified as not exposed, with that reason.
- **FR-056**: Every write an assistant makes MUST be recorded as made by that
  assistant connection for its person, as spec 107 records its writes.
- **FR-057**: A player's assistant MUST be bound by the world's assistant
  capabilities (spec 107 FR-027): it may import onto the player's own character
  only if players' assistants may write in that world.

**Assistant tools: applying an import**

- **FR-061** (owner, 2026-12-18): An assistant MUST be able to apply an
  import it started, giving the plan fingerprint of the review it showed its
  person in the conversation; the server MUST refuse it as changed if the
  plan no longer matches. For an assistant's import, spec 048 FR-020 reads
  "nothing written until the person has seen the review". The applied import
  MUST be a version like any other, MUST be reversible by a Game Master's
  rollback (spec 048 FR-044), and MUST be recorded as AI-assisted, naming the
  assistant connection, in the import history and on the actor.
- **FR-061a**: A player's assistant MUST be able to apply an import only onto
  that player's own claimed actor. A Game Master's assistant may apply onto
  any actor in the world, as the Game Master may.

**Assistant tools: the D&D Beyond connection**

- **FR-062**: Saving, changing or removing the D&D Beyond username MUST stay in
  the UI only. Spec 107 FR-029 keeps a person's connections out of assistants'
  reach, and a username decides whose sheets a link fetches. An assistant MUST
  learn only **whether** its person has a username saved, and only from
  starting an import, which is refused with `NO_USERNAME` and the words "Add
  your D&D Beyond username on Profile → Connections"; it never learns the
  username itself.

**Assistant tools: actor management (US6)**

- **FR-064**: With `characters:write`, an assistant MUST be able to show or
  hide an actor from players, lock or unlock its art, offer it for claim or
  withdraw that offer, each under exactly the permission its person has in
  the UI. (Removing an inventory entry and setting an actor unique are tools
  already.)
- **FR-065**: With `characters:write`, an assistant MUST be able to create an
  actor and import onto it in one step (FR-027), under FR-061.
- **FR-066** (owner, 2026-12-18): A Game Master's assistant, under
  `characters:write`, MUST be able to assign an actor to a player of that
  world, reassign it to another, or remove the assignment, with the same
  effect and rules as the Game Master doing it in the UI. A player's
  assistant MUST NOT assign, reassign or unassign any actor. Every assignment
  an assistant makes MUST be recorded as AI-assisted.
- **FR-067**: A player's assistant MUST NOT change an actor the player does not
  hold, and MUST NOT change who holds any actor.
- **FR-068**: None of these tools MAY run the table: no tool here moves a
  token, rolls, applies damage or conditions in play, or speaks for anyone
  (spec 107 FR-032, FR-033). Every tool's description MUST say it assists a
  human Game Master.

**Deleting an actor**

- **FR-070** (owner, 2026-12-18): A Game Master MUST be able to delete an actor
  of their world from the UI, after a confirmation that names the actor and
  says what goes with it (its tokens, inventory, abilities, imports and kept
  sheet files). Nobody else MAY delete an actor through the UI.
- **FR-070a**: An assistant connected as a Game Master MUST be able to delete
  an actor under `content:delete`, only when no player holds or claims it;
  otherwise it MUST be refused with that reason. A player's assistant MUST NOT
  delete an actor.
- **FR-070b**: A deleted actor MUST disappear from every connected client
  (tokens included) through the usual events.
- **FR-071**: Whenever an actor is deleted, its import records and its tokens
  MUST go with it. The sheet versions and their kept files belong to the
  player's brought character on their account (spec 048 FR-030b) and MUST
  stay there, deleted only when that character or the account is (spec 048
  FR-043).

**The actor's D&D Beyond link and resync (US7)**

- **FR-100**: Every actor MUST be able to hold one D&D Beyond character link,
  stored as a plain field: a link, not a secret. It MUST be the canonical
  form `https://www.dndbeyond.com/characters/<id>`.
- **FR-101**: An applied link import MUST set the actor's link to the
  character it came from.
- **FR-102**: A Game Master, or the player who holds the actor, MUST be able to
  set or clear the link by hand on the actor's settings. A value that is not
  a D&D Beyond character link MUST be refused with the reason. Nobody else
  may change it.
- **FR-103**: An actor with a link MUST offer **Resync from D&D Beyond** to
  those who may import onto it. Resync MUST start the same background job as
  a link import (FR-040 to FR-046), and its review MUST be spec 048's
  re-import review: the differences, with play state kept, and reversible by
  rollback.
- **FR-104**: An assistant with `characters:write` MUST be able to start a
  resync of an actor, and apply it under FR-061 and FR-061a, and set or clear
  an actor's link under the same permission as FR-102.
- **FR-105**: The link, the resync and its tool MUST be behind FR-020's flag.
  Switched off, the link stays stored and is not shown.
- **FR-106**: The link MUST be visible to whoever may see the actor's
  settings, and MUST NOT carry a username.

**Signing in to D&D Beyond for private characters (US8)**

- **FR-110**: A person MUST be able to save, replace and remove a D&D Beyond
  session (`CobaltSession` cookie value) on their D&D Beyond connection. It is
  optional; public characters need only the username.
- **FR-111**: When they add it, the UI MUST say plainly that it is a full
  sign-in to their D&D Beyond account (not a limited key), that removing it
  here stops ThunderForge using it (and signing out on D&D Beyond ends it
  everywhere), and that it expires.
- **FR-112**: The session MUST be used only by the import job's server-side
  fetch, as a cookie on the request to the exact allowed host (FR-012), and
  only when a fetch without it is refused, or for a character the person
  marks as private. It MUST never be put in a URL, sent anywhere else, or
  followed across a redirect to anything but the allowed host and path.
- **FR-113**: The session MUST be stored with envelope encryption done by the
  application, never by the database (ADR-125): a fresh random data key per
  secret encrypts the value, and that data key is wrapped by a master key
  that is its own secret, not the instance secret. Without a master key the
  server refuses to store a session and says so.
- **FR-114**: The encryption MUST bind each stored value to its user and its
  credential kind, so a value copied onto another user's row, or used as
  another kind, fails to decrypt.
- **FR-115**: Rotating the key-encryption key MUST need only re-wrapping the
  data keys, never re-encrypting the values.
- **FR-116**: Existing encrypted values (the `v1` format) MUST stay readable,
  unchanged; this feature migrates none of them.
- **FR-117**: Sessions MUST live in a table of their own for user
  credentials, under row-level security that allows a row to be read or
  written only by a transaction that has declared it acts for that row's
  user. This MUST hold for the role the server connects as on vtt-dev and in
  the e2e stacks (research.md R7), and a test MUST prove that a transaction
  acting for one user cannot read or change another user's row.
- **FR-118**: The session MUST be write-only: no client, page or assistant may
  ever read it back. Only metadata may be returned: that one is set, when it
  was saved, when it was last used or refused, and at most its last 4
  characters.
- **FR-119**: The session's value MUST never be logged or sent in telemetry,
  errors or traces; a test MUST fail if it appears in any of them.
- **FR-120**: Removing the session, removing the D&D Beyond connection, or
  deleting the account MUST delete it.
- **FR-121**: The account's data export MUST say that a session is stored, and
  when it was saved, and MUST NOT include it.
- **FR-122**: There MUST be no assistant tool that sets, reads or reveals the
  session (spec 107 FR-029). An assistant's import may use it on the server
  exactly as the person's own import does.
- **FR-123**: A fetch refused because the session expired or was not
  accepted MUST end the job as failed with the reason "Sign-in to D&D Beyond
  expired: update it on Connections", MUST mark the stored session as
  refused, and MUST NOT retry in a loop.
- **FR-124**: Saving, removing, using and refusing a session MUST be
  recorded for the person (when, not the value), and counted in telemetry by
  outcome only.

**The web UI (US1, US2, US3)**

- **FR-080**: The actor's import screen MUST offer "Upload a PDF" and "Paste a
  D&D Beyond link" side by side, the second only while FR-020's switch is on
  and the actor's system has a D&D Beyond reader.
- **FR-081**: While a job runs, the screen MUST show its state live (queued,
  downloading PDF, parsing, ready for review, importing, done, or failed with
  its reason), and MUST let the person cancel before importing. An actor with
  a job open MUST show it when its import screen is reopened.
- **FR-082**: The review MUST show the FR-022 to FR-024 decisions above the
  field list, with the current and incoming name, description and pictures
  side by side.
- **FR-083**: The import history MUST show for each version whether it came
  from a file or a D&D Beyond link.
- **FR-084**: All new UI MUST work at a 375 px wide viewport and by keyboard
  and screen reader, and MUST use the project's terms: "collection", never
  "pack" or "bundle", for shareable content.

**Proof**

- **FR-090**: The feature MUST ship its own e2e slice (constitution Principle
  VI), including the Connections section, a link import against a stand-in for
  D&D Beyond (never the real site) with every job state seen live and a
  cancelled and a failed job, a placeholder fill with each FR-022 to
  FR-024 choice, and the assistant tools through a test connection.
- **FR-091**: The fetch's safety rules (FR-012 to FR-014) MUST be proven by
  tests against hostile answers: another host, a redirect off-host, a private
  address, an oversized body, a slow body, an HTML page.
- **FR-092**: Tests and e2e MUST NOT reach dndbeyond.com.

**The Connections page (US9)**

- **FR-130**: The Connections page MUST be drawn from one registry of
  connection kinds. Each kind MUST declare its id (its address fragment), its
  group, its label, a one-sentence description, what it holds (a public
  identifier, a credential, or a link to an assistant or worker), its feature
  flag, and its panel.
- **FR-131**: Groups MUST be by purpose and declared in one list: assistants
  (MCP), the AI worker, and accounts at other services. A group with no shown
  kind MUST NOT be drawn.
- **FR-132**: Adding a kind MUST need only a registry entry and its panel: no
  change to the page, the menu, the welcome page or another kind (extends
  spec 114 FR-014).
- **FR-133**: A kind whose flag is off MUST NOT be shown and MUST load no
  code and fetch nothing (ADR-125 section 6; spec 114 FR-005, FR-017).
- **FR-134**: Each shown kind MUST show one status, connected, not set, or
  needs attention, in words as well as colour, reported by its panel from the
  data it already loads; until the panel reports, the status MUST read as
  checking, and a panel that fails to load MUST read as "couldn't load"
  without affecting other kinds (spec 114 FR-012).
- **FR-135**: Each shown kind MUST offer exactly one primary action for its
  status, which moves focus to the control that does it; where nothing on the
  page does it (an assistant is connected from the assistant's own app), the
  action leads to the panel's instructions for doing it.
- **FR-136**: A kind that holds a credential MUST say what the credential
  grants before it is saved, MUST show only that it is set, when, and a
  masked hint of at most its last 4 characters, and MUST never show the value
  (ADR-125; FR-111, FR-118).
- **FR-137**: The page MUST use the same components and visual language as
  spec 115's admin pages (cards, status badges, headings), so the settings
  read as one place.
- **FR-138**: Every existing address MUST keep working: each kind's
  fragment, and spec 114's redirects from `/settings/assistants` and
  `/settings/local-ai`.
- **FR-139**: The page MUST work at 375 px and by keyboard and screen reader
  (spec 114 FR-010, FR-011), and MUST pass the layout tier.

### Key Entities

- **D&D Beyond connection**: one per account; the username, when it was saved,
  and by whom. Personal data, the person's own.
- **Import job**: one link import in progress; who started it (and through
  which assistant connection, if any), the target actor (or "a new actor"),
  the character id, its state (FR-042) and when it entered it, a failure
  reason, the fetched file while it waits for review and its fingerprint, and
  when it expires. Never an import version until applied.
- **Import record** (spec 048): gains its source (file or D&D Beyond link)
  and the character id for a link, and the name, description and pictures it
  changed, so a rollback can restore them.
- **Placeholder decisions**: the person's choice, per import, for the actor's
  name, description and each picture.
- **Assistant import link**: a one-time, short-lived link opening an actor's
  import screen for one person (as spec 107's source-material link).
- **Actor's D&D Beyond link**: the canonical character link an actor was
  imported from, or was given by hand; plain data on the actor.
- **D&D Beyond session credential**: one per account, optional; the
  envelope-encrypted `CobaltSession` value, its wrapped data key, its key
  version, when saved, last used, last refused, and its last 4 characters.
  Readable only by a transaction acting for its user.

- **Connection kind** (US9): one registry entry; its id, group, label,
  description, what it holds, flag and panel. Its status and primary action
  are reported live by its panel.
- **Connection group** (US9): a purpose that kinds are shown under, with a
  label and one sentence; drawn only when it holds a shown kind.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A person with a username saved goes from a D&D Beyond character
  link to an accepted import in under one minute, typing nothing but the link.
- **SC-002**: The "~Nothing~" sheet imports onto "ex" with every value spec 048
  SC-002 names read correctly, and with zero values that land neither on the
  actor nor in its notes.
- **SC-003**: Of the hostile-answer cases in FR-091, 100% are refused without
  writing anything and without the server connecting anywhere but the allowed
  host.
- **SC-004**: A placeholder fill keeps 100% of the pictures and the description
  the person chose to keep, and a rollback restores the placeholder exactly.
- **SC-005**: Every new assistant tool is classified with one scope or as not
  exposed with a reason; the classification test fails for any that is not.
- **SC-006**: No telemetry record from this feature carries a username,
  character id, link, name or sheet content (checked against the allow-list).
- **SC-007**: A person saves, changes and removes their D&D Beyond username in
  at most three interactions each, on a desktop and at 375 px.
- **SC-008** (pilot): After release, the owner saves their own D&D Beyond
  username, imports "~Nothing~" from
  `https://www.dndbeyond.com/characters/987654321` into "Ex" (the PC Birdie)
  in The Apprentices, and sees each job state arrive live; the actor ends
  complete under SC-002, with Birdie's claim and the chosen pictures intact.
- **SC-009**: A job's state change is on the person's screen within 2
  seconds, without a reload, in at least 95% of changes.
- **SC-010**: A resync of an actor with a link takes one action to start and
  shows only the differences in its review.
- **SC-011**: No response, log line, trace, telemetry record, error or data
  export ever contains a saved D&D Beyond session's value (checked by test);
  one user's transaction reads zero rows of another user's sessions.
- **SC-012**: Adding a kind to the registry in a unit test shows it in its
  group with no other change, and hides it while its flag is off.
- **SC-013**: At desktop and at 375 px every shown kind displays a status in
  words and one primary action, with no sideways scroll, and the layout tier
  passes for the settings pages.
- **SC-014**: Every address that reached a Connections section before US9
  reaches the same section after it.

## Assumptions

- **D&D Beyond serves the sheet PDF at the owner's stated address** without a
  signed-in session, for a public character whose PDF has been generated. The
  plan confirms this against the real character once, by hand, and records it;
  automated tests use a stand-in. The plan also records D&D Beyond's terms on
  fetching a person's own exported sheet.
- **The username identifies the account holding the character.** A wrong one
  shows up as "D&D Beyond did not give a sheet", never as someone else's
  character, because the id is the character's.
- **Bounds**: 20 seconds per fetch, 30 minutes for a pending review, 10 link
  imports per person per hour, three redirects; the plan may tune them.
- **Default off**: the link importer reaches out to a third-party site from the
  operator's server, so a self-hosted operator opts in (self-hosted first).
  Uploading a file keeps working without it.
- **D&D 5e only**: the link importer is a D&D Beyond feature and 5e is its only
  system; other systems keep spec 048's file import.
- **Player characters are actors**: nothing here creates lore entries for
  characters.
- **Never an AI Game Master**: the assistant tools prepare and apply character
  data for a human; judgement about the table (rollback, adoption) stays
  human.
- **Existing actor writes** (rename, visibility, art lock, claim offer) keep
  their current permission rules; the tools add a caller, not a rule.

## Out of Scope

- Keeping a character in sync with D&D Beyond automatically; an import is an
  act (spec 048).
- Signing in to D&D Beyond on the person's behalf (an OAuth or password
  flow), or any D&D Beyond API other than the sheet PDF. The person pastes a
  session they already have (FR-110).
- Importing campaigns, monsters, homebrew or source books from D&D Beyond.
- Importing current conditions, exhaustion or other play state (G7).
- Changing spec 048's adoption, withholding, cheater report or rollback rules.
- Giving each Connections kind a page address of its own (spec 115's
  section stream). Kinds keep their fragment addresses (FR-138); the page
  shares the admin pages' components, not their routing.
- Moving compose, the dev stack, the e2e stacks and the test harness off the
  `postgres` superuser to a non-superuser application role (ADR-125 section
  4). It is its own follow-up spec. Until it lands, the server warns at
  start-up when its role is a superuser or has `BYPASSRLS`, and the
  cross-user test runs under a non-superuser probe role.

## Dependencies

- **Spec 048**: the importer, review, apply, versions, rollback and staging.
- **Spec 114**: the Connections page and its list of connection kinds.
- **Spec 107**: MCP tools from GraphQL, scopes, world capabilities, the
  table-running list and the one-time import link.
- **Spec 049**: content origin; an extracted portrait is uploaded content.
- **Spec 115**: admin settings, whose Features section lists the switch.
- **Spec 112 and ADR-123**: the Postgres job pattern (`SKIP LOCKED` claim,
  sweep of stuck jobs) the import job follows.
- **The existing subscription** (AGENTS.md): how job state reaches the UI.
- **Constitution VII**: telemetry allow-list.
