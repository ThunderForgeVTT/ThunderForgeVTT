# Feature Specification: Assistant surface hardening

**Feature Branch**: `121-assistant-surface-hardening`

**Created**: 2026-12-19

**Status**: Draft

**Input**: User description: "Spec 121: close the eight gaps (G1-G8) in the assistant (MCP) to GraphQL bridge listed in docs/architecture/assistants-mcp-graphql.md 'Gaps': destructive hints on removals, instructions worded from granted scopes, leak sweep over every query tool under every scope plus write answers, MCP-level tests for account-scoped tools, a closed list of resolver branches on McpCall/reading_as, honesty test for ids that reach nothing and a table of JSON arguments, auditing refusals before the executor, and a rate limiter that fails closed and prunes idle buckets."

## Context

An AI assistant reaches ThunderForge through its MCP endpoint. Each tool is a GraphQL
field run as the person who connected the assistant. The architecture document
(`docs/architecture/assistants-mcp-graphql.md`) lists eight gaps, G1 to G8, where a guard
is missing or weaker than it should be. This spec closes all eight. Each gap gets a guard
test first, and the test has to fail on today's code where the gap is a defect. Where the
gap is only missing coverage, the test may pass on today's code; it must still be able to
fail.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An assistant is told the truth about what it may do (Priority: P1)

A person connects an assistant and grants it some scopes. The assistant's client reads
each tool's hints to decide whether to ask the person before calling a tool, and the
assistant reads the greeting to learn what it may do. Today every removal tool says it is
not destructive, and every connection is told "You cannot delete anything", even one
that was granted `content:delete`.

**Why this priority**: A wrong hint lets a client delete without asking the person. A
wrong greeting misleads the assistant. Both are wrong for every connection today.

**Independent Test**: List the tools and read their hints. Greet a connection with and
without `content:delete` and read the text.

**Acceptance Scenarios**:

1. **Given** the served tool list, **When** a client reads the hints, **Then** every
   removal tool (scope `content:delete`) and every other tool that throws away something
   the person cannot get back says it is destructive, every other write says it is not,
   and every read says it is read-only.
2. **Given** a connection without `content:delete`, **When** it is greeted, **Then** it
   is told it cannot delete anything.
3. **Given** a connection with `content:delete`, **When** it is greeted, **Then** it is
   not told it cannot delete. It is told it may remove what that scope covers, and that it
   should ask the person first.

---

### User Story 2 - Every call is accounted for (Priority: P1)

An operator or the person reviews what an assistant did. ADR-121 says every call is
audited, refused or not. Today a call to a tool outside the grant, to a tool that does not
exist, or with arguments the tool cannot take is refused before the auditing step, so it
leaves no record.

**Why this priority**: These refusals are the ones that show an assistant probing past
its grant, and those are the ones the record is for.

**Independent Test**: Over HTTP, call a tool outside the connection's grant and find a
`refused` audit row for it.

**Acceptance Scenarios**:

1. **Given** a connection granted only `world:read`, **When** it calls a removal tool,
   **Then** it gets the same `unknown tool` answer as before, and one audit row records the
   call as `refused`.
2. **Given** any connection, **When** it calls a tool name that does not exist, or a real
   tool with an argument the tool does not take, **Then** the call is refused as before and
   a `refused` row is recorded, with the name cut to a bounded length.

---

### User Story 3 - The rate limit holds under failure and over time (Priority: P2)

The per-connection rate limit protects the instance. Today, if its internal lock is
poisoned, every call is let through. Its memory also grows by one entry for every
connection ever seen, for as long as the process runs.

**Why this priority**: The first is a guard that opens when it breaks. The second is
slow, unbounded memory growth on a long-lived server.

**Independent Test**: Unit tests on the limiter alone.

**Acceptance Scenarios**:

1. **Given** a limiter whose lock was poisoned, **When** a call is checked, **Then** it is
   refused, and the limiter keeps working afterwards.
2. **Given** many connections that last called long enough ago that their allowance is
   full again, **When** a new connection calls, **Then** the idle entries are forgotten.
   This changes no answer, because a full allowance and a forgotten one are the same.

---

### User Story 4 - No assistant reads what its person may not (Priority: P2)

A player's assistant, or a Game Master's assistant acting as their character, must never
learn what only the Game Master sees. Today the leak sweep calls only the `world:read`
tools. It does not call the reads that sit under write scopes, which include the only
tool with an expanded selection. It does not check what write tools answer either.

