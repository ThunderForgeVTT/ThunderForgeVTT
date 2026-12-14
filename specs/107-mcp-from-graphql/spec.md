# Feature Specification: AI Assistants Through MCP, Generated From GraphQL

**Feature Branch**: `107-mcp-from-graphql`

**Created**: 2026-12-14

**Status**: Draft

**Input**: The owner, on what patrons have asked for:

> "Patrons want AI access to ThunderForge through MCP, so a GM or a player
> can have their own AI assistant fill in things like lore, characters
> (NPCs and their own), items, abilities and source material through a
> simple MCP endpoint. It must not be a separately maintained surface. The
> MCP tools are generated automatically from the server's GraphQL schema,
> so expanding GraphQL extends MCP without hand-written tool code."

## Overview

People already write their worlds with an AI assistant beside them. Today
that means copying text out of a chat window and pasting it into
ThunderForge one field at a time: a lore entry, then an NPC, then the
NPC's items, then the abilities on those items. The assistant cannot see
the world it is helping with, so it invents names that clash with ones
already there, and the Game Master does the joining by hand.

MCP (the Model Context Protocol) is how AI assistants reach other
programs. This feature gives every ThunderForge instance one MCP address.
A Game Master or a player connects their own assistant to it, chooses what
the assistant may do and in which worlds, and the assistant then reads and
writes through ThunderForge as that person, never as more than that
person.

The owner set one hard condition: this must not become a second product to
maintain. ThunderForge's server already describes everything it can do in
its GraphQL schema, with a description on every operation. The MCP tools
are made from that schema when the server starts. An operation tagged for
MCP becomes a tool; a new operation tagged tomorrow becomes a tool
tomorrow, with no tool code written. A tool call runs through the same
schema, as the signed-in person, so every rule the server already has
(who may do what, what a player may see, the play pause, the world's event
record) applies to an assistant exactly as it applies to the person.

This feature gives:

1. **Tools made from the schema**, read-only first, then writing.
2. **A tag on everything an assistant writes**: "AI-assisted, via
   <client>, for <person>", shown on the content and kept in the world's
   event record.
3. **A consent page** where the person chooses the worlds, the role they
   act in (their Game Master role or one of their characters) and what the
   assistant may do, and a list of every assistant they have connected,
   each one revocable.
4. **Player access** from the first version, seeing only what that player
   sees, in worlds whose Game Master has turned it on.
5. **A way in for source material**, through the book import that already
   exists.
6. **A guard on what may ever be exposed**: an assistant helps a human
   Game Master; it never runs the table.
7. **A user guide.**

Each story ships alone, in order.

## Owner decisions

These are settled and are not open questions:

- **Players get access in the first version**, not only Game Masters.
- **The Game Master decides what assistants may do in their world.** Each
  capability beyond a Game Master's own assistant is off until the world's
  Game Master turns it on: players' assistants connecting at all, players'
  assistants writing, and a Game Master's assistant writing one of their
  own characters.
- **What an assistant writes arrives as ordinary content**, not as a hidden
  draft waiting for approval. It is visible to whoever may see that kind of
  content, as if the person had written it.
- **Everything written through MCP is tagged as AI-assisted**, on the
  content and in the world's event record. The tag names the client and the
  person. It stays when a person edits the content afterwards, and then
  reads "AI-assisted, edited by <person>".
- **Only MCP writes can be tagged.** Text a person pastes into the ordinary
  editor, wherever it came from, cannot be detected and is not tagged. The
  tag says how content arrived, not whether an AI was ever involved, and
  the guide and the tag's own explanation say so.
- **Never an AI Game Master.** An assistant may help a human Game Master:
  write lore, NPCs, items, abilities, summaries and notes. Nothing exposed
  through MCP may run the table: take turns, roll dice for play, move
  tokens, adjudicate combat, advance or change scenes during play, settle
  objectives or grant rewards.
- **Shareable content is a collection**, never a "pack" or a "bundle".

## Clarifications

### Session 2026-12-14

- Q: How does source material arrive, given that books are read in the
  person's browser and never on the server (spec 049)? → A: The assistant
  hands the person a link that opens the browser book import with the
  world already chosen; the person finishes the import there, and the
  assistant reads what came in afterwards. Spec 049's in-browser design
  stays (FR-034, FR-035).
- Q: May a world's Owner limit assistants in their world? → A: Yes, with
  two separate switches, one for players' assistants and one for Game
  Masters' assistants, both on by default; turning one off ends those
  connections' access to that world. (Its defaults and its two-switch
  shape are superseded by the owner's later decision below.)
