# Feature Specification: Objectives, Rewards and Where Things Came From

**Feature Branch**: `106-objectives-and-rewards`

**Created**: 2026-12-13

**Status**: Draft

**Input**: The owner, after spec 105 gave a world its frame, its lore page,
the two homes, reveals and links across kinds:

> "Upgrade lore to add dedicated objectives that tie into the play field,
> allowing the GM to specify objectives and sub-tasks that can appear in
> game and out of game and rich-link to lore notes and actors. Imagine
> someone gets a contract from a mayor to clear out a church of ghouls,
> with an optional bonus sub-task to clear the curse from the land. Allow
> hidden sub-tasks and hidden objectives from players, that the GM can
> write and organise, all to help build the world. An activity log of
> objectives and things that have been cleared. The ability to add rewards
> linking to items, currency, bonuses to characters, or free input. This
> unlocks tracing — like how did this person get a ring of +1
> Intelligence."

## Overview

A world today can hold what its people know (lore), who is in it
(characters and NPCs) and what they carry (items and inventory). It holds
nothing about what the party is trying to do. A Game Master keeps the
mayor's contract in their own notes, players keep it in theirs, and when
the party clears the church the reward appears in a character's inventory
with no record of why. Three months later nobody can say where the ring of
+1 Intelligence came from.