**Why this priority**: These are untested paths through which hidden content could
reach a player. Today's code may already be safe, but nothing proves it.

**Independent Test**: The leak sweep, run with every scope granted and players allowed to
write.

**Acceptance Scenarios**:

1. **Given** a world with hidden content and a player's connection holding every scope,
   **When** every query tool and every write tool is called with ids that lead to the
   hidden content, **Then** no answer or error names any hidden content, by title or by id.
2. **Given** the same world, **When** a Game Master's connection acting as their character
   runs the same sweep, **Then** the same holds.
3. **Given** the sweep, **When** it finishes, **Then** every query tool in the schema was
   called at least once. A new read under any scope joins the sweep without anyone adding
   it.

---

### User Story 5 - Ids outside a world, and ids that rely on the resolver, are proven confined (Priority: P2)

Some tools reach no world: the assistant's own worlds, a person's compendiums and
collections, and the person filter on staged content. Some ids are let through the reach
check because the resolver confines them to the world it is also given. Values inside
free-form JSON arguments are checked only when their key looks like an id. All of these
rely on the resolver, and no test at the MCP level proves it for most of them.

**Why this priority**: These are the reach check's known blind spots. Each needs a test
at the MCP level and a reason on record.

**Independent Test**: MCP-level calls with another person's or another world's ids. A
surface test lists every JSON argument of every tool.

**Acceptance Scenarios**:

1. **Given** another person's compendium and collection, **When** an assistant reads the
   compendium, lists its entries or writes into the collection, **Then** it gets nothing
   back, or is refused, and nothing is written.
2. **Given** a person who runs two worlds and granted one, **When** their assistant asks
   for its worlds, **Then** only the granted world is listed.
3. **Given** a player's connection, **When** it filters staged content by another
   player's id, **Then** it gets none of the other player's pieces.
4. **Given** each id the reach tables say "reaches nothing", **When** it is sent with an
   id from another world and the granted `worldId`, **Then** the answer holds nothing from
   the other world. The test fails if a new id is added to those tables without a case.
5. **Given** the schema, **When** a tagged tool takes a JSON argument (at the top level or
   inside an input), **Then** it must be listed in the surface tables with the reason it
   cannot carry an id that reaches a world. An unlisted one fails a test, and so does a
   listed one that no longer exists.

---

### User Story 6 - Assistant-only branches in resolvers are a closed, reasoned list (Priority: P3)

Some resolvers act differently when an assistant calls them, by checking the assistant
call marker or the "reading as a character" scope. All of them narrow access or
attribute a write today. Nothing would stop a new one from widening access.

**Why this priority**: This is a review guard. It changes no behaviour, but it makes the
fifth way an assistant can differ from the app visible and on record.

**Independent Test**: A source scan that fails on a branch not on the list.

**Acceptance Scenarios**:

1. **Given** the source tree, **When** a new file or line branches on the assistant
   marker or the character-reading scope, **Then** a test fails until the site is listed
   with its reason.
2. **Given** ADR-121's note of 2026-12-19 and the architecture document, **When** they
   are read, **Then** both name this fifth place, and the ADR's account of the order of
   checks matches the code.

---

### User Story 7 - The Game Master's assistant adopts staged content when asked (Priority: P2)

*Added 2026-12-19 by the owner's explicit decision ("add the adopt tool for my GM
connection").* When a player imports a character, the spells, features and gear it brings
wait in the world's staged-content queue until the Game Master adopts them. Spec 119 gave
assistants read access to that queue and kept the decisions in the app. A Game Master who
works through their assistant now wants to say "adopt what Aria brought" and have it done.

**Why this priority**: The owner asked for it. It is the one new capability in this spec,
and every guard above applies to it.

**Independent Test**: MCP-level calls to the two adopt tools under each kind of connection.

**Acceptance Scenarios**:

1. **Given** a Game Master's own connection with the items scope, **When** its assistant
   adopts one staged piece, **Then** the piece becomes world content, the character that
   brought it now uses the world's row, the call is audited `ok`, and the adoption is marked
   AI-assisted.
2. **Given** the same connection, **When** it adopts everything one player has pending,
   **Then** every piece pending at that moment is adopted, a declined piece and another
   player's pieces are not, and a piece staged afterwards stays pending.
3. **Given** a player's connection (a Trusted Player included), a Game Master's connection
   acting as one of their characters, a Game Master's connection without the items scope,
   or a Game Master's connection to another world, **When** it tries either adopt tool,
   **Then** it is refused and nothing is adopted.