- Q: May an assistant delete anything? → A: No deletion in version 1; an
  assistant creates and edits only (FR-012).
- Q: How long does a connection last when nobody revokes it? → A:
  Short-lived access that renews quietly, ending after 90 days unused,
  with no fixed maximum life (FR-024).
- Q: Who may connect an assistant? → A: For now, every signed-in account,
  behind an operator runtime switch, on by default on the hosted instance
  and off by default on self-hosted instances. The owner's stated
  direction: "we eventually want to work towards a supporter tier, to
  offer donations and supporters, since adding AI will bloat storage costs
  considerably." A supporter tier is out of scope for version 1; the
  design leaves room for it (FR-030, FR-041, FR-042).
- Owner decision, 2026-12-14 (supersedes the "on by default" of the
  Owner-limit answer above, and the read-only limit on a Game Master
  connected as their own character): "GM allow more permissions but have
  the GM turn those features on if they want, like player connections and
  all." → Each world has assistant capabilities that the world's Owner and
  Game Masters set: players' assistants may connect (off until turned
  on); players' assistants may write, within what the player may do (off
  until turned on); Game Masters' assistants may write the character a
  Game Master connected as (off until turned on); and Game Masters'
  assistants may connect (on, so a Game Master's own connection needs
  nothing beyond the operator's switch, but a co-Game Master or the Owner
  can turn it off). Turning a capability off ends the matching access
  within 5 seconds (FR-027, FR-026, FR-025).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An assistant reads a world through generated tools (Priority: P1)

