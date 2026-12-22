# Feature Specification: Rules That Act — Conditions, Saving Throws, Resistances, and Knowing What Runs

**Feature Branch**: `126-rules-that-act`

**Created**: 2026-12-21

**Status**: Draft

**Input**: Project owner, 2026-12-21, adopting ideas from a "big bets" review
passed on by the shared-crates session: make conditions, saving throws and
resistances actually do something at the table, conditions first, then
saves, then resistances; and give every rules entry an honest status (runs
fully, runs partly, needs a GM ruling) with a coverage number per kind of
entry, so progress is measured rather than claimed.

## Clarifications

### Session 2026-12-21

- Q: Is a natural 20 a critical hit, and how is critical damage worked out
  (research O1)? → A: The owner: "Conditional typically a nat 20 crits but
  some feats or abilities let you crit on 19 and its up to the dm if its
  double damage (straight x2) or roll for damage twice". The pack declares
  the default critical range (5e: a natural 20); a creature's features or
  an ability can widen it (for example 19–20) as data on the actor or the
  ability; conditions can make a hit critical (Paralyzed, Unconscious
  within 5 feet); how critical damage is computed is a per-world Game
  Master setting: roll the damage dice twice (the default, as SRD 5.2.1
  does) or double the rolled total. The setting is a world setup switch:
  app-only, listed as `NOT_EXPOSED` with its reason (Constitution VIII,
  1.10.0).
- Q: Does a duration that runs out end on its own or is it offered
  (research O2)? → A: Not put to the owner; the recommendation stands as
  the default unless the owner objects: it ends on its own and the log
  announces it, naming the effect. Repeated saves and lost concentration
  stay offers.
- Q: Ship the whole SRD 5.2.1 spells and creatures (research O3)? → A:
  Yes, all of them, generated from the official PDF by the product's own
  book reader (research R16), never hand-edited, with the CC-BY-4.0
  attribution, loaded lazily in the browser.
- Q: Constitution VIII lists no exception for running the table (research
  O4)? → A: The owner amended it (constitution 1.10.0, 2026-12-21): running
  the table (rolls, saves, offers and their resolution) and world setup
  switches that decide how the table runs are named exception kinds.

## Context

### What exists, and is not respecified here

- **Spec 046** (*A fight that resolves*): attacks resolve on the server
  against a defence the system declares; a hit rolls damage and is an
  **offer** to the target's controller, who takes or declines it; a Game
  Master may take or decline any offer for them; auto-apply against NPCs is
  the GM's opt-in. Turn order and the action economy exist.
- **Conditions today are labels.** 5e's pack declares its fifteen
  conditions (blinded … unconscious) with their rules text and a marker;
  creatures can carry them; nothing in the rules engine reads them
  (MVP.md, verified 2026-12-21).
- **No saving throws or resistances.** A spell without damage dice (Hold
  Person, Sleep, Web) does nothing until the GM improvises an effect; spec
  122 only stores a save-only cantrip's printed DC.
- **Rules are data, never code** (ADR-029, ADR-062, ADR-060): a pack
  declares what its system does; only bundled, compiled crates execute.
- **Importing a source book** (spec 049) reads creatures, spells and items
  by patterns the pack declares; the GM reviews before anything is kept.
- **Never an AI Game Master** (ADR-051, constitution): the product offers
  outcomes; people decide.
- **Full-time systems**: 5e and Roll for Shoes must be field-test ready;
  other systems only need to keep working. Roll for Shoes has no conditions,
  saves or resistances, so this spec changes nothing for it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A condition changes what happens (Priority: P1)

A creature that is Prone, Restrained, Blinded, Poisoned, Frightened,
Invisible, Paralyzed, Stunned, Unconscious, Grappled, Incapacitated,
Petrified, Charmed, Deafened or Exhausted is treated by the rules engine as
its game system says: attacks against it or by it gain or lose advantage,
its speed changes, it cannot take actions or reactions, attacks that hit it
from close by become critical hits, and so on. Every roll the condition
changed says so, naming the condition.

**Why this priority**: conditions are the most-referenced rules in the
game; spells, monsters and items all inflict them. Making them act unlocks
the most at once, and they are few.

