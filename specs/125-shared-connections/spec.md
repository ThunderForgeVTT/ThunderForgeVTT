# Feature Specification: Sharing a Connection With a World

**Feature Branch**: `125-shared-connections`

**Created**: 2026-12-20

**Status**: Draft

**Input**: Project owner, 2026-12-20: "I do want the option in the account
connections page that the user can expose their image generator or assistant
to the world, optionally, so a GM could share an image generator server with
their game, allowing all players to ask for image generations; this would
have to be its own pretty big spec." Then, answering questions the same day:
the image generator first, built so later kinds of connection (an AI
writer, say) can be shared the same way without planning them now; the
sharer chooses per world whether requests run at once or wait for approval;
the sharer may set a per-player daily cap, what players may target, that
their own jobs go first, and pause sharing; any member of a world may share,
and the Game Master may turn sharing off for their world.

## Clarifications

### Session 2026-12-20

- Q: What does sharing an assistant mean, given assistants connect in to
  ThunderForge? → A: The image generator is the first and only kind shared
  in this spec; the sharing is built as a facility other kinds can use
  later, with no other kind planned now.
- Q: Run at once or wait for approval? → A: The sharer chooses per world.
- Q: What limits? → A: A per-player daily cap, what players may target,
  the sharer's own jobs first, and pausing.
- Q: Who may share? → A: Any member of the world; the Game Master may turn
  sharing off in their world.

### Session 2026-12-21