4. **Given** a world whose Game Master has turned off "Game Masters connecting", **When** a
   Game Master's assistant tries to adopt there, **Then** it is refused.
5. **Given** the tool list, **When** a client reads the adopt tools, **Then** neither is
   hinted destructive. Each description says it adopts what the Game Master asks for, so
   nothing suggests the assistant decides what to adopt (ADR-051).

### Edge Cases

- A tool name sent by a client may be very long or hostile. The audit stores at most a
  bounded prefix of it.
- A refusal before the executor on a request with no connection attached records nothing,
  because there is no connection to record it against. The door already refuses such a
  request.
- Pruning runs only when a new connection's entry is added, so a busy connection's
  allowance is never reset.
- The leak sweep's writes change its own fixture. Reads run first, so a write cannot hide
  a leak from a read.
- Tools that need a local AI suite or an outside service answer with an error in the
  sweep. An error is checked for hidden content like any other answer.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (G1)**: Every tool under `content:delete`, and every tool listed as discarding
  something the person cannot get back, MUST say it is destructive. Every other write MUST
  say it is not destructive, and every read MUST say it is read-only. The service declares
  which tools are destructive, and the generic tool crate MUST NOT know any scope names.
- **FR-002 (G1)**: A surface test MUST fail when a `content:delete` tool is not marked
  destructive, when a read is, or when a destructive write is not listed.
- **FR-003 (G2)**: The greeting MUST be worded from the granted scopes. Without
  `content:delete` it says the assistant cannot delete anything. With it, it says what may
  be removed and that the assistant should ask the person first. The sentence about running
  the table is unchanged.
- **FR-004 (G7)**: A call refused before the executor (a tool that is unknown or outside
  the grant, or arguments that cannot be built into a request) MUST leave one audit row with
  outcome `refused`, its connection, and the tool name as sent, cut to at most 100
  characters. The answer to the caller MUST NOT change.
- **FR-005 (G7)**: An HTTP-level test MUST call `/mcp` with a tool outside the grant and
  find the `refused` row.
- **FR-006 (G8)**: The rate limiter MUST refuse a call when its lock is poisoned, and MUST
  recover so that later calls are judged normally.
- **FR-007 (G8)**: The rate limiter MUST forget entries whose allowance has refilled
  completely, at least whenever it adds a new entry. Its memory is then bounded by the
  connections active within one refill period.
- **FR-008 (G3)**: The leak sweep MUST call every query tool, under every scope, with every
  scope granted and the world's players-write and Game Master's-character-write
  capabilities on. It MUST also call every write tool and check each answer and error for
  hidden titles and ids. It MUST assert that every query tool was called.
- **FR-009 (G4)**: MCP-level tests MUST show that `compendium`, `compendiumEntries` and
  `writeShelfCollectionEntry` give nothing, or refuse, for another person's compendium or
  collection; that `assistantWorlds` lists only the granted worlds; and that
  `stagedContent` with another player's id gives a player none of that player's pieces.
- **FR-010 (G6)**: An MCP-level test MUST send, for every entry in the reach tables of
  ids that reach nothing, another world's id beside the granted world, and find nothing of
  the other world in the answer. A new entry without a case MUST fail the test.
- **FR-011 (G6)**: The surface tables MUST list every JSON-typed argument or input field
  of a tagged tool, with a reason. A test MUST fail on an unlisted one or a stale one.
- **FR-012 (G5)**: A closed list MUST name every source file that branches on the
  assistant call marker or the character-reading scope, with how many such lines it has and
  why. A test MUST fail when the scan disagrees with the list.
- **FR-013 (G5)**: ADR-121's 2026-12-19 note and the architecture document MUST name
  the fifth difference. The ADR MUST gain a dated note that the scope is checked before
  the executor's switch and rate checks, without rewriting its Decision text.
- **FR-014**: The architecture document's Gaps section MUST mark each gap closed and name
  its guarding test.
- **FR-015**: Apart from the two adopt tools (FR-016), the tool count MUST stay as it was,
  so 170 becomes 172. No legitimate caller's answers may change, except for the corrected
  hints and greeting.
- **FR-016 (US7)**: `adoptStagedContent(id)` and `adoptAllStagedContent(worldId,
  playerId)` MUST be assistant tools under `items:write`. `declineStagedContent` and
  `revisitStagedContent` stay app-only.
- **FR-017 (US7)**: Only a connection granted as Game Master, by someone who still runs
  the world, may call them, and only while the world allows Game Masters' assistants. Every
  other connection MUST be refused before the resolver runs. That includes a player's, a
  Trusted Player's, and a Game Master's acting as a character.