**Independent Test**: put Prone on a goblin; a fighter's melee attack
against it rolls with advantage and the roll card says "advantage: target
is prone"; an archer's attack from 30 feet rolls with disadvantage. Put
Paralyzed on it: a melee hit within 5 feet is a critical hit. Remove the
condition: rolls return to normal.

**Acceptance Scenarios**:

1. **Given** a creature with a condition whose system declares an effect on
   attacks, **When** an attack is made by or against it, **Then** the
   advantage, disadvantage, automatic critical or automatic failure the
   system declares is applied, and the roll shows which condition did it.
2. **Given** a creature with a condition that stops actions or reactions,
   **When** its controller tries one, **Then** the product shows that the
   condition forbids it and, as with the action economy, flags rather than
   refuses (the GM may allow it).
3. **Given** a creature with a condition that changes speed (Grappled,
   Restrained, Prone standing up, Exhaustion), **When** it moves, **Then**
   the movement shown matches the system's rule, flagged not refused.
4. **Given** a condition that implies others (Paralyzed implies
   Incapacitated; Unconscious implies Prone and Incapacitated), **When** it
   is applied, **Then** the implied conditions act too, and removing it
   removes what it implied (but not the same condition applied separately).
5. **Given** Exhaustion with levels, **When** a creature has a level,
   **Then** every d20 test it makes is reduced as the system declares, and
   the level shows on its token and sheet.
6. **Given** a condition whose rules need a judgement the system marks as
   such (Charmed's "can't attack the charmer", Frightened's "can't move
   closer"), **When** it would matter, **Then** the product reminds the
   people involved of the rule text instead of deciding.
7. **Given** a fighter whose features widen their critical range to 19–20,
   **When** their attack rolls a natural 19 and hits, **Then** it is a
   critical hit and the roll says "critical: natural 19 (range 19–20, from
   {feature})"; the same roll by a creature without the widening is an
   ordinary hit.
8. **Given** a world whose Game Master chose "double the rolled total",
   **When** any hit is critical (a natural 20, a widened range or a
   condition), **Then** the damage is rolled once and the whole total
   doubled, and the roll says so; with the default, the damage dice are
   rolled twice and modifiers added once.

---

### User Story 2 - A saving throw resolves (Priority: P1)

An ability, spell or trap that calls for a saving throw names the save and
its DC; the product rolls each target's save (or asks its controller to,
as the world chooses), compares with the DC, and **offers** the outcome:
damage, half damage, or a condition, exactly like an attack's hit is
offered today. Conditions that end on a successful save at the end of a
turn are rolled at that moment.

**Why this priority**: without saves, half the spells in the game do
nothing at the table; with conditions acting, a failed save is now worth
something.

**Independent Test**: a wizard casts Hold Person (Wisdom save, DC 15) on a
bandit: the save is rolled with the bandit's Wisdom modifier; on a failure
the bandit's controller is offered Paralyzed; when accepted, attacks
against it within 5 feet crit; at the end of each of the bandit's turns it
repeats the save, and a success ends the condition.

**Acceptance Scenarios**:

1. **Given** an ability that declares a save (ability, DC or how the DC is
   derived) and an outcome on failure and on success, **When** it is used
   against one or more targets, **Then** each target's save is rolled with
   its own modifier, the result is shown to everyone allowed to see the
   roll, and the outcome is offered to each target's controller.
2. **Given** a world setting "players roll their own saves", **When** a
   player character must save, **Then** its controller is asked to roll,
   and the outcome follows their roll.
3. **Given** a condition that allows a repeated save at the end of the
   creature's turn, **When** that turn ends, **Then** the save is rolled
   and a success removes the condition (offered, like the rest).
4. **Given** an area effect with "half damage on a success", **When** it
   resolves against several targets, **Then** each target gets its own
   save and its own offer, in one action for the caster.
5. **Given** a save whose outcome the system cannot express as data,
   **When** it resolves, **Then** the product rolls and compares, shows the
   rule text, and leaves the outcome to the GM (needs a ruling, US4).