Mira runs a campaign in the world "Hollowmere". She adds ThunderForge to
her AI assistant as an MCP server and asks it: "Which NPCs live in
Hollowmere, and which lore entries mention the curse?" The assistant lists
the tools ThunderForge offers (list the world's characters, search lore,
read a lore entry, list the world's items), calls them, and answers from
what is actually in her world. No one at ThunderForge wrote those tools:
each is a GraphQL query tagged for MCP, described in the assistant's tool
list with the words its schema description already carries.

**Why this priority**: Everything else rests on the tools being made from
the schema and run as the person. Reading first proves both without any
risk to a world. On its own it already stops an assistant from inventing
what the world already holds.

**Independent Test**: With only this story built and a connection made by
the simplest sign-in available for testing, an MCP client lists tools and
calls a world read; the tool list matches the tagged queries one for one,
each tool's description is its operation's schema description, and the
answer equals what the same person sees through the ordinary app.

**Acceptance Scenarios**:

1. **Given** a running server, **When** an MCP client asks for its tools,
   **Then** it gets one tool for each query tagged for MCP, with an input
   schema made from the operation's arguments and a description made from
   the operation's own schema description, and nothing else.
2. **Given** a query newly added to the server and tagged for MCP, **When**
   the server restarts, **Then** the tool exists, with no tool code written
   for it.
3. **Given** a query that is not tagged, **When** a client asks for tools
   or calls it by name, **Then** it is not listed and the call is refused
   as an unknown tool.
4. **Given** a Game Master's assistant, **When** it reads a lore entry the
   Game Master may read, **Then** the result is what the Game Master sees
   in the app, field for field.
5. **Given** a call with arguments that do not fit the operation (a missing
   identifier, a wrong type), **When** it is made, **Then** it fails as a
   tool error the assistant can read and correct, naming the argument,
   never as a crash of the connection.
6. **Given** a read that would return a very large result (every lore entry
   of a world with 2,000), **When** it is called, **Then** it returns a
   bounded page and says how to get the next one.

---

### User Story 2 - An assistant writes, and its writing is tagged (Priority: P1)

Mira asks her assistant: "Write the Chapel of Saint Vey as a lore entry,
then make Father Oren, its priest, as an NPC, with a silver holy symbol in
his inventory." The assistant writes the lore entry, creates the NPC,
creates the item in the world's items, and gives it to Oren. Each appears
in Hollowmere at once, for Mira and for anyone who may see it, as if she
had written it. Each carries a small tag: "AI-assisted, via Claude, for
Mira". The world's event record lists the four writes with the same words.
Next week Mira rewrites the chapel's second paragraph herself; the tag now
reads "AI-assisted, edited by Mira".

**Why this priority**: Writing is what the owner's patrons asked for. The
tag is the owner's condition for writing, so they ship together.

**Independent Test**: Through an MCP client, create a lore entry, an NPC,
an item and an ability, and edit an existing lore entry; each change
appears in another signed-in browser without reload, carries the tag with
the client and the person, and is in the world's event record with the
same; a later human edit keeps the tag and adds the editor.

**Acceptance Scenarios**:

1. **Given** an assistant allowed to write lore, **When** it creates a lore
   entry, **Then** the entry exists as ordinary content, reaches every
   member who may see it within 2 seconds without reload, and is shown as
   "AI-assisted, via <client>, for <person>".
2. **Given** a write through MCP, **When** the world's event record is
   read, **Then** the event names the person, the client, and that it came
   through MCP.
3. **Given** content an assistant wrote, **When** a person later edits it
   in the app, **Then** the tag stays and reads "AI-assisted, edited by
   <person>", and the edit is recorded as the person's.
4. **Given** content a person wrote, **When** an assistant edits it,
   **Then** it gains the tag from then on, and its history shows which
   change came through MCP.
5. **Given** text a person pastes into the ordinary editor, **When** it is
   saved, **Then** it carries no tag, and the tag's explanation says that
   only writes through an assistant connection are tagged.
6. **Given** a write the person could not make in the app (a player
   writing a Game Master-only lore entry), **When** the assistant tries it,
   **Then** it is refused with the same reason the app gives.
7. **Given** a world whose play is paused (spec 051), **When** an assistant
   tries a write the pause refuses, **Then** it is refused with the pause's
   reason, exactly as for the person.
8. **Given** content with the tag, **When** anyone who may see it opens it,
   **Then** they see the tag; it cannot be removed through the app.

---

### User Story 3 - Connecting an assistant: consent, scopes, revocation (Priority: P1)

Mira adds ThunderForge to her assistant by its address. The assistant
sends her to a ThunderForge page in her browser. She is already signed in.
The page names the assistant ("Claude wants to work in ThunderForge for
you") and asks three things: which worlds (she picks Hollowmere, not her
other campaign), as whom (as the Game Master of Hollowmere), and what it
may do (read and write lore, characters and items; not source material).
She agrees. Her assistant now lists only the tools those choices allow.

A month later she opens **Connected assistants** in her account settings,
sees the connection with when it was made and last used, and the last
calls it made. She revokes it; the assistant's next call is refused, and it
has to ask her again.

**Why this priority**: Real people cannot use the feature without it, and
it is the only thing that limits an assistant to less than the whole
person. It is also likely the largest piece (see Assumptions).

**Independent Test**: A standard MCP client with no prior setup connects
to an instance, is sent to the consent page, receives exactly the worlds,
role and permissions chosen, sees a tool list filtered to them, and is
refused after the person revokes it from settings.

**Acceptance Scenarios**:

1. **Given** an MCP client that has never connected, **When** it reaches
   the instance's MCP address, **Then** it finds how to authorise by the
   protocol's standard discovery, registers itself, and sends the person
   to ThunderForge's consent page.
2. **Given** a person who is not signed in, **When** they arrive at the
   consent page, **Then** they sign in by any method they normally use
   (including two-factor) and return to the consent page.
3. **Given** the consent page, **When** the person chooses, **Then** they
   pick one or more of their worlds, a role in each (Game Master where they
   are one, or one of their own characters), and permissions from a list
   written in plain words, each showing what it lets the assistant do.
4. **Given** a connection granted for Hollowmere only, **When** the
   assistant calls a tool naming another world, **Then** it is refused, and
   no detail of that world is returned.
5. **Given** a connection without "write items", **When** the assistant
   lists tools, **Then** no item-writing tool is listed, and calling one by
   name is refused.
6. **Given** a person's **Connected assistants** page, **When** they open
   it, **Then** each connection shows the client's name, its worlds, role
   and permissions, when it was made, when it was last used, and its recent
   calls.
7. **Given** a connection, **When** the person revokes it, **Then** its
   next call is refused within 5 seconds, and nothing it wrote is removed
   or untagged.
8. **Given** a person who loses a role (the Game Master demotes them, or
   they leave the world), **When** their assistant next calls, **Then** it
   has no more than the person now has.
9. **Given** a consent page, **When** the person declines, **Then** the
   client receives nothing and nothing is recorded but the refusal.
10. **Given** a world whose Game Master has not turned on players'
    assistants, **When** a player opens the consent page, **Then** that
    world is not offered to them; **When** the Game Master turns it on,
    **Then** it is offered as a choice of their characters.
11. **Given** players' assistants connected to a world, **When** its Game
    Master turns them off, **Then** each such assistant's next call about
    that world, within 5 seconds, is refused, the players' other worlds
    still work, and Game Masters' assistants are unaffected.
12. **Given** a co-Game Master who turns off Game Masters' assistants for
    a world, **When** another Game Master's assistant next calls about it,
    **Then** it is refused within 5 seconds.
13. **Given** a connection unused for 90 days, **When** its assistant
    calls, **Then** it is refused and must ask the person again; a
    connection in regular use never ends on its own.

---

### User Story 4 - A player's assistant sees what the player sees (Priority: P2)

Tam plays Brother Aldo, a cleric, in Hollowmere. He connects his assistant
as Brother Aldo, with permission to read the world and write his own
character; Mira has turned on players' assistants and their writing for
Hollowmere. He asks it: "Write Aldo's backstory from what we know about the
Chapel of Saint Vey, and add the prayer book he found to his inventory."
The assistant reads the chapel's lore as Tam sees it: the parts Mira has
shown the party, not her hidden notes about the curse. It writes the
backstory into Aldo's sheet and adds the book. Both carry the tag "via
Claude, for Tam".

**Why this priority**: An owner decision for the first version. It needs
the write path (US2), the consent choices and the world's capabilities
(US3), and the server already decides what a player may see, so this
story is mostly proof.

**Independent Test**: With a world holding hidden lore, a hidden NPC, a
hidden objective and a hidden sub-task, a player's assistant reads every
listed tool's results and finds none of them, by title, count or link; it
can write its own character and nothing it could not write in the app.

**Acceptance Scenarios**:

1. **Given** a player's connection, **When** the assistant calls any read
   tool, **Then** nothing hidden from that player (lore, NPCs, objectives,
   sub-tasks, rewards, items, Game Master-only abilities, counts, titles,
   links) is in any result.
2. **Given** a world where players' assistants may write, and a player's
   connection with "write characters", **When** the assistant writes the
   player's own character, **Then** it succeeds; **When** it tries another
   player's character or an NPC, **Then** it is refused as the player
   would be.
3. **Given** a world where players' assistants may connect but not write,
   **When** a player's assistant tries any write there, **Then** it is
   refused, saying the Game Master has not allowed assistants' writing;
   its reads still work.
4. **Given** a Game Master who also plays a character, **When** they
   connect as that character, **Then** the assistant reads that
   character's player view (spec 105), not the Game Master's view.
5. **Given** that connection and a world where the Game Master has turned
   on writing for it, **When** the assistant writes that character (its
   sheet, backstory, inventory), **Then** it succeeds and is tagged;
   **When** it tries to write anything else in the world, **Then** it is
   refused. Without the capability, every write is refused.
6. **Given** something shown to the party after the connection was made,
   **When** the assistant reads again, **Then** it sees it; **When** it is
   hidden again, **Then** it no longer does.

---

### User Story 5 - Source material comes in (Priority: P2)

Mira has the PDF of a published adventure she owns and wants its monsters
and magic items available in Hollowmere. She tells her assistant. A PDF
does not fit in a tool call, so the assistant calls a tool that returns a
link, and tells her to open it. The link takes her to ThunderForge's
existing book import, where the book is read, reviewed and recorded on her
shelf as it always is (spec 049), with Hollowmere already chosen. The
book is read in Mira's own browser, as every book is; the PDF never goes
to the assistant or the server. When she has finished, the assistant reads
what came in.

Separately, the assistant can write homebrew material it has been given as
text ("these six monsters from my notes") straight into one of Mira's
collections, tagged as any other MCP write.

**Why this priority**: Named by the owner; it reuses the import pipeline
and the collection model, so it comes after the core write path.

**Independent Test**: An assistant asks for an import link; following it
reaches the book import for the right person with the target world chosen;
the import completes as it does without MCP; separately, entries written by
the assistant into a collection appear there tagged.

**Acceptance Scenarios**:

1. **Given** a connection with "source material", **When** the assistant
   asks for an import link, **Then** it receives a link that works only for
   the connected person, only once, and only for a short time.
2. **Given** that link, **When** the person opens it, **Then** they reach
   the existing book import with the world they named chosen, and every
   check, review and limit of spec 049 applies unchanged.
3. **Given** a completed import, **When** the assistant asks what came in,
   **Then** it can read the book's entries as the person can.
4. **Given** text-only material, **When** the assistant writes it into one
   of the person's collections, **Then** each entry is tagged AI-assisted
   and the collection keeps its game system's rules.
5. **Given** anyone but the connected person, **When** they open the link,
   **Then** it does nothing for them.

---

### User Story 6 - The guard: classified, scoped, never a Game Master (Priority: P1)

A developer adds a new mutation, `advanceInitiative`. The build fails: the
classification test names the new operation and asks for a decision. The
developer marks it not exposed, because it runs the table. Another adds
`updateLoreEntryTags`, marks it with the scope "write lore", and it is a
tool after the next start.

A third developer, in a hurry, tags `rollForActor` with "write characters".
The build fails again: rolling for play is on the closed list of things no
scope may ever expose.

**Why this priority**: The owner's maintenance condition ("expanding
GraphQL extends MCP", "one tag") and the project's hard stance both depend
on it. It ships with the first story's tools so nothing is ever exposed by
default or forgotten. It is listed sixth only because it is easiest to
describe once the others are known.

**Independent Test**: Add an untagged query and an untagged mutation; the
classification test fails and names both. Tag an operation from the
table-running list with any scope; the test fails and names it. Remove
both; it passes.

**Acceptance Scenarios**:

1. **Given** every query and mutation of the server, **When** the tests
   run, **Then** each is classified exactly once: exposed with a scope, or
   not exposed with a reason; any unclassified operation fails the build
   and is named.
2. **Given** an operation that runs the table (FR-033), **When** it is
   tagged with any scope, **Then** the build fails and names it.
3. **Given** the list of scopes, **When** a scope is added, **Then** it
   must say in plain words what it lets an assistant do, for the consent
   page, and the build fails without it.
4. **Given** subscriptions, **When** tools are made, **Then** none is a
   tool.
5. **Given** operations about accounts, sign-in, two-factor, connections
   themselves, administration or deleting accounts, **When** the
   classification is read, **Then** each is not exposed.

---

### User Story 7 - The guide (Priority: P3)

A patron opens `docs/guides/ai-assistants.md` and learns, in plain words,
how to connect an assistant, what each permission allows, what the tag
means and what it cannot mean, how a player's assistant differs from a
Game Master's, how to see and revoke a connection, and what an assistant
will never do in ThunderForge, and why.

**Why this priority**: Required by the project's documentation rules; it
describes what the other stories built.

**Independent Test**: Someone who has never used MCP follows only the
guide and connects an assistant, writes a lore entry through it and
revokes it.

**Acceptance Scenarios**:

1. **Given** the guide, **When** it is followed with a common MCP client,
   **Then** the reader connects, uses and revokes an assistant without
   other help.
2. **Given** the guide, **When** it explains the tag, **Then** it says
   plainly that pasted text cannot be detected and is never tagged.
3. **Given** the guide, **When** it explains what an assistant cannot do,
   **Then** it states the "never an AI Game Master" stance and lists the
   kinds of action it rules out.

---

### Edge Cases

- **An operation's arguments change.** A tagged operation gains or loses an
  argument; its tool changes with it at the next start. A client holding
  the old tool list gets a readable argument error and can list tools
  again.
- **An operation is renamed or removed.** Its tool disappears; the
  classification test requires the new name to be classified.
- **An operation that needs a file.** Operations taking an uploaded file
  (images, sheet imports) cannot be called with a tool's arguments; they
  are not exposed, or are reached through an import link as source
  material is.
- **A world deleted under a connection.** Calls naming it are refused like
  any world the person cannot reach; the connection keeps its other worlds.
- **A character unclaimed under a player's connection.** The connection's
  role in that world ends; the assistant has nothing in that world until
  the person connects again.
- **Two assistants for one person.** Each is its own connection with its
  own choices, tag and revocation.
- **An assistant that floods.** Calls beyond a connection's limit are
  refused as tool errors saying when to try again; other connections and
  the person's own use of the app are not slowed.
- **A Game Master's hidden material and the tag.** The tag on hidden
  content is seen only by those who may see the content.
- **Content copied into a collection or another world.** The tag travels
  with it, still naming the original client and person.
- **An imported character.** A character brought in through sheet import
  by a person is not tagged, even if an assistant was involved off-site.
- **Self-hosted instances.** The MCP address works on any instance, on its
  own host name. The operator's switch is off by default on a self-hosted
  instance and on by default on the hosted one (FR-030).
- **Deleting.** An assistant asked to delete something is told it cannot;
  the person deletes in the app (FR-012).

## Requirements *(mandatory)*

### Functional Requirements

**Tools from the schema (US1)**

- **FR-001**: The server MUST make its MCP tools when it starts, from its
  own GraphQL schema: one tool for each query or mutation classified as
  exposed, and none for anything else.
- **FR-002**: Each tool's input MUST be made from its operation's
  arguments, and its description from its operation's schema description.
  No tool MAY have hand-written code, description or input of its own.
  Where a description is missing or unfit for an assistant, the fix is the
  schema description.
- **FR-003**: Every tool call MUST run through the same GraphQL schema the
  app uses, in the same server, as the connected person: every permission
  check, visibility filter, play-pause gate, validation and world event of
  that operation applies unchanged. There MUST be no second implementation
  of any rule for MCP.
- **FR-004**: A tool's result MUST be bounded. Lists MUST be returned a
  page at a time with a way to ask for the next, and a result MUST NOT
  exceed a set size without saying what was left out.
- **FR-005**: A refused or failed call MUST come back as a tool error the
  assistant can read, with the reason the app would give, never as a
  dropped connection.
- **FR-006**: Subscriptions MUST NOT become tools.
- **FR-007**: The MCP address MUST be one address per instance, served by
  the ThunderForge server itself.

**Writing and the tag (US2)**

- **FR-008**: Content written through MCP MUST arrive as ordinary content,
  visible to whoever may see that kind of content, through the normal
  mutation, adjudication, record and broadcast flow.
- **FR-009**: Every piece of content created or changed through MCP MUST
  carry a visible tag: "AI-assisted, via <client>, for <person>". The kinds
  include at least lore entries, characters and NPCs, items, abilities,
  collection entries and objectives.
- **FR-010**: The tag MUST stay when a person edits the content later, and
  MUST then read "AI-assisted, edited by <person>". It MUST NOT be removable
  through the app. A revision history, where the kind has one, MUST show
  which changes came through MCP.
- **FR-011**: Every write through MCP MUST be recorded in the world's event
  record with the person, the client and that it came through MCP.
- **FR-012**: An assistant MUST NOT delete anything in version 1: it
  creates and edits only. No operation that deletes or removes content
  MAY carry a scope, and the classification test (FR-028) MUST fail the
  build if one does.
- **FR-013**: The tag MUST be applied only to writes through MCP. The app
  MUST NOT guess at, detect or tag pasted text, and the tag's explanation
  MUST say so.

**Connecting (US3)**

- **FR-014**: The instance MUST support MCP's standard authorisation flow,
  so a standard MCP client can discover it, register itself and obtain
  access through the person's browser with no manual setup.
- **FR-015**: Access MUST be given only on a ThunderForge consent page, to
  a signed-in person, by that person.
- **FR-016**: The consent page MUST name the client, and let the person
  choose one or more of their worlds, a role in each (Game Master where
  they are one, or one of their own characters), and permissions from the
  scope list (FR-031), each explained in plain words.
- **FR-017**: A connection MUST carry exactly what was chosen. A call
  outside its worlds, role or permissions MUST be refused, and the tool
  list a client sees MUST contain only tools its permissions allow.
- **FR-018**: A connection MUST NEVER exceed what the person can do now in
  the app: losing a role, leaving a world or losing a character narrows it
  at once.
- **FR-019**: A person MUST have a **Connected assistants** page listing
  each connection: client, worlds, roles, permissions, made, last used,
  and its recent calls.
- **FR-020**: A person MUST be able to revoke any connection; after
  revoking, its next call MUST be refused within 5 seconds. Revoking MUST
  NOT remove or untag anything it wrote.
- **FR-021**: Signing out everywhere, changing password, or the account
  being suspended or deleted MUST end every connection of that person.
- **FR-022**: Connections MUST be audited: every call recorded with the
  connection, the tool, when, and whether it succeeded, readable by the
  person on their page and by the operator.
- **FR-023**: Calls MUST be limited per connection; over the limit they
  are refused as tool errors saying when to retry, without slowing other
  connections or the app.
- **FR-024**: A connection's access MUST be short-lived and renew quietly
  while the connection is in use. A connection MUST end when revoked or
  after 90 days unused, and MUST have no fixed maximum life otherwise.

**Players (US4)**

- **FR-025**: Where the world allows it (FR-027), a player MUST be able to
  connect an assistant as one of their own characters, and the assistant
  MUST see exactly what that player sees, decided by the server for every
  call. It MUST write only where the world allows players' assistants to
  write, and then only what the player may write.
- **FR-026**: A Game Master who connects as one of their characters MUST
  read that character's player view (spec 105), not the Game Master's.
  Where the world allows it (FR-027), the assistant MUST be able to write
  that character and nothing else in the world; otherwise it MUST NOT
  write.
- **FR-027**: Each world MUST have four assistant capabilities, set by its
  Owner and Game Masters:

  | Capability | Until changed |
  |---|---|
  | Players' assistants may connect | off |
  | Players' assistants may write (needs the one above) | off |
  | Game Masters' assistants may connect | on |
  | A Game Master's assistant, connected as their character, may write that character | off |

  A world MUST NOT be offered on the consent page for a role its
  capabilities do not allow. Turning a capability off MUST end the
  matching access within 5 seconds and leave the person's other worlds
  untouched: a connect capability turned off removes the world from those
  connections, which connect again once it is back on; a write
  capability turned off refuses writes and keeps reads. Each change MUST
  be recorded with who made it and when.

**The guard (US6)**

- **FR-028**: Every query and mutation MUST be classified exactly once:
  exposed, with one scope, or not exposed, with a reason. A test MUST fail
  the build for any unclassified operation and name it, as the play-pause
  surface test does. Classifying an operation is the only maintenance a new
  operation needs.
- **FR-029**: Operations about accounts, sign-in, sessions, two-factor,
  connections and their consent, administration and the operator's
  surface, invitations, memberships and roles, and deleting accounts or
  worlds MUST NOT be exposed.
- **FR-030**: Every signed-in account MAY connect an assistant while the
  operator's runtime switch is on. The switch MUST default to on on the
  hosted instance and off on self-hosted instances. Turning it off MUST
  refuse every connection's next call and the consent page.
- **FR-031**: Scopes MUST be a fixed list, kept in one place, each with a
  plain-words explanation for the consent page. The first list covers
  reading a world; writing lore; writing characters and NPCs; writing
  items and abilities; writing objectives' text; and source material.
- **FR-032**: No scope MAY expose running the table. A closed list of
  table-running operations MUST exist, and a test MUST fail the build if
  any of them carries a scope.
- **FR-033**: Running the table includes at least: taking or ending turns,
  rolling dice for play, moving or placing tokens, starting, adjudicating
  or ending combat, applying damage or conditions in play, advancing or
  switching scenes during play, starting, pausing or resuming play,
  speaking in the table's chat, settling objective progress and granting
  or revoking rewards (spec 106 FR-014, FR-038).

**Source material (US5)**

- **FR-034**: A connection with the source-material scope MUST be able to
  ask for an import link that works only for the connected person, once,
  for a short time.
- **FR-035**: Material brought in through that link MUST go through the
  existing book import, with every check, review and limit of spec 049,
  and land on the person's shelf as any other book does. The book MUST be
  read in the person's browser, as spec 049 requires; the server gains no
  way to read a file, and the assistant never handles the PDF. The link
  MUST open the import with the world the assistant named already chosen,
  and the assistant MUST be able to read what came in afterwards, as the
  person can.
- **FR-036**: An assistant MUST be able to write text material into one of
  the person's collections, as tagged content.
- **FR-037**: Shareable content MUST be called a collection everywhere in
  this feature, never a "pack" or a "bundle".

**Throughout**

- **FR-038**: Nothing in this feature MAY write, decide or act unless the
  connected person's assistant asked; ThunderForge itself runs no AI.
- **FR-039**: Each story MUST ship with its own e2e proof driven by a real
  MCP client, on a 5e world and a Roll for Shoes world, and every new page
  MUST be covered by the spec 104 layout suite in both themes and all six
  widths.
- **FR-040**: A user guide MUST exist at `docs/guides/ai-assistants.md`.
- **FR-041**: Whether an account may connect an assistant MUST be decided
  in one place, a single access gate. In version 1 the gate is the
  operator's runtime switch (FR-030); a later supporter or entitlement
  check MUST be able to replace it there without changing tools,
  consent or connections.
- **FR-042**: Storage written through assistants (text and any files
  arriving through MCP or its import links) MUST be attributable per
  account and per connection, so its cost can be measured and reported to
  the operator.

### Key Entities

- **MCP exposure**: for each query and mutation, exposed with one scope or
  not exposed with a reason; kept beside the schema and checked by test.
- **Scope**: one named permission an assistant may be given, with its
  plain-words explanation.
- **Table-running list**: the operations no scope may ever expose.
- **Assistant client**: an MCP client that registered with the instance,
  with the name it gave.
- **Connection**: one person's grant to one client: worlds, a role in
  each, scopes, when made, when last used, and whether revoked.
- **Call record**: one tool call of a connection: tool, when, outcome.
- **AI-assisted tag**: on one piece of content: the client, the person,
  and the people who edited it since.
- **World assistant capabilities**: on one world, whether players'
  assistants may connect and may write, whether Game Masters' assistants
  may connect, and whether a Game Master's assistant may write the
  character it is connected as; set by the world's Game Masters, with who
  changed them and when.
- **Access gate**: the one place that decides whether an account may
  connect an assistant; the operator's switch in version 1.
- **Import link**: a one-time, short-lived way for a connected person into
  the book import.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A new query or mutation becomes a tool with one tag and a
  restart; no tool code is written for any operation (zero hand-written
  tools in the codebase).
- **SC-002**: 100% of queries and mutations are classified; the build fails
  on any that is not.
- **SC-003**: A person with a common MCP client connects an assistant,
  through consent, in under 2 minutes, without reading anything but the
  consent page.
- **SC-004**: In an audit of every exposed read run through a player's
  connection on a world with hidden content of every kind, zero hidden
  items reach the assistant, checked by automated tests.
- **SC-005**: 100% of content written through MCP carries the tag and an
  event naming person and client; 0% of content written in the app's
  editor carries it.
- **SC-006**: A revoked connection's next call, and any call a world
  capability no longer allows, is refused within 5 seconds.
- **SC-007**: Content an assistant writes reaches other members within 2
  seconds without reload, as content written in the app does.
- **SC-008**: Zero table-running operations are reachable through MCP,
  checked by the build.
- **SC-009**: Each story passes its e2e proof on a 5e world and a Roll for
  Shoes world.
- **SC-010**: For every account, the storage written through assistants
  can be reported (total and per connection, per month), and 100% of
  content written through MCP is counted in it.
- **SC-011**: Zero deleting operations are reachable through MCP, checked
  by the build.

## Assumptions

- **Phasing.** US1 and US6 first (generated read tools and the guard,
  together, so nothing is exposed unclassified), then US2 (writes and the
  tag), US3 (consent, scopes and revocation), US4 (players), US5 (source
  material), US7 (the guide). Until US3 ships, connections exist only for
  tests and development, never on a public instance.
- **The schema is the source.** Tool names, inputs and descriptions come
  from the schema. A poor tool is fixed by improving its operation's
  description, which also improves the API for everyone.
- **Results are shaped by the generator.** A mutation or query returning an
  object needs a choice of fields; the generator makes that choice the same
  way for every tool, and the plan decides how.
- **Shared crates first.** The MCP serving side, bearer checking and the
  protected-resource discovery document exist in the shared crates
  (`mbr-mcp-http`, `mbr-auth-jwt`). The authorisation-server side (client
  registration, consent, issuing and revoking access) does not appear to
  exist there yet; the plan proposes it upstream per the project's
  contribute-back rule and keeps any local stopgap marked.
- **Sign-in is reused.** The consent page sits behind the app's ordinary
  sign-in, two-factor included; it does not add a sign-in method.
- **Limits.** Calls are limited per connection to a rate set by the
  operator, defaulting to one suited to a person's assistant working
  interactively (around 60 calls a minute, with short bursts allowed).
- **A supporter tier is a stated future direction.** The owner: "we
  eventually want to work towards a supporter tier, to offer donations and
  supporters, since adding AI will bloat storage costs considerably." It
  is out of scope for version 1. This spec leaves room for it: one access
  gate a later entitlement check replaces (FR-041), and storage written
  through assistants measured per account (FR-042, SC-010), so the cost
  is known before the tier is designed.
- **Assistants are the person's own.** ThunderForge runs, pays for and
  chooses no AI model. The client and its model are the person's choice
  and responsibility.
- **The event record is reused.** MCP writes flow mutation, adjudication,
  record, broadcast, as AGENTS.md requires, with the client added to what
  is recorded.
- **Out of scope**: a supporter tier or any payment, deletion through an
  assistant, an AI built into ThunderForge, prompts or suggestions
  shown in the app, MCP resources and prompts beyond tools, live updates
  to an assistant, anything that runs the table, detecting AI text pasted
  by hand, and tagging content written before this ships.
