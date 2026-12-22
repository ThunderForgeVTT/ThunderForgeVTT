# Feature Specification: A Person's Connections Are Theirs Alone

**Feature Branch**: `124-account-connections-hardening`

**Created**: 2026-12-20

**Status**: Draft

**Input**: Project owner, 2026-12-20, while specifying the Discord companion
(spec 123): "a connected assistant with connected image generation is all
available only to the person who's connecting their agent to it, so it's
account specific; we should harden this area in a spec to ensure someone
can't call someone else's assistant or image generator."

## Clarifications

### Session 2026-12-20

- Q: Spec 112 let administrators read any generation's prompt; may they
  still? → A: Only while handling a moderation report about that picture;
  that viewing is recorded and the person is told.
- Owner: the D&D Beyond integration is account-specific, above all because
  a person can save their D&D Beyond sign-in (session cookie) with it: that
  sign-in is used only for that person's own imports, never for anyone
  else's, including a Game Master importing that person's character.

### Session 2026-12-21

- Q: An administrator may see a prompt only while handling a moderation
  report about that picture, but no report about a generated picture
  exists (moderation cases are DMCA notices about world content). Defer,
  or never show prompts? → A: Add picture reports in spec 124 (owner,
  2026-12-21): anyone who can see an accepted generated picture may report
  it; a report is the only way an administrator reaches its prompt.

## Context

### What already exists, and is not respecified here

A person's **Connections** page (specs 114 and 118) lists what they have
connected to their own account:

- **Assistants** (specs 107, 121): an AI assistant the person authorised;
  it acts for that person only, through grants they chose, in worlds they
  chose.
- **Local AI suites** (spec 112): a generator on the person's own machine,
  paired with a key; it takes only the jobs its owner, or its owner's
  assistant, asked for (spec 112 FR-005).
- **D&D Beyond** (spec 118): the person's username and, if they add it,
  their saved sign-in, sealed so only the server can use it, for their own
  imports.
- **Discord** (spec 123, planned): the person's linked Discord account.