6. **Given** advantage or disadvantage on a save from a condition or trait
   (US1, US3), **When** the save is rolled, **Then** it applies and says why.

---

### User Story 3 - Resistance, vulnerability and immunity (Priority: P2)

A creature declares the damage types it resists, is vulnerable to, or is
immune to, and the conditions it is immune to. Damage offered to it is
halved, doubled or removed accordingly before it is offered, and a
condition it is immune to is never offered; the offer says why.

**Why this priority**: the next most common rule after conditions and
saves; it changes what is offered, so it builds on US1 and US2.

**Independent Test**: a fire elemental immune to fire and to Poisoned:
Fire Bolt's damage is offered as 0 with "immune to fire"; a poison
effect's Poisoned is never offered. A troll vulnerable to fire takes
double, shown on the offer.

**Acceptance Scenarios**:

1. **Given** damage of a type the target resists, **When** it is offered,
   **Then** it is halved (rounded as the system declares), and the offer
   shows the rolled and the applied amounts and the reason.
2. **Given** vulnerability or immunity, **When** damage is offered, **Then**
   it is doubled or removed, with the reason.
3. **Given** a condition the target is immune to, **When** an effect would
   impose it, **Then** it is not offered, and the roll says why.
4. **Given** damage with several types in one hit, **When** it is offered,
   **Then** each part is adjusted on its own.
5. **Given** a GM taking or declining the offer, **When** they choose,
   **Then** the adjusted amount is what lands; the GM may still change it,
   as with any offer.

---

### User Story 4 - Every rules entry says how much of it runs (Priority: P1)

Every spell, monster ability, item and condition in a world — shipped with
the system pack, imported from a book, or written by the GM — carries an
honest status: **runs** (the product resolves it fully), **runs partly**
(some of it resolves; the rest is named), or **needs a ruling** (the
product rolls what it can and shows the rule text). The status is shown
where the entry is used and on the entry itself, with the passage it came
from. A Game Master sees, per kind of entry, how much of their world runs.

**Why this priority**: it is how anyone knows what the product actually
does, how a GM knows when to step in, and how this spec and the next
(sourcebook parsing) measure progress instead of claiming it.

**Independent Test**: open a world's rules coverage view: it shows, for
spells, monster abilities, items and conditions, the counts that run, run
partly and need a ruling; open Web: it says "runs partly — the area and
the Restrained save run; difficult terrain needs a ruling", with the
spell's text beside it.

**Acceptance Scenarios**:

1. **Given** any rules entry, **When** it is shown, **Then** its status and
   the parts that do not run are shown with it, with the source passage
   when there is one.
2. **Given** an entry whose status the product computed, **When** a GM
   disagrees, **Then** they can mark it "needs a ruling" (never "runs" —
   that is earned by the data), and the coverage view counts their marks
   separately.
3. **Given** a world, **When** its GM opens the coverage view, **Then** they
   see per kind of entry the share that runs, runs partly and needs a
   ruling, and the missing kinds of effect that would move the most
   entries (for example "saves with a condition: 41 entries").
4. **Given** an entry that the product would resolve wrongly by its own
   checks (an effect it cannot express, guessed into one it can), **When**
   status is computed, **Then** it is "needs a ruling", never "runs": a
   confident wrong answer is the worst outcome.
5. **Given** the product's own test suite, **When** it runs, **Then** it
   reports the same coverage over the open-licence 5e content shipped with
   the pack (SRD 5.2.1) and fails if a share that ran before stops running.

---

### Edge Cases

- A condition applied by two sources and removed by one stays until both
  are gone.
- A condition's duration ("until the end of your next turn", "1 minute")
  ends at the right turn boundary; outside combat (no turn order) it is
  shown with its duration and ended by people.
- A save against an effect the caster no longer maintains (lost
  concentration) is not rolled; the condition ends.
- Concentration: a caster concentrating who takes damage rolls the
  system's concentration save; failure ends the effect (offered).
- An offer for a condition left untaken while the turn moves on stays
  pending, as offers do (spec 046 FR-008); the condition acts only once
  taken.
- A creature with no declared save modifier rolls with its ability
  modifier; with neither, the product asks the GM for the modifier.