Spec 020 found the same gap from the Genie side ("no quest, contract or
objective tracking exists anywhere") and answered it inside Genie with
puzzle-clock rewards. This feature answers it for every world and every
game system.

This feature gives a world:

1. **Objectives the Game Master writes and organises**, each with
   sub-tasks, some optional, any of them hidden, linked into the lore,
   characters and items they concern.
2. **Objectives the party can see, in play and out of it**: on the play
   view beside the board, on the world's pages and on a player's home,
   each player seeing exactly what they have been shown.
3. **Progress the Game Master decides**: sub-tasks cleared, objectives
   completed or failed, as the session goes.
4. **Rewards**: items, the game system's currency, bonuses to a character,
   or anything the Game Master writes, granted by the Game Master and
   recorded by the server.
5. **An activity log** of what was taken on, cleared, completed, failed and
   rewarded, for the world and for each character.
6. **Tracing**: from any item a character carries, how it got there.

Each story ships alone, in order.

## Clarifications

### Session 2026-12-13

- Q: May players mark their own progress, or only the Game Master? → A: Only the Game Master settles progress; players see it but cannot change it.
- Q: When the Game Master settles a hidden sub-task, what do players then see? → A: The Game Master chooses at settling time whether it is shown; the default is to show it when cleared and keep it hidden when failed.
- Q: Is a granted reward applied to the character by the server, or recorded only? → A: The server applies items, currency and system resources to the character in the same adjudicated step that records the grant; written rewards are recorded only.
- Q: May a bonus change a character's numbers directly (such as +1 to a stat)? → A: No. Bonuses are system resources (XP and the like) or written boons; anything mechanical is granted as an item or ability carrying the effect.
- Q: Should objectives appear on the board itself? → A: No; the Objectives panel beside the board is this spec's place in play. Board markers are a later spec.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The Game Master writes and organises objectives (Priority: P1)

The Game Master opens the world's Objectives and writes one: "Clear the
chapel of ghouls", given by Mayor Aldren, set at the Chapel of Saint Vey.
Its text links the mayor, the chapel's lore entry and the Ghoul entry in
the bestiary. They add three sub-tasks: "Find a way into the crypt",
"Destroy the ghoul nest", and an optional "Lift the curse on the
valley". They hide the curse sub-task, because the party does not know
the curse exists yet. The objective itself stays hidden until the mayor
offers the contract in play.

Over a campaign the Game Master keeps dozens of these: active ones, ones
waiting to be found, ones long finished. They order them, tag them
("main story", "Hollowmere", "side job") and filter by status and tag.

**Why this priority**: Nothing else in this spec exists without an
objective to show, progress or reward. On its own it is already a
world-building tool for the Game Master, which the owner named as the
point ("all to help build the world").

**Independent Test**: With nothing else in this spec built, a Game Master
writes an objective with a giver, a place, linked text and three
sub-tasks (one optional, one hidden), reorders and tags it, and finds it
again by filter; a player sees none of it.

**Acceptance Scenarios**:

1. **Given** a Game Master on the world's Objectives page, **When** they
   write an objective with a title, text, a giver and a place, **Then** it
   is saved and opens at an address made of an opaque identifier, never
   its title.
2. **Given** an objective's text with `[[Mayor Aldren]]` and
   `[[Chapel of Saint Vey]]`, **When** it is saved, **Then** both read as
   links to the character and the lore entry.
3. **Given** an objective, **When** the Game Master adds sub-tasks, marks
   one optional and one hidden, and reorders them, **Then** each keeps its
   marks and its place in the order.
4. **Given** forty objectives, **When** the Game Master filters by
   "Active" and the tag "Hollowmere", **Then** only those are listed.
5. **Given** a new objective, **When** the Game Master saves it, **Then**
   it is hidden from every player until the Game Master shows it.
6. **Given** a player, **When** they open the world in any way, **Then**
   no hidden objective, title, count or tag used only by hidden objectives
   reaches them.

---

### User Story 2 - The party sees its objectives, in play and out of it (Priority: P1)

In the session, the mayor offers the contract. The Game Master shows the
objective to the party. On every player's play view, an Objectives panel
beside the board now lists "Clear the chapel of ghouls" with its two
visible sub-tasks; the hidden curse sub-task is not there and nothing
hints at it. After the session the same objective is on the world's
Objectives page and leads the "What we're after" section of each player's
home. One character, the cleric, is also shown a secret sub-task: "Find
the relic of Saint Vey for the bishop". Only the cleric's player sees it.

**Why this priority**: The owner's "appear in game and out of game". An
objective nobody at the table can see is only a note.

**Independent Test**: As Game Master, show an objective to the party and
a sub-task of it to one character only; on two players' play views and
homes the objective appears with the right sub-tasks, without reload, and
the secret one appears only for its character.

**Acceptance Scenarios**:

1. **Given** a hidden objective, **When** the Game Master shows it to the
   party, **Then** every player's play view and world pages list it within
   2 seconds, without reloading.
2. **Given** a shown objective with a hidden sub-task, **When** a player
   looks at it anywhere, **Then** the hidden sub-task is absent, with no
   count, gap or placeholder that betrays it.
3. **Given** a sub-task shown to one character only, **When** that
   character's player and another player look, **Then** only the first
   sees it, marked as known to them alone.
4. **Given** a shown objective, **When** the Game Master withdraws it,
   **Then** it leaves every player's views, and its address no longer
   opens for them.
5. **Given** a player with a claimed character, **When** they open their
   home, **Then** its "What we're after" section lists their character's
   active objectives, each leading to its page.
6. **Given** a phone-width screen, **When** a player opens the play view,
   **Then** the objectives are one choice away and readable without
   covering the board permanently.

---

### User Story 3 - The Game Master marks progress as it happens (Priority: P1)

The party breaks into the crypt. From the Objectives panel in play, the
Game Master ticks "Find a way into the crypt". Every player sees it
cleared. Later the nest is destroyed and the Game Master completes the
objective. The curse is never lifted; at the end of the arc the Game
Master marks that sub-task failed, and it stays hidden because the party
never learned of it. Another objective, "Escort the caravan", is failed
when the caravan burns.

**Why this priority**: Objectives change as the game is played; the
board-side panel is where that happens. It completes the core loop of
write, show, progress.

**Independent Test**: In play, the Game Master clears a sub-task, fails
another and completes an objective; each change reaches every player who
may see it without reload, and none reaches a player who may not.

**Acceptance Scenarios**:

1. **Given** a shown objective in play, **When** the Game Master clears a
   sub-task, **Then** every player who may see it sees it cleared within 2
   seconds.
2. **Given** an objective with an optional sub-task still open, **When**
   the Game Master completes the objective, **Then** it completes, and the
   optional sub-task stays open or is marked as the Game Master chooses.
3. **Given** a completed or failed objective, **When** anyone who may see
   it looks, **Then** it shows that outcome and when it happened, and is
   no longer among the active ones.
4. **Given** a completed objective, **When** the Game Master reopens it,
   **Then** it is active again, and the reopening is recorded.
5. **Given** a player, **When** they try to change an objective's
   progress by any means, **Then** the server holds it to FR-014.
6. **Given** a hidden sub-task, **When** the Game Master clears or fails
   it, **Then** what the players see of it follows FR-016.

---

### User Story 4 - Rewards (Priority: P2)

On the chapel objective the Game Master writes its rewards ahead of time:
"200 gp from the mayor", "Ring of +1 Intelligence" (an item from the
world's items), and on the curse sub-task "The valley's blessing:
advantage on Wisdom saves in Hollowmere". When the objective is completed
the Game Master grants them: the gold to the party, each character a
share; the ring to the wizard. In a Roll for Shoes world the same
objective grants 1 XP to each character, because that is what Roll for
Shoes characters earn. A reward the Game Master did not plan ("the
innkeeper's gratitude: free rooms for a month") can be granted on the
spot as written text.

**Why this priority**: The owner named rewards and what they unlock. It
needs objectives (US1) and completion (US3) to hang from.

**Independent Test**: Plan an item, a currency and a written reward on an
objective; complete it and grant them to chosen characters; each character
shows what they received, and a player cannot grant, edit or see a reward
before it is granted to them.

**Acceptance Scenarios**:

1. **Given** an objective, **When** the Game Master adds rewards of each
   kind (an item from the world's items with a quantity, an amount of the
   game system's currency, a bonus to a character, written text), **Then**
   each is listed on the objective or sub-task it belongs to.
2. **Given** a completed objective with planned rewards, **When** the Game
   Master grants them, **Then** they choose the characters that receive
   each one, defaulting to the characters the objective is shown to.
3. **Given** a reward of 200 gp granted to four characters, **When** the
   Game Master grants it, **Then** they choose whether each receives 200 gp
   or the 200 gp is shared among them, and the split is shown before they
   confirm.
4. **Given** a granted reward, **When** it reaches a character, **Then**
   the item is in its inventory, the currency and resource amounts are on
   its sheet, a written reward is in its record, and its page lists each
   among what it received.
5. **Given** a game system that declares no currency (Roll for Shoes),
   **When** the Game Master adds a reward, **Then** currency is not
   offered, and the system's own advancement (XP) and written rewards are.
6. **Given** a reward granted in error, **When** the Game Master revokes
   it, **Then** the revocation is recorded beside the grant, and whatever
   can be taken back is; what cannot (an item already given away) is named
   to the Game Master.
7. **Given** planned rewards on a hidden or shown objective, **When** a
   player looks before they are granted, **Then** the player sees none of
   them, unless the Game Master marks a reward as known ("the mayor
   offers 200 gp").
8. **Given** a reward already granted, **When** the Game Master grants it
   again by mistake, **Then** they are told it was already granted, and to
   whom.

---

### User Story 5 - The activity log (Priority: P2)

The Game Master opens the world's activity log and sees, newest first:
the chapel objective shown to the party in session 12, the crypt sub-task
cleared, the objective completed, 200 gp shared among four characters,
the ring granted to the wizard, the curse sub-task failed. A player opens
the same log from their home and sees the same story with the curse
sub-task left out. The wizard's page has the same log narrowed to the
wizard: what they took on, cleared and received.

**Why this priority**: The owner's "activity log of objectives and things
that have been cleared". It is the shared memory of the campaign, and the
record tracing (US6) reads from.

**Independent Test**: After a run of showing, clearing, completing and
granting, the world's log lists each step with who, what and when; a
player's view of it omits exactly what that player may not see; a
character's log holds only what concerns that character.

**Acceptance Scenarios**:

1. **Given** objectives shown, cleared, completed, failed and rewarded,
   **When** the Game Master opens the activity log, **Then** each is
   listed with what happened, to which objective or sub-task, by whom,
   when, and in which session where the world records one.
2. **Given** a player, **When** they open the log, **Then** it lists only
   steps about things they may see, and nothing (title, count, gap) about
   anything hidden from them.
3. **Given** a character, **When** anyone who may see that character
   opens its log, **Then** it lists the objectives it took on, the steps
   it was part of and every reward it received or lost.
4. **Given** an entry in the log, **When** anyone tries to edit or delete
   it, **Then** they cannot; a correction is a new entry (a reopening, a
   revocation).
5. **Given** a log of 1,000 entries, **When** a member filters it by
   objective, character or date, **Then** the matching entries are listed
   without loading the whole log.

---

### User Story 6 - Where did this come from? (Priority: P2)

A player opens the wizard's inventory and asks how they got the ring of
+1 Intelligence. The ring's row shows "Reward for Clear the chapel of
ghouls, granted by the Game Master, session 12". The item's own page
lists everyone who has received a ring like it and how. For the gold the
wizard's log shows each amount received and from what.

**Why this priority**: The owner's "this unlocks tracing". It is the
payoff of recording rewards server-side instead of editing inventories by
hand.

**Independent Test**: Grant an item as a reward; from the character's
inventory, the item's origin (objective, granter, when) is one choice
away; an item added before this feature reads as received before tracing
began.

**Acceptance Scenarios**:

1. **Given** an item a character received as a reward, **When** anyone
   who may see the character opens it in the inventory, **Then** it shows
   the reward it came from, who granted it and when, leading to the
   objective.
2. **Given** an item that arrived some other recorded way (added by the
   Game Master, bought, traded, brought in with an imported character),
   **When** someone looks, **Then** its origin names that way, as far as
   the app recorded it.
3. **Given** an item a character held before this feature, **When**
   someone looks, **Then** its origin reads as received before tracing
   began, never a guess.
4. **Given** an item granted from an objective the player may no longer
   see, **When** that player looks at the item's origin, **Then** it reads
   as a reward from the Game Master, without the objective's title.
5. **Given** an item in the world's items, **When** the Game Master opens
   it, **Then** they see every character who received it and how.

---

### User Story 7 - Objectives join the web of links (Priority: P3)

Mayor Aldren's page lists, among what links to him, the objectives he
gave. The Chapel of Saint Vey's lore entry lists the objective set there.
A lore entry can link an objective with `[[Clear the chapel of ghouls]]`.
A player follows these links only as far as they may see.

**Why this priority**: The owner's "rich-link to lore notes and actors".
Writing links from an objective is part of US1; this story makes
objectives a target too and lists them where they are linked from.

**Independent Test**: Write an objective whose giver is an NPC and whose
text links a lore entry; both pages list the objective among what links to
them, for the Game Master and for a player it is shown to, and not for a
player it is hidden from.

**Acceptance Scenarios**:

1. **Given** an objective with a giver and a place, **When** a member
   opens the giver's or the place's page, **Then** the objective is listed
   there, if the member may see it.
2. **Given** lore text with `[[Clear the chapel of ghouls]]`, **When** a
   player who may not see the objective reads it, **Then** they see the
   words, not a link and not the title.
3. **Given** the objective is deleted, **When** anyone reads a text that
   linked it, **Then** the words remain and the link is marked as leading
   nowhere for those who may edit the text.

---

### Edge Cases

- **A giver the players have not met.** An objective may be given by an
  NPC the party has not been shown. Players see the objective without the
  giver's name or link until the NPC is shown to them.
- **A character leaves.** A character that leaves the world, or is
  unclaimed, keeps the rewards it received and its log; a reward granted
  to it is still traced.
- **A deleted objective.** Deleting an objective never deletes what it
  granted. The log keeps its entries, and items it granted keep their
  origin, read as "a reward for a deleted objective".
- **A deleted item.** An item removed from the world's items still reads
  in a character's log by the name it had when granted.
- **Currency a sheet cannot hold.** A currency reward in a denomination
  the character's sheet does not track is refused before it is granted,
  with the reason.
- **Revoking more than is left.** Revoking 200 gp from a character holding
  50 takes what is there, never below zero, and records the shortfall.
- **A world with no players yet.** Objectives can be written and organised
  before anyone joins; showing to the party includes characters claimed
  later, as spec 105's reveals do.
- **Another game system.** Worlds on systems other than 5e and Roll for
  Shoes keep working: objectives, sub-tasks, items and written rewards
  work on every system; currency and advancement are offered where the
  system declares them.
- **The world is paused.** While play is paused (spec 051's pause), progress
  and grants are refused like other play changes, with the pause's reason.
- **Many objectives in play.** With 30 shown objectives the play panel
  stays usable: active ones first, finished ones folded away.
- **Nothing yet.** A world with no objectives shows the Objectives page's
  empty state, with a way to write one for the Game Master and a plain
  line for players.
- **A Game Master who plays.** A Game Master who also plays a character
  sees the Game Master's view, and can open the player's view of their
  character as spec 105 allows.

## Requirements *(mandatory)*

### Functional Requirements

**Writing and organising (US1)**

- **FR-001**: A Game Master MUST be able to write an objective with a
  title, linked text, an optional giver (a character or NPC of the world),
  an optional place (a lore entry or a scene), tags and an order.
- **FR-002**: An objective MUST hold an ordered list of sub-tasks, each
  with a title, optional linked text, and marks for optional and hidden.
  Sub-tasks MUST NOT hold sub-tasks of their own.
- **FR-003**: An objective MUST have one status of Active, Completed or
  Failed; a sub-task one of Open, Cleared or Failed. Each change of status
  MUST record when and by whom.
- **FR-004**: The world MUST have an Objectives destination, inside spec
  105's world frame, listing the objectives the member may see, filterable
  by status and tag, searchable by title and text, and previewed on the
  world's home.
- **FR-005**: Objectives MUST be addressed by an opaque identifier, never
  by their title.
- **FR-006**: Only the world's Owner and Game Masters MUST be able to
  write, edit, reorder, tag or delete objectives and sub-tasks.

**Visibility (US2)**

- **FR-007**: A new objective MUST be hidden from every player until the
  Game Master shows it.
- **FR-008**: Showing an objective MUST follow spec 105's reveals: to the
  whole party by default (including characters claimed later), or to
  chosen characters for a secret, and withdrawable.
- **FR-009**: A sub-task marked hidden MUST stay hidden while its
  objective is shown, and MUST be showable on its own, to the party or to
  chosen characters.
- **FR-010**: Nothing a member may not see (objectives, sub-tasks, titles,
  text, counts, tags, rewards, log entries, a giver they have not met)
  MUST reach them through any page, list, search, count, link, panel or
  live update. The server decides it for every one.

**In play and out of it (US2, US3)**

- **FR-011**: The play view MUST have an Objectives panel listing, for a
  player, the objectives their character may see, and for the Game Master,
  every active objective, with progress controls.
- **FR-012**: A player's home (spec 105 US3) MUST have a "What we're
  after" section listing their character's active objectives, and their
  navigation MUST include Objectives when they may see any.
- **FR-013**: Every change to an objective, its sub-tasks, its visibility
  or its rewards MUST reach every member who may see it, in play and on
  the world's pages, without a reload.

**Progress (US3)**

- **FR-014**: Only the world's Owner and Game Masters MUST settle
  progress: clear or fail a sub-task, complete, fail or reopen an
  objective. Players see progress and MUST NOT be able to change it; the
  server refuses any attempt.
- **FR-015**: Completing an objective MUST NOT require its optional
  sub-tasks to be settled, and MUST NOT settle them on its own.
- **FR-016**: Settling a hidden sub-task MUST let the Game Master choose,
  at that moment, whether it is shown to everyone who may see its
  objective. The choice MUST default to shown when it is cleared and kept
  hidden when it is failed. A sub-task kept hidden stays showable later.
- **FR-017**: Nothing in the app MUST settle progress on its own: no
  objective completes because a combat ended, a token entered a place or
  a roll succeeded. The Game Master decides.

**Rewards (US4)**

- **FR-018**: An objective and each of its sub-tasks MAY carry planned
  rewards, each one of:
  - **an item** from the world's items, with a quantity;
  - **currency**, in the denominations the world's game system declares
    for its characters (5e: cp, sp, ep, gp, pp; Blades in the Dark:
    coin), offered only where the system declares any;
  - **a bonus to a character**: an amount of a resource the game system
    declares as earned (5e experience points, Roll for Shoes XP), or a
    written boon with a name and text. A bonus MUST NOT change a
    character's other numbers directly (no +1 to a stat); anything
    mechanical is granted as an item or ability that carries the effect;
  - **written text**, for anything else.
- **FR-019**: A Game Master MUST be able to grant a planned reward, or an
  unplanned one written at the moment, to characters they choose,
  defaulting to the characters the objective is shown to.
- **FR-020**: For an amount granted to several characters, the Game
  Master MUST choose each-receives or shared-among, and see the split
  (and any remainder and who gets it) before confirming.
- **FR-021**: Every grant MUST be decided by the server: it checks the
  granter may grant, the recipients are characters of the world, and the
  item and currency exist for the system; it records the grant, and only
  then is it shown. A reward MUST never exist only in a page.
- **FR-022**: A granted item, currency or resource amount MUST be applied
  by the server to each recipient (the item into the inventory, the amount
  onto the sheet) in the same step that records the grant: both happen or
  neither does. A written reward (a boon or written text) MUST be recorded
  against each recipient and applied to nothing.
- **FR-023**: A planned reward MUST be granted once; granting it again
  MUST be refused with whom it was granted to. Unplanned rewards MAY be
  granted any number of times.
- **FR-024**: A Game Master MUST be able to revoke a grant. The revocation
  MUST be recorded beside it, MUST take back what can still be taken back,
  never below zero, and MUST name to the Game Master what could not be.
- **FR-025**: Planned rewards MUST be hidden from players until granted,
  unless the Game Master marks one as known.

**Activity log (US5)**

- **FR-026**: Every step of an objective's life (written, shown,
  withdrawn, sub-task cleared or failed, completed, failed, reopened,
  reward granted, revoked) MUST be recorded as a world event, in the
  world's existing event record, with who, when, what and the session
  where the world records one.
- **FR-027**: The world MUST have an activity log listing those entries,
  newest first, filterable by objective, character and date, and loaded a
  page at a time.
- **FR-028**: Each character MUST have its own log: the objectives it took
  on, the steps it was part of, and every reward it received or lost.
- **FR-029**: Log entries MUST NOT be edited or deleted by anyone through
  the app; corrections are new entries.
- **FR-030**: What a player sees of any log MUST be filtered by the server
  to what they may see, under FR-010.

**Tracing (US6)**

- **FR-031**: Every arrival of an item in a character's inventory from now
  on MUST record its origin: a reward (with its grant), added by a member,
  bought, traded, or brought in with an imported character, as far as the
  app performs that arrival.
- **FR-032**: A character's inventory MUST show each item's origin one
  choice away, leading to the grant and its objective where the reader may
  see them.
- **FR-033**: An item held before this feature MUST read as received
  before tracing began; the app MUST NOT infer an origin.
- **FR-034**: An item's page MUST list, for the Game Master, every
  character who received it and how; for a player, the characters they
  may see.
- **FR-035**: Currency and resource rewards MUST be traceable the same
  way through the character's log: each amount, from what, when.

**Links (US7)**

- **FR-036**: Objectives and sub-tasks MUST join spec 105's link model:
  their text MAY link any kind the writer may see, and an objective MUST
  be a link target from lore, character, item and scene text.
- **FR-037**: A character's, item's, lore entry's and scene's page MUST
  list the objectives that link to it, give it, or are set there, in the
  reader's view.

**Throughout**

- **FR-038**: No part of this feature may act as a Game Master. It MUST
  NOT write objectives, suggest rewards, settle progress or grant anything
  on its own; it records and shows what the Game Master decided.
- **FR-039**: Objectives, sub-tasks, rewards, grants and log entries MUST
  carry who created and last changed them.
- **FR-040**: Each story MUST ship with its own e2e proof, run on a 5e
  world and a Roll for Shoes world, and every new page and panel MUST be
  covered by the spec 104 layout suite in both themes and all six widths.

### Key Entities

- **Objective**: something the party may set out to do, in one world:
  title, linked text, giver, place, tags, order, status, and whom it has
  been shown to.
- **Sub-task**: one step of an objective: title, linked text, optional,
  hidden, status, and whom it has been shown to on its own.
- **Planned reward**: what an objective or sub-task offers: an item and
  quantity, a currency amount, a bonus (a system resource amount or a
  written boon), or written text; known to players or not.
- **Grant**: one reward given to one or more characters, by whom and when,
  with the split, and whether it has been revoked and what that took back.
- **Activity entry**: one recorded step of an objective's life or of a
  grant, in the world's event record; never edited.
- **Item origin**: how one item came to be in one character's inventory:
  the grant, or the other way it arrived, or "before tracing began".

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A Game Master writes an objective with a giver, three
  sub-tasks (one optional, one hidden) and two rewards in under 3 minutes.
- **SC-002**: A shown objective, a cleared sub-task or a granted reward
  reaches every player who may see it, on the play view and the world's
  pages, within 2 seconds, without a reload.
- **SC-003**: In an audit of every page, panel, list, search, count,
  link, log and live update, a player sees nothing they may not see: zero
  leaks, checked by automated tests for each surface.
- **SC-004**: For any item received as a reward, its origin (objective,
  granter, when) is reached within 2 choices from the character's
  inventory.
- **SC-005**: For every character, the rewards in its log account for
  every reward it holds from objectives: 100% of grants and revocations
  appear, with none missing or doubled.
- **SC-006**: The whole journey (write, show, progress, grant, log, trace)
  passes its e2e proof on a 5e world and on a Roll for Shoes world.
- **SC-007**: Every new page and panel passes the spec 104 layout suite
  with no new known problems recorded.

## Assumptions

- **Phasing.** The stories are built in order: US1, US2 and US3 first
  (write, show, progress), then US4 (rewards), US5 (the log), US6
  (tracing), US7 (links). Each ships alone, with its own proof.
- **Reveals are reused, not copied.** Showing an objective or sub-task uses
  spec 105's reveals (party by default, chosen characters for a secret,
  withdrawable) with objectives and sub-tasks as new kinds of thing shown.
- **The event record is reused.** The activity log reads the world's
  existing event record; every objective change already flows mutation,
  adjudication, record, broadcast, as AGENTS.md requires.
- **Currency and advancement come from the game system.** Spec 020 found no
  shared currency, and none is invented here. 5e declares coins (cp, sp,
  ep, gp, pp) and experience points on its characters; Roll for Shoes
  declares XP and no currency; Blades in the Dark declares coin. A system
  that declares neither still has item and written rewards.
- **Genie keeps its own economy.** Spec 020's puzzle-clock rewards and
  Session Resources stay Genie's; this feature does not replace them. A
  Genie world may use objectives alongside them.
- **A magic item's bonus lives on the item.** A ring of +1 Intelligence is
  an item whose effect the item already carries (spec 013's item effects);
  granting the item is the reward.
- **Tracing starts now.** Origins are recorded from the day this ships;
  nothing is reconstructed for what came before.
- **Objectives are for a world.** Putting objectives in a collection, to
  share or reuse in another world, is out of scope, and a natural
  follow-on.
- **Out of scope**: deadlines and timers on objectives (a Game Master can
  write them in the text), objectives that span worlds, players writing
  their own objectives or journal, markers for objectives on the board
  (a later spec; the play panel is this spec's place in play),
  and anything that writes, suggests or decides for the Game Master.