Each was built account-scoped. This spec adds one feature, picture reports
(US5, by the owner's decision of 2026-12-21); otherwise it proves, on every
path, that one person's connection can never be used, seen,
changed or exhausted by anyone else, and closes any path where it can. It
is the foundation spec 125 (sharing a generator with a world) relaxes on
purpose, and only by the owner's explicit choice.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Nobody else's assistant acts for me (Priority: P1)

A person's assistant acts only as that person, only with the grants they
gave it. No one else, including a Game Master of a shared world, another
assistant, or an administrator, can make it act, see its grants, use its
tokens, or revoke it, except the person themselves (and an administrator
revoking it as a security measure, recorded and told to the person).

**Why this priority**: an assistant carries a person's authority; if
anyone else can steer it, they hold that authority.

**Independent Test**: with two accounts A and B, each with an assistant: B
(and B's assistant) tries every way to act through, list, read or revoke
A's assistant connection; every attempt is refused and A's connection is
unchanged and unrevealed.

**Acceptance Scenarios**:

1. **Given** A's assistant, **When** B, B's assistant, or any world's Game
   Master asks for its grants, tokens, history or audit, **Then** they are
   refused, and the refusal does not reveal whether such an assistant
   exists.
2. **Given** a token issued to A's assistant, **When** it is presented
   with anything that names B or B's worlds beyond A's grants, **Then** it
   reaches only what A may reach and A granted.
3. **Given** an administrator, **When** they look at assistants on the
   instance, **Then** they see only what spec 107 allows (counts, client
   names, last used), never tokens or what an assistant did, and any revoke
   they make is recorded and told to the person.

---

### User Story 2 - Nobody else's generator makes my pictures (Priority: P1)

A person's local AI suite takes only that person's jobs. No one else can
send it work, see its jobs, prompts or candidates, cancel them, read its
key, or tie up its capacity, unless the owner deliberately shares it with
a world (spec 125).

**Why this priority**: it runs on the person's own hardware and power; a
stranger queuing work on it is using their machine.

**Independent Test**: with A's suite connected and B's not: B asks to
generate, B's assistant asks to generate, B tries to read, cancel, accept
or discard A's jobs and candidates, and B presents A's key from another
account: each is refused and A's suite never receives B's work.

**Acceptance Scenarios**:

1. **Given** B has no connected suite, **When** B (or B's assistant) asks
   for a picture, **Then** B is told they have no generator connected; the
   job is never offered to A's suite.
2. **Given** A's job, **When** B asks for its state, prompt, candidates or
   provenance before it is accepted, **Then** B is refused, without learning
   that it exists; after A accepts a picture, B sees it only where the
   picture is shown to them, with the provenance spec 112 allows.
3. **Given** A's key, **When** a worker presents it, **Then** it receives
   only A's jobs, whichever account is signed in elsewhere on that machine;
   a revoked key receives nothing and its running jobs end.
4. **Given** B floods requests, **When** A's suite is connected, **Then** A's
   queue and capacity are unaffected.

---

### User Story 3 - Nobody else's D&D Beyond or Discord account is used (Priority: P1)

A person's D&D Beyond sign-in and username, and their linked Discord
account, are used only for that person's own actions.

**Why this priority**: they are credentials and identities on other
services; misuse would act as the person there.

**Independent Test**: B starts a D&D Beyond import onto a character in a
world where both play; it never uses A's saved sign-in. B cannot read A's
D&D Beyond username or Discord link anywhere beyond what A has chosen to
show.

**Acceptance Scenarios**:

1. **Given** A saved a D&D Beyond sign-in, **When** anyone else, including
   the Game Master importing A's character, starts an import, **Then** A's
   sign-in is not used; only the importer's own sign-in (or none) is.
2. **Given** A linked Discord, **When** anyone asks the companion or the app
   to act as A's Discord account, **Then** it acts only for A (spec 123).
3. **Given** any of these, **When** an administrator looks, **Then** they see
   that a connection exists and its health, never the credential.

---

### User Story 4 - Every refusal is the same refusal (Priority: P2)

Whatever the path (the app, GraphQL, the assistant surface, the worker
route, the Discord companion), asking for someone else's connection gets
the same "not found" answer as asking for one that does not exist, is
recorded, and is counted.

**Why this priority**: a different answer for "exists but not yours"
would let anyone map who has what connected.

**Independent Test**: for each connection kind and path, compare the
answer for another person's id with the answer for a random id: they are
identical; both are recorded in the security audit.

**Acceptance Scenarios**:

1. **Given** another person's connection id, **When** it is asked for on any
   path, **Then** the answer is identical to a nonexistent id's.
2. **Given** repeated such attempts, **When** they pass the instance's
   threshold, **Then** they are rate-limited and the operator can see the
   count (never the target).

---

### User Story 5 - A picture is reported before its prompt is read (Priority: P2)

Anyone who can see an accepted generated picture (on a character, lore
entry, world or scene they can see) can report it, from the app or through
their assistant. Administrators see the open reports. Only from an open
report can an administrator open that picture's record with its prompt;
opening it is recorded on the report, and the person who asked for the
picture is told. Outside a report, administrators see counts only.

**Why this priority**: FR-005's one exception to "administrators never
see prompts" needs a report to hang on; without one, the exception is
either unusable or unbounded.

**Independent Test**: an administrator asks for a generation's record with
no report: refused. A player who sees the picture reports it; the
administrator sees the report, opens the record from it: the prompt shows,
the report records the viewing, and the requester has a notice. Someone
who cannot see the picture reporting it gets the same answer as for a
random id.

**Acceptance Scenarios**:

1. **Given** an accepted generated picture B can see, **When** B reports it
   with a reason, **Then** an open report names the picture; a second
   report while it is open joins the same report.
2. **Given** a picture B cannot see (or a random id), **When** B reports it,
   **Then** the answer is the same "no such picture" either way, and
   nothing is recorded on the picture.
3. **Given** an open report, **When** an administrator opens its record,
   **Then** they see the prompt, a "prompt viewed" event naming them is
   added to the report, and the requester gets an account notice saying
   their picture's description was read while handling a report.
4. **Given** no open report on a picture (none, or closed), **When** an
   administrator asks for its record, **Then** it is refused; the
   generations list shows counts by world, outcome and day only.
5. **Given** an administrator who is also a picture's Game Master,
   **When** they read its provenance as Game Master, **Then** they see what
   any Game Master sees; being an administrator adds nothing.

---

### Edge Cases

- A person deletes their account: every connection goes with it; a worker
  holding its key is refused at once; tokens stop working at once.
- A person is removed from a world: their assistant's reach into that
  world ends at once, whatever its grants said.
- Two accounts on one machine: a worker acts for its key's owner only, not
  for whoever is signed in to the browser.
- A Game Master acting on a player's character (spec 048 imports, spec 120
  edits): they use their own connections, never the player's.
- An administrator impersonation or support tool (if any exists or is
  added) MUST NOT reach a person's connections.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every account connection (assistant, local AI suite and its
  key, D&D Beyond identity and sign-in, Discord link, and any future kind)
  MUST be usable only for its owner's own actions, unless the owner shares
  it under a spec that says so (spec 125).
  *Spec 125 FR-002 (ADR-127) is that spec: a shared generator takes the
  jobs members ask through a live share, and nothing else widens.*
- **FR-002**: Every path that reads, uses, changes or revokes a connection
  (app pages, GraphQL fields, assistant tools, worker routes, the Discord
  companion's requests) MUST check the connection's owner against the
  person acting, on the server, at the moment of the action.
- **FR-003**: Asking for another person's connection, or anything that
  belongs to it (jobs, prompts, candidates, grants, audit, tokens), MUST be
  answered exactly as for one that does not exist, and MUST be recorded in
  the security audit and counted.
- **FR-004**: Work asked for by one person MUST never be offered to another
  person's generator; capacity and queues MUST be per owner.
- **FR-005**: Administrators MUST see only a connection's existence,
  kind, health and counts, never its credentials, prompts or what it did,
  with one exception: while handling a moderation report about a generated
  picture, they may see that picture's prompt, and that viewing MUST be
  recorded and the person told;
  an administrator's security revoke MUST be recorded and told to the
  person.
- **FR-005a**: A saved D&D Beyond sign-in MUST be used only for imports its
  owner starts, and MUST never be readable, exportable or usable by anyone
  else (a Game Master importing the person's character, an administrator,
  or the person's own assistant beyond starting their own imports).
- **FR-006**: Removing a person from a world, revoking a connection, or
  deleting an account MUST end the connection's reach at once on every path.
- **FR-007**: Each connection kind MUST have adversarial tests proving
  FR-001 to FR-006 on every path that exists for it, run with the server's
  test suite; a new connection kind MUST NOT ship without them.
- **FR-008**: Any path found that breaks FR-001 to FR-006 MUST be fixed in
  this spec, with a test that failed before the fix.
- **FR-009**: Anyone who can see an accepted generated picture MUST be able
  to report it, with a reason, from wherever the app marks it as generated
  and through their assistant, under the same checks. Reporting a picture
  they cannot see MUST be answered as for a random id. While a picture has
  an open report, further reports join it.
- **FR-010**: An administrator MUST be able to list open picture reports,
  open a reported picture's record (prompt included) only from its open
  report, and close the report. Each opening MUST be recorded on the report
  (who, when) and MUST send the person who asked for the picture an
  account notice; for a copied picture, the person who asked for the
  original.
- **FR-011**: Outside a report, administrators MUST see generations only as
  counts by world, outcome and day; being an administrator MUST NOT reveal
  a generation's record on any other path (provenance included).
- **FR-012** (Constitution VIII): reporting is both an app action and an
  assistant tool. Handling reports is an administrator's app page and
  GraphQL only, with no assistant tool, as for every administrator field
  today (intended exception).

### Key Entities

- **Account connection**: anything a person has connected to their own
  account; its owner, kind, health, and what it may reach.
- **Connection path**: a way a connection is read, used, changed or
  revoked; the unit of the audit and its tests.
- **Picture report**: an open or closed report about one accepted
  generated picture; its events (reported with a reason, prompt viewed,
  closed), each with who and when.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For every connection kind and every path, a test as another
  person, as another person's assistant, and as an administrator is
  refused; 0 paths remain untested.
- **SC-002**: The answer for another person's connection and for a random id
  is identical on 100% of paths.
- **SC-003**: 0 jobs asked for by one person reach another's generator in a
  run of mixed accounts and assistants.
- **SC-004**: Revoking or deleting ends every use within 1 second on every
  path.
- **SC-005**: 0 paths show an administrator a prompt without an open report
  on that picture; 100% of report openings are recorded and told.

## Assumptions

- The audit covers what exists when this spec runs (assistants, local AI
  suites, D&D Beyond, and spec 123's Discord link if it has landed);
  later kinds inherit FR-007.
- Spec 125's sharing relaxes FR-001 for a generator, only for the worlds
  its owner chose, and is specified there; until then, no sharing exists.
- Findings that need a design change beyond a fix are raised to the owner
  rather than decided here; picture reports (US5) were added by the owner's
  decision of 2026-12-21.
- Reporting through an assistant uses the `world:read` scope: it reads a
  picture the person can see and tells administrators, and changes nothing
  in the world.
- Closing a report records only that it was closed. Removing the picture or
  acting on the account uses the tools that exist.