- An imported creature whose resistances are written in prose the reader
  cannot match is "runs partly", naming the resistance text.
- Theatre of the mind (no scene, no positions): rules needing distance
  ("within 5 feet") ask the attacker, flagged as a ruling.
- Hidden rolls (GM only, GM's eyes): saves follow the same visibility as
  the roll that caused them.

## Requirements *(mandatory)*

### Functional Requirements

**Conditions (US1)**

- **FR-001**: A game system MUST be able to declare, as data, what each of
  its conditions does: advantage, disadvantage, automatic critical within a
  range, automatic failure of named saves, no actions or reactions, speed
  changes, d20 test penalties per level, implied conditions, and the rule
  text for anything else.
- **FR-002**: The rules engine MUST apply a creature's conditions to every
  attack, save and check it makes or receives, and every affected roll
  MUST name the condition(s) that changed it.
- **FR-003**: Conditions that forbid an action or movement MUST flag it and
  MUST NOT refuse it (the GM decides), consistent with spec 046's action
  economy.
- **FR-004**: Implied conditions MUST act and MUST end with the condition
  that implied them, without ending the same condition applied separately.
- **FR-005**: Condition durations MUST end at the turn boundary they name
  when a turn order is running: the end happens on its own (the rule's own
  clock is not an adjudication) and the log MUST announce it, naming the
  effect. A GM can reapply it.
- **FR-006**: 5e's fifteen conditions (SRD 5.2.1) MUST be declared with
  their effects in the 5e pack.
- **FR-007**: A game system MUST be able to declare its default critical
  range as data (5e: a natural 20). A creature's features and an ability
  MUST be able to widen it as data on the actor or on the ability (for
  example 19–20); the widest range that applies wins. A condition MUST be
  able to make a hit critical (Paralyzed, Unconscious within 5 feet). A
  critical roll MUST say why it is critical (the natural roll, the widened
  range and its source, or the condition).
- **FR-008**: How critical damage is computed MUST be a per-world setting
  of the Game Master's, offered only where the system declares criticals:
  roll the damage dice twice, modifiers once (the default, as SRD 5.2.1
  does), or double the whole rolled total. Every critical in the world,
  whatever made it critical, MUST use it, and the roll MUST show which.

**Saving throws (US2)**

- **FR-010**: An ability, spell, item or trap MUST be able to declare a
  save: the ability, the DC (fixed or derived from the user), and outcomes
  on failure and on success (damage, half damage, a condition, nothing).
- **FR-011**: The server MUST roll each target's save (or ask its
  controller, when the world chooses so for player characters), apply
  conditions' and traits' advantage or disadvantage, compare with the DC,
  and offer the outcome to the target's controller as spec 046 offers
  damage.
- **FR-012**: Repeated saves at the end of a creature's turn MUST be rolled
  at that moment and a success MUST offer ending the condition.
- **FR-013**: Concentration MUST be declared per effect; damage to a
  concentrating caster MUST roll the system's concentration save, and
  failure MUST offer ending the effect.