- **FR-018 (US7)**: The staged piece's `id` MUST map to its world in the reach check, so a
  Game Master of one world cannot adopt from another. The honesty test MUST cover both
  tools.
- **FR-019 (US7)**: Each piece an assistant adopts MUST be marked AI-assisted, as the
  ability or item it became, with the call audited as for any tool.
- **FR-020 (US7)**: The tool descriptions MUST say the tool adopts what the Game Master
  asks for. `docs/guides/dndbeyond-import.md` and the architecture document MUST say that a
  Game Master can ask their assistant to adopt.

### Key Entities

- **Destructive list**: the service's rule that marks a tool destructive. It covers the
  `content:delete` scope and a short named list of other writes that throw something
  away, each with a reason.
- **JSON argument table**: each tagged tool's JSON-typed argument path, with the reason
  it carries no reaching id.
- **Branch-site list**: each source file that branches for assistants, with how many
  such lines it has and why.
- **Audit row**: an existing record: connection, tool, outcome, duration and byte counts.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of removal tools are marked destructive, and 0 reads are.
- **SC-002**: 0 connections granted `content:delete` are told they cannot delete.
- **SC-003**: Every call refused before the executor leaves exactly one audit row,
  where before it left 0.
- **SC-004**: The rate limiter refuses 100% of calls checked while its lock is poisoned,
  and holds no entry for a connection idle longer than one refill period once a new
  connection calls.
- **SC-005**: The leak sweep covers 100% of query tools under every scope (before, only
  the `world:read` ones), and every write tool, with 0 leaks.
- **SC-006**: Every account-scoped tool, and every id that reaches nothing, has at least
  one MCP-level test.
- **SC-007**: Adding a JSON argument, an assistant branch or a "reaches nothing" id
  without listing it fails a test.
- **SC-008**: A Game Master's assistant adopts a player's pending pieces in one request,
  and 0 other kinds of connection can.


## Assumptions

- **Destructive rule**: destructive means the tool removes something or throws away
  something the person cannot get back. That covers every `content:delete` tool, plus
  `discardGeneratedImage` (it throws a finished picture away) and `cancelImageGeneration`
  (it stops a picture in the making, which is lost). `cancelDndBeyondImport` is not
  destructive, because running the import again gives the same result. Edits that keep
  revisions, such as lore edits and restores, are not destructive.
- **How the rule is declared**: the generic crate gains a way for the service to mark
  tools destructive (a predicate applied when the surface is built). The `@mcp` directive
  is unchanged, so no resolver's tag changes.
- **Greeting wording**: only the delete sentence depends on the scopes. A read-only
  connection already learns its limits from the tools it is offered.
- **Poisoned lock**: the call that finds the lock poisoned is refused, then the poison is
  cleared and the buckets are kept. Refusing every call on that process forever would
  turn one panic into an outage.
- **Unknown tool names in the audit**: the name sent is recorded, cut to 100 characters,
  so a probe is visible. The arguments are never recorded, as before.
- **Where the audit hook lives**: the generic tool server reports refusals to the executor
  through a default no-op method on the executor trait. Other users of the crate are
  unaffected.
- **Leak sweep writes**: write tools are called with generated arguments. Many will be
  refused or fail validation, and that is fine. The check is that no answer or error says
  anything hidden.
- **Coverage gaps G3, G4 and G6**: these may pass on today's code. They are recorded as
  passing on first run, and each has a self-check (all query tools called, every table
  entry has a case) that does fail on today's tests.
- **Adopt scope (US7)**: `items:write` ("write and edit items and abilities"). An
  adopted piece becomes a world ability or item, which is what that scope already writes.
  `characters:write` was considered and rejected: the actor is not what changes.
- **Decline and revisit stay app-only (US7)**: declining keeps a player's contribution out
  of play. That is a judgement about a person's work, and the owner asked only for adopt.
  Revisit can also lead to adoption, so it stays with decline.
- **GM-only is enforced in the gate (US7)**: the resolver lets a Trusted Player adopt in
  the app. For assistants, the owner asked for the Game Master's connection only, so a
  closed list of Game-Master-only tools in the reach check refuses every other connection.
  This narrows; it never widens.
- **AI-assisted marking (US7)**: the adopt tools declare no single `writes` kind, because
  a piece becomes either an ability or an item. The resolver marks each adopted piece
  itself when an assistant calls, as lore relationships do. That is a new branch site,
  listed in the closed list.
- No new dependency is needed.