- Q: The sharer's computer necessarily receives the asker's description to
  draw it (research OD1); how does FR-050 hold? → A: Narrow it and tell.
  The sharer never sees other members' descriptions in ThunderForge (the
  app and their assistant), except requests awaiting their approval; the
  Generate dialog tells the asker when a shared generator is chosen ("Made
  on {sharer}'s computer, which receives your description to draw it.").
  Clearing ComfyUI's history is a later local AI suite change, out of scope.

## Context

### What already exists, and is not respecified here

- **Spec 112** (*Image generation*): a person runs the local AI suite on
  their own hardware, pairs it to their account, and generates pictures
  (portraits, tokens, lore, world and scene art) that they accept or discard;
  every picture records how it was made. Spec 112 FR-005 says a worker takes
  only its owner's jobs and "there MUST be no shared or administrator
  worker". **This spec amends that rule by the owner's decision**: a
  generator may also take jobs from the worlds its owner shared it with,
  and only those.
- **Spec 114/118** (*Connections page*): where a person's connections live.
- **Spec 124** (*A person's connections are theirs alone*): proves that no
  one can use another's connection. This spec is the single, deliberate
  exception, and every path it opens must keep spec 124's guarantees for
  everything not shared.
- **Constitution**: never an AI Game Master (a shared generator makes
  pictures people ask for; it decides nothing at the table); principle VIII
  (everything here has an app path and an assistant path).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A Game Master shares their generator with their game (Priority: P1)

On their account's Connections page, a person picks one of their connected
generators and shares it with a world they are a member of, choosing how
requests run (at once, or waiting for their approval) and the limits. The
world's members now see that a generator is shared with the world, by whom,
and can ask it for pictures.

**Why this priority**: it is the feature: a table where one person has the
hardware and everyone gets portraits.

**Independent Test**: A shares a generator with world W, "run at once";
player B in W (with no generator of their own) asks for a portrait of
their character; it runs on A's generator; B accepts it; A's own
Connections page shows the job as one of W's shared jobs, without B's
candidates being A's to accept.

**Acceptance Scenarios**:

1. **Given** a person with a connected generator, **When** they open its
   entry on their Connections page, **Then** they can share it with any
   world they are a member of in which sharing is allowed, and see every
   world it is shared with.
2. **Given** a generator shared with W, **When** a member of W asks for a
   picture they may ask for (spec 112's rules for what they may change),
   **Then** they can pick the shared generator (or their own, if they have
   one), and the request goes to it.
3. **Given** the world's members, **When** they look at the world, **Then**
   they see which generators are shared with it, by whom, and whether each
   is online, paused or at its limit for them today.
4. **Given** a shared job, **When** it finishes, **Then** the person who
   asked accepts or discards it, exactly as their own job; the sharer does
   not see the candidates of a job they did not ask for; when approval is
   needed (US2) they see only its prompt and target, to decide (FR-013).
5. **Given** a picture made on a shared generator, **When** anyone allowed
   looks at its provenance, **Then** it names the person who asked and that
   it was made on a generator shared by the sharer.

---

### User Story 2 - The sharer approves requests (Priority: P1)

When the sharer chose "waits for approval" for a world, each request from
someone else in that world waits until the sharer approves or declines it;
the sharer sees who asked, for what, and the prompt, and decides.

**Why this priority**: the sharer's hardware and the pictures it produces
in their name; they need to be able to say no.

**Independent Test**: A shares with W, "waits for approval"; B asks; A sees
the request on their Connections page and through their assistant;
approving runs it; declining tells B, with A's optional reason.

**Acceptance Scenarios**:

1. **Given** approval is needed, **When** B asks, **Then** B's request shows
   as waiting for A, and A is told.
2. **Given** a waiting request, **When** A approves it, **Then** it runs as in
   US1; **When** A declines it, **Then** B is told, and it counts against no
   limit.
3. **Given** a waiting request, **When** 24 hours pass without a decision,
   **Then** it lapses and B is told.
4. **Given** A switches the world from "waits" to "at once", **When** it
   changes, **Then** waiting requests stay waiting for A's decision; new
   ones run at once.

---

### User Story 3 - The sharer sets limits (Priority: P2)

For each world they share with, the sharer sets how many pictures each
member may ask for per day, what they may target (their own character's
portrait and token only, or also lore entries, the world and scenes they
may edit), and whether the sharer's own jobs always go ahead of shared
ones.

**Why this priority**: a shared generator without limits is one busy player
away from unusable for everyone.

**Independent Test**: cap 3 a day, own character only, sharer first: B's
fourth request today is refused with when it resets; B's request for a lore
entry is refused; while A's own job is queued, shared jobs wait behind it.

**Acceptance Scenarios**:

1. **Given** a per-member daily cap, **When** a member reaches it, **Then**
   further requests that day are refused, saying when it resets; the sharer
   is never capped on their own generator.
2. **Given** targets limited to a member's own characters, **When** they ask
   for anything else, **Then** they are refused, naming what they may ask
   for.
3. **Given** "sharer first", **When** the sharer's own job is waiting,
   **Then** it runs before any shared job that has not started; a running
   job is never interrupted for it.
4. **Given** several members asking, **When** the generator is busy, **Then**
   shared jobs run in the order they were admitted, taking turns between
   members so one member's batch does not hold everyone else back.

---

### User Story 4 - The sharer pauses or stops sharing (Priority: P2)

The sharer pauses sharing with a world (requests are refused, saying it is
paused, until they resume) or stops sharing (the world no longer sees it).
Unpairing or revoking the generator stops all its sharing.

**Why this priority**: the sharer needs their machine back on their own
terms.

**Independent Test**: pause sharing with W: B's next request is refused as
paused; resume: it works. Stop sharing: W no longer lists the generator;
B's queued, not-yet-started jobs end as stopped and B is told.

**Acceptance Scenarios**:

1. **Given** sharing is paused, **When** a member asks, **Then** they are
   refused, told it is paused; jobs already running finish.
2. **Given** sharing stops, **When** it stops, **Then** queued shared jobs
   from that world end as "sharing stopped" and their askers are told;
   running ones finish and can still be accepted.
3. **Given** the generator's key is revoked or the sharer's account is
   deleted, **When** that happens, **Then** every share of it ends as in
   scenario 2.
4. **Given** the sharer leaves or is removed from the world, **When** that
   happens, **Then** their share with that world ends as in scenario 2.

---

### User Story 5 - The Game Master decides whether sharing is allowed (Priority: P2)

A world's Game Master may turn sharing off for their world (it is on by
default), see who shares what with it, and stop any member's share with
their world.

**Why this priority**: what generators the table uses is part of how the
Game Master runs their table.

**Independent Test**: the Game Master turns sharing off: members' shares
with that world stop as in US4 scenario 2, and members cannot share with it
until it is turned back on.

**Acceptance Scenarios**:

1. **Given** sharing is off in a world, **When** a member tries to share with
   it, **Then** they are refused and told the Game Master turned it off.
2. **Given** a member shares with the world, **When** the Game Master stops
   that share, **Then** it stops as in US4 scenario 2 and the sharer is
   told.

---

### User Story 6 - Room for other kinds of connection (Priority: P3)

Sharing is built as a facility of the Connections page, not of image
generation alone, so that a later kind of connection can be made shareable
by declaring what sharing means for it (who may ask, what limits apply,
whether approval is possible) without reworking sharing itself.

**Why this priority**: the owner wants the facility in place for later
integration ideas, without planning any now.

**Independent Test**: a test-only connection kind declared shareable
appears with the share controls on the Connections page, and its requests
pass through the same limits, approval, pause and stop rules, with no
change to the sharing code beyond its declaration.

**Acceptance Scenarios**:

1. **Given** a connection kind that does not declare itself shareable,
   **When** its owner looks at it, **Then** no share control is shown and no
   path can share it.
2. **Given** a kind declared shareable, **When** it is shared, **Then** the
   rules of US1 to US5 apply to it as written for the generator.

---

### Edge Cases

- The sharer's generator is offline: members see it offline; requests are
  admitted and wait, or are refused, as spec 112 does for the owner (same
  rule for both), and waiting ones lapse after spec 112's time.
- Two shared generators in one world: the asker chooses; their last choice
  is remembered.
- A member who has their own generator: they choose; their own is the
  default.
- The sharer is a player and the asker is the Game Master: the same rules;
  the Game Master is a member like any other for the sharer's limits.
- A request would reveal something hidden (a lore entry a player cannot
  see): refused by spec 112's existing rules before it reaches any
  generator.
- The world is paused (play pause): requests are refused as all writes are.
- A prompt the sharer would not want run: with "at once" it runs; the
  sharer's tools are approval, limits, pause and stop, and every picture's
  provenance names who asked.

## Requirements *(mandatory)*

### Functional Requirements

**Sharing**

- **FR-001**: A person MUST be able to share any of their connected
  generators with any world they are a member of where sharing is allowed,
  from their account's Connections page and through their own assistant,
  and to see, change, pause and stop each share.
- **FR-002**: A generator MUST take only its owner's jobs and the jobs of
  members of worlds it is currently shared with, asked in those worlds,
  within the share's rules. This amends spec 112 FR-005 and is the only
  exception to spec 124 FR-001.
- **FR-003**: Each share MUST have: how requests run (at once, or waiting
  for the sharer's approval), a per-member daily cap (optional), what
  members may target (their own characters only, or everything spec 112
  lets them change), whether the sharer's own jobs go first, and whether it
  is paused.
- **FR-004**: The world's members MUST see each generator shared with the
  world, by whom, and its state for them (online, offline, paused, at
  their limit today).

**Requests**

- **FR-010**: A member asking for a picture MUST be able to choose a shared
  generator (or their own), and every rule of spec 112 about what they may
  ask for MUST still apply before the share's rules.
- **FR-011**: The share's rules MUST be enforced by the server when it
  admits a request, whatever path it was asked from (app, assistant).
- **FR-012**: With approval needed, a request MUST wait for the sharer, who
  sees who asked, the target and the prompt, and approves or declines (with
  an optional reason) on their Connections page or through their
  assistant; it lapses after 24 hours.
- **FR-013**: The person who asked MUST be the one who accepts or discards
  the result; the sharer MUST NOT see a shared job's candidates, except a
  request awaiting their approval (and then only its prompt and target).
- **FR-014**: Shared jobs MUST queue fairly between members (taking turns),
  and behind the sharer's own jobs when the sharer chose so; a running job
  MUST never be interrupted.
- **FR-015**: Every picture made on a shared generator MUST record in its
  provenance who asked and that it was made on a generator shared by the
  sharer.

**Ending a share**

- **FR-020**: Pausing MUST refuse new requests while letting running jobs
  finish. Stopping a share, revoking the generator's key, deleting the
  sharer's account, the sharer leaving the world, or the Game Master
  stopping the share or turning sharing off MUST end queued shared jobs
  from that world with a reason the askers are told, and let running ones
  finish.

**The Game Master**

- **FR-030**: Sharing MUST be allowed in a world by default; its Game Master
  MUST be able to turn it off and on, see every share with their world, and
  stop any of them; with it off, no one can share with the world.

**Extensible sharing**

- **FR-040**: Sharing MUST be a facility of the Connections page that a
  connection kind opts into by declaring what sharing means for it; only
  the generator opts in by this spec. A kind that does not opt in MUST NOT
  be shareable on any path.
- **FR-041**: Any later shareable kind MUST keep spec 124's guarantees for
  everything not shared, respect never-an-AI-Game-Master, and come with its
  own spec.

**Privacy, parity and telemetry**

- **FR-050**: The sharer MUST NOT see other members' prompts in
  ThunderForge (the app and their assistant) except for requests awaiting
  their approval; members MUST NOT see each other's prompts or candidates
  beyond what spec 112 already shows. When the asker chooses a shared
  generator, the Generate dialog MUST tell them: "Made on {sharer}'s
  computer, which receives your description to draw it." What the sharer's
  own computer keeps (ComfyUI's prompt history) is outside ThunderForge and
  out of scope here.
- **FR-051**: Everything in this spec MUST be doable in the app and through
  the person's own assistant (Constitution VIII), with the same checks.
- **FR-052**: Telemetry MUST count shares, shared requests and their
  outcomes by fixed reason only (Constitution VII), never a world, person or
  prompt.

### Key Entities

- **Share**: a connection (a generator), the world it is shared with, the
  sharer, and its rules: run mode, daily cap, targets, sharer-first, paused.
- **Shared request**: a picture request admitted through a share: who asked,
  in which world, the share, its approval state if any.
- **Shareable kind**: a connection kind's declaration of what sharing means
  for it.
- **World sharing setting**: whether members may share with the world.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A Game Master can share a generator with their world in under
  1 minute, and a player with no generator can get a portrait of their
  character from it in under 2 minutes plus generation time.
- **SC-002**: 0 jobs reach a generator from anyone outside its owner and the
  members of worlds it is shared with, in those worlds (spec 124's tests,
  extended).
- **SC-003**: 0 requests get past a cap, target limit, pause or stop.
- **SC-004**: The sharer's own job waits behind no shared job that had not
  started when "sharer first" is on.
- **SC-005**: With five members asking at once, no member waits behind more
  than one job of each other member.

## Assumptions

- Sharing a generator does not share its key, its connection or its
  settings: members never see or hold anything that would let them use it
  outside the share.
- The sharer's daily cap counts accepted and discarded results alike; a
  declined or lapsed request counts nothing.
- Targets "everything spec 112 lets them change" means a member never gets
  more than they could change in the world anyway.
- To make a picture, the shared generator receives the asker's description
  on the sharer's own computer. FR-050 governs what ThunderForge shows (the
  app and the sharer's assistant); the asker is told in the Generate dialog
  that the description goes to the sharer's computer. Decided by the owner
  on 2026-12-21 (plan research OD1). Having the local AI suite clear each
  job from ComfyUI's history is a later change outside this spec.
- The Discord companion (spec 123) may later let members ask for shared
  pictures from Discord; that would follow this spec's rules unchanged and
  is not part of it.