- **FR-014**: Saves MUST follow the visibility of the roll that caused them
  (everyone, GM's eyes, GM only).

**Resistances (US3)**

- **FR-020**: A creature MUST be able to declare damage resistances,
  vulnerabilities and immunities by damage type, and condition immunities.
- **FR-021**: Offered damage MUST be adjusted per damage part before it is
  offered, and the offer MUST show the rolled amount, the applied amount
  and the reason; a condition the target is immune to MUST NOT be offered.

**Status and coverage (US4)**

- **FR-030**: Every rules entry (spell, ability, item effect, condition)
  MUST carry a status: runs, runs partly (naming what does not), or needs a
  ruling, computed from its data; it MUST be shown where the entry is used
  and on the entry, with the source passage when there is one.
- **FR-031**: An entry MUST NOT be marked "runs" unless every part of its
  rule text is expressed in data the engine resolves; anything guessed or
  unexpressed makes it "runs partly" or "needs a ruling".
- **FR-032**: A GM MUST be able to mark an entry "needs a ruling"; the mark
  is counted separately and never raises an entry's status.
- **FR-033**: A world MUST have a rules coverage view, for its GMs: shares
  per kind of entry, and the missing kinds of effect ranked by how many
  entries they would move.
- **FR-034**: The test suite MUST compute coverage over the shipped
  open-licence 5e content and fail when a share that ran before stops
  running; the numbers MUST be published with the measured performance
  numbers the project already publishes.
- **FR-035**: Importing a source book (spec 049) MUST compute and show the
  status of each imported entry in its review, before the GM keeps it.
- **FR-036**: The 5e pack MUST ship every SRD 5.2.1 spell and creature,
  generated from the official PDF by the product's own book reader, never
  edited by hand (a fix is a reader or phrase change and a regeneration),
  carrying the CC-BY-4.0 attribution, and loaded lazily in the browser,
  never in the initial bundle.

**Across the spec**

- **FR-040**: Everything MUST be declared as pack data the bundled engine
  runs; no pack-supplied code (ADR-029).
- **FR-041**: Every outcome on a creature MUST be an offer to its
  controller, with the GM able to take or decline it (spec 046); NPC
  auto-apply remains the GM's opt-in.
- **FR-042**: Systems other than 5e MUST keep working unchanged; Roll for
  Shoes is unaffected. The data format MUST be generic so other systems
  can declare their conditions and saves later without engine changes.
- **FR-043**: Everything here MUST be reachable by a Game Master's
  assistant as it is in the app (Constitution VIII), within the existing
  rules: assistants never roll at the table (TABLE_RUNNING), so they may
  read statuses and coverage and edit entries' data, not make saves. World
  setup switches (players roll their own saves, how critical damage is
  computed) are app-only and listed as `NOT_EXPOSED` with their reason.
  Both are exception kinds Constitution VIII (1.10.0) names.
- **FR-044**: Telemetry MUST count saves rolled, offers made and taken by
  kind, and coverage shares, by fixed reasons only (Constitution VII).

### Key Entities

- **Condition effect**: what a condition does, declared by the system
  (modifiers, restrictions, implications, durations, rule text).
- **Critical rule**: the system's default critical range, widenings on a
  creature or an ability, and the world's critical damage mode.
- **Save**: ability, DC rule, outcomes on failure and success, repeat
  timing, concentration.
- **Damage traits**: a creature's resistances, vulnerabilities and
  immunities by type; its condition immunities.
- **Rules status**: per entry: runs / runs partly / needs a ruling, the
  unexpressed parts, the source passage, any GM mark.
- **Coverage**: per world and per shipped pack: shares by kind of entry and
  the ranked missing effect kinds.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: All fifteen 5e conditions act at the table as SRD 5.2.1
  describes, each proven by a test at the table.
- **SC-002**: Of the SRD 5.2.1 spells that call for a saving throw, at
  least 80% run or run partly with no hand edits (baseline today: 0%).
- **SC-003**: Of the SRD 5.2.1 monsters, at least 95% have their
  resistances, vulnerabilities and immunities applied with no hand edits.
- **SC-004**: 0 entries marked "runs" resolve differently from their rule
  text in a review of a random 50 by the owner (a confident wrong answer
  counts as a failure).
- **SC-005**: A GM can see their world's coverage in one place in under 10
  seconds, and every entry's status where they use it.
- **SC-006**: A save against a group of up to 8 targets resolves and offers
  all outcomes in one action, under 1 second on the server.

## Assumptions

- 5e first (a full-time system); the format is generic for later systems.
- SRD 5.2.1 (CC-BY-4.0) is the reference text for the shipped content
  (all of its spells and creatures, FR-036) and for coverage numbers; uploaded books are measured only in the world they
  were imported into and are never shared.
- "Players roll their own saves" is a world setting, off by default (the
  server rolls, as it does for attacks).
- Critical damage defaults to rolling the dice twice; a world that never
  touches the setting plays as SRD 5.2.1 does.
- Flag, never refuse: conditions inform; the GM rules.
- Differential testing against other VTT systems and hidden test chapters
  are out of scope (raised with the owner 2026-12-21; later).
- Sourcebook parsing improvements are a following spec that uses this
  spec's statuses and coverage as its measure.
