# Feature Specification: The Whole D&D Beyond Sheet, Read In

**Feature Branch**: `119-dndbeyond-full-read`

**Created**: 2026-12-18

**Status**: Draft

**Input**: Project owner (2026-12-18): "I want the full sheet read in,
everything about it, and we improve our importer." The owner chose to make the
PDF reader complete, and to add D&D Beyond's character data (what its site
loads for a public character) as the first source when it can be reached, with
the PDF as the fallback, behind its own runtime switch and under ADR-125 §6.

## Context

### What already exists, and is not respecified here

- **Spec 048** (*Bringing a Character In*): the D&D Beyond PDF reader, the
  review (read, uncertain, unread; what gets overwritten), apply, versioned
  imports with rollback, re-imports that keep play state, and staging of
  content a world does not have yet.
- **Spec 118** (*D&D Beyond Character Import*): importing from a character
  link, the username and saved sign-in on Connections, the import job and its
  review, resync, and assistant tools that start, review and accept an import.
  Spec 118 placed "any D&D Beyond API other than the sheet PDF" out of scope;
  this spec reopened that one question at the owner's request (User Story 5),
  and the owner then kept it out of scope (Clarifications, owner decisions).
- **ADR-125**: how a third-party integration declares where it may go
  (exact hosts, no off-host redirects, size and time limits, a runtime switch,
  telemetry) and how a person's credential is kept.

### What the pilot sheet showed

On 2026-12-18 the owner's own public sheet (Wizard 11 / Cleric 1, 2024 rules,
6 pages, 1,378 form fields) was read by today's importer and compared with the
PDF's form fields, field by field. The pilot file is the owner's data: it was
read locally and is never committed, quoted in tests or sent anywhere.

Some things the owner expected to be missing are in fact read today; the
review just does not show them well. The table records what was measured, so
the work below fixes what is really missing.

| # | On the sheet | Measured today | This spec |
|---|---|---|---|
| M1 | The subclass, printed as a choice under the *Wizard Subclass* feature (`\| Chronurgy Magic (EGtW)`) | Not read as the subclass; the choice text lands in the feature's "activation" | Read as that class's subclass (FR-001) |
| M2 | Other feature choices (`\| Protector •` under *Divine Order*) | Land in "activation" | Read as the feature's choice (FR-002) |
| M3 | Uses and recharge (`\| 5 / Long Rest • 1 Action`) | Read for 3 of the 4 features that print them | All four; a use line that names a sub-feature first (`\| Arcane Abeyance : 1 / Short Rest • Special`, `\| Reactive Spell: 1 Reaction`) is read too (FR-003) |
| M4 | Source references ("PHB-2024 165", "EGtW", "BR 31", the spell PAGE column) | Already read for every feature, feat, species trait and spell | Kept, and pinned by tests (FR-005) |
| M5 | Level-prefixed features ("8: Ability Score Improvement") | Name keeps the prefix | Prefix removed (FR-004) |
| M6 | Text that runs from one features column into the next ("initiative" / "rolls.") | Joined with a line break mid-sentence | Joined as one sentence (FR-006) |
| M7 | "[R]" after a spell name | Stays in the name | A ritual mark (FR-010) |
| M8 | "Concentration, up to 1 minute" in a spell's duration | Text only | A concentration mark as well (FR-011) |
| M9 | The prepared column | Every one of the 63 spells, cantrips included, prints the letter "O". The PDF draws nothing else in that column: no filled mark, no second appearance | The export does not say which spells are prepared. Read as "not said", never as "not prepared" (FR-012) |
| M10 | A spell's save or hit printed as both ("CON 17 / +9") | Kept as text | Split into save and attack (FR-013) |
| M11 | Casting time codes ("1A", "1BA", "1R", "11m", "1h + 10m") | Kept as codes | Written out in words (FR-014) |
| M12 | Item quantity and weight | Read for every row (quantity 21 of 21, weight 12 of 21; the other 9 print "--") | Kept. But the WEIGHT column is the row's total (Oil: 10 flasks, 10 lb.; the rows add up to the printed 68 lb. carried), and today it is stored as the item's own weight (FR-021) |
| M13 | Item names with double spaces ("Plug  of Speaking") | Kept as printed | Spaces collapsed (FR-020) |
| M14 | The same item on two rows (Dagger, Plug of Speaking, Custom Business Card) | Merged into one inventory entry with the first row's quantity: one Dagger, not two | One entry, quantities added (FR-022) |
| M15 | ATTUNED MAGIC ITEMS | Read when filled (empty on the pilot) | Kept, and pinned by tests (FR-023) |
| M16 | Equipped | The export prints no equipped mark anywhere | Not said by the PDF; the table's value is kept (FR-024) |
| M17 | "(Milestone)" as experience | Read as "no number" | Recorded as milestone levelling (FR-030) |
| M18 | Current hit points | The box is blank; temporary hit points print "--" (already read as 0) | A rule: blank is full on a first import (FR-031) |
| M19 | Saving throw modifiers ("Advantage on CON saving throws that you make to maintain Concentration.") | Land in the notes (spec 118 G6 kept free text as text) | Also read as a structured modifier, owner's direction (FR-032) |
| M20 | Long text the export cuts short (the personality traits end "even in the") | Shown as if complete | Flagged as possibly cut off (FR-040) |
| M21 | An assistant reading the import's plan | `dndBeyondImportReview` tells the assistant to ask `sheetImportPreview` for the plan; no assistant tool offers it | A read tool for the plan (FR-060) |

## Clarifications

### Session 2026-12-18 (answered from the owner's brief; owner-only questions are under Open Questions)

- Q: When the same item is on two rows, does the import keep two entries or
  merge them? → A: Merge into one inventory entry and add the quantities. The
  inventory holds one entry per item and the apply matches items by name, so
  two entries of one name could not both survive a re-import; summing is the
  only rule that loses nothing (FR-022).
- Q: What does a blank current hit point box mean? → A: Full hit points on a
  first import, shown as an assumption the person can correct; on a re-import
  the table's value stays, as all play state does (FR-031).
- Q: Does the "O" in the prepared column mean "not prepared"? → A: No. The
  pilot prints "O" beside all 63 spells, cantrips included, and the PDF draws
  no other mark there, so the export does not record preparation. "O" is read
  as "not said", and a re-import keeps the table's prepared spells (FR-012).
- Q: Where does milestone levelling live? → A: On the 5e character, as its
  advancement mode (experience points or milestone), because D&D Beyond
  holds it per character. A world-wide setting is out of scope (FR-030).
- Q: Where does a structured saving throw modifier go, and does it change
  rolls? → A: A list on the 5e character, shown beside the saves on the
  sheet; the sentence also stays in the notes. They are informational:
  rolls are unchanged (FR-032, FR-033).

### Session 2026-12-18 (owner decisions)

- Q: Should the import read D&D Beyond's character data first, with the PDF
  as the fallback (research R1, R2)? → A: **No: PDF reader only** (owner,
  2026-12-18). User Story 5 and FR-070 to FR-075 are out of scope unless
  D&D Beyond grants permission; their design stays in this spec, research
  R1/R2 and contracts/character-data-source.md as a record. The question of
  exchanging a sign-in for private characters drops with it.
- Q: Should a saving throw modifier apply itself when the save is rolled?
  → A: No. Saving throw modifiers are informational: shown on the sheet, not
  applied to rolls (owner, 2026-12-18).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Features arrive with their choices, uses and sources (Priority: P1)

A player brings in a multiclass caster. The review shows the Wizard's
subclass as Chronurgy Magic, the Cleric's Divine Order as Protector, each
limited-use feature with how many uses it has and when they come back, and
where each feature comes from in the books.

**Why this priority**: the subclass and the per-rest features are what a
player looks at every session; today they arrive as text in the wrong place.

**Independent Test**: read a synthetic sheet laid out like the pilot (choice
lines, use lines with and without a sub-feature name, level prefixes, a
sentence split across columns) and check the reading.

**Acceptance Scenarios**:

1. **Given** a class section with a "<Class> Subclass" feature followed by a
   choice line, **When** the sheet is read, **Then** that class's subclass is
   the choice as printed, source abbreviation included ("Chronurgy Magic
   (EGtW)"), and the feature itself carries the choice too.
2. **Given** `| Protector •` under *Divine Order*, **Then** the feature's
   choice is "Protector" and no activation is recorded.
3. **Given** `| 2 / Long Rest • 1 Reaction`, **Then** uses 2, recharge long
   rest, activation "1 Reaction".
4. **Given** `| Arcane Abeyance : 1 / Short Rest • Special` under *Arcane
   Abeyance*, **Then** uses 1, recharge short rest, activation "Special".
5. **Given** `| Reactive Spell: 1 Reaction` under *War Caster*, **Then** the
   feat records the sub-feature "Reactive Spell" with activation "1 Reaction".
6. **Given** "8: Ability Score Improvement", **Then** the name is "Ability
   Score Improvement".

---

### User Story 2 - Spells say what they are, and nothing they do not (Priority: P1)

The review lists each spell under its clean name, marks rituals and
concentration spells, splits a save from an attack, and writes casting times
in words. It does not claim spells are unprepared when the sheet never said.

**Why this priority**: a wrong "not prepared" on 63 spells, or a name with
"[R]" in it, is visible the moment a player opens the spell list.

**Independent Test**: read a synthetic spell table with ritual names,
concentration durations, combined save/attack cells, every casting time code,
and an "O" in every prepared cell.

**Acceptance Scenarios**:

1. **Given** "Alarm [R]", **Then** the spell is "Alarm", marked as a ritual.
2. **Given** a duration "Concentration, up to 10 minutes", **Then** the spell
   is marked as concentration and the duration is kept as printed.
3. **Given** "CON 17 / +9", **Then** the save is Constitution DC 17 and the
   attack bonus +9.
4. **Given** an "O" in every prepared cell, **Then** no spell is recorded as
   prepared or unprepared, and on a re-import the table's prepared spells stay
   as they are.
5. **Given** a "P" in a prepared cell (an export that does mark it), **Then**
   that spell is prepared.

---

### User Story 3 - The inventory matches the sheet (Priority: P1)

The review shows each item once, with the quantity the sheet adds up to, a
clean name, and the weight of one of it.

**Why this priority**: two daggers imported as one, or a flask of oil that
weighs ten pounds, are wrong values written into the character.

**Independent Test**: read a synthetic equipment table with a repeated row, a
row of ten at a total weight, a double-spaced name and a filled attuned
section; plan it; check quantities and weights.

**Acceptance Scenarios**:

1. **Given** two "Dagger" rows of 1 each at "1 lb.", **Then** one inventory
   entry of 2 daggers weighing 1 lb. each.
2. **Given** "Oil", quantity 10, weight "10 lb.", **Then** 10 oil at 1 lb.
   each.
3. **Given** "Plug  of Speaking", **Then** "Plug of Speaking".
4. **Given** an item in ATTUNED MAGIC ITEMS that is also an equipment row,
   **Then** one entry, attuned.
5. **Given** a re-import, **Then** whether an item is equipped stays as the
   table has it, because the export never says.

---

### User Story 4 - The character's state is recorded honestly (Priority: P2)

Milestone levelling is recorded as such; a blank current hit point box means
full health on a first import; a saving throw advantage becomes a modifier the
sheet shows by the saves; text the export cut short is flagged.

**Why this priority**: each is a small wrong-or-missing value, but together
they decide whether the imported character can be played without hand edits.

**Independent Test**: read a synthetic sheet with "(Milestone)", a blank
current hit point box, a saving throw modifier sentence and a persona box
ending mid-sentence; plan it onto a new and an existing actor.

**Acceptance Scenarios**:

1. **Given** "(Milestone)", **Then** the character levels by milestone, and
   its experience points are not touched.
2. **Given** a blank current hit point box and max 75, **When** imported for
   the first time, **Then** current hit points are 75, shown as "assumed
   full: the sheet leaves it blank"; **When** re-imported, **Then** the
   table's current hit points stay.
3. **Given** "Advantage on CON saving throws that you make to maintain
   Concentration.", **Then** a modifier: advantage, Constitution, "to
   maintain Concentration"; the sentence also stays in the notes.
4. **Given** a sentence the reader cannot turn into a modifier, **Then** it
   stays in the notes only, and nothing is invented.
5. **Given** personality traits ending "even in the", **Then** the value is
   shown as possibly cut off by D&D Beyond's PDF, and the person can correct
   it before accepting.

---

### User Story 5 - D&D Beyond's character data first, the PDF as the fallback (Priority: P3, OUT OF SCOPE unless D&D Beyond grants permission)

> **Owner decision, 2026-12-18: PDF reader only.** This story is not built
> unless D&D Beyond grants permission. It is kept as the record of what was
> designed.

When an operator switches it on, an import from a link first asks D&D Beyond
for the character's data, the same data its own site loads for a public
character. It is complete where the PDF is cut short or silent (full text,
prepared spells, equipped items). When that data cannot be had, the import
falls back to the PDF exactly as today, and the review says which source was
used.

**Why this priority**: it is the only way to fill what the PDF does not
print, but research found that D&D Beyond's terms bar this kind of access and
that the owner's own (campaign-only) character is not reachable without a
sign-in exchange ADR-125 does not cover (research R1, R2). The owner decided
not to build it (Clarifications, owner decisions).

**Independent Test**: with a stand-in for D&D Beyond on the test origin,
import a character whose data answers, one whose data is refused, and one
whose data is malformed; the first is read from the data, the other two from
the PDF.

**Acceptance Scenarios**:

1. **Given** the switch is off, **Then** nothing is asked of the character
   data host, ever.
2. **Given** the switch is on and the character is public, **Then** the review
   is built from the character data and says so.
3. **Given** the data host refuses, times out, answers too much, redirects
   anywhere, or answers something the reader does not recognise, **Then** the
   import continues from the PDF and the review says why the data was not used.
4. **Given** a saved D&D Beyond sign-in, **Then** it is never sent to the
   character data host (only the PDF fetch may use it, as today).

---

### User Story 6 - An assistant can read the plan it is asked to accept (Priority: P2)

An assistant helping a player with an import reads what the import will
change, what it will overwrite, and the plan's fingerprint, before asking the
player to accept.

**Why this priority**: today the review tool points the assistant at a tool it
does not have, so an assistant cannot show the plan or produce the fingerprint
accept needs.

**Independent Test**: as a player's assistant, start an import onto the
player's claimed character, read its plan, accept with the returned
fingerprint; as another player's assistant, be refused.

**Acceptance Scenarios**:

1. **Given** an import waiting for review, **When** the assistant reads its
   plan, **Then** it gets the field changes with old and new values, the
   content to add or remove, the values kept in play, what goes to the notes,
   and the fingerprint accept takes.
2. **Given** corrections, **Then** the plan and its fingerprint reflect them,
   exactly as the app's review does.
3. **Given** an import that is not the caller's, or not waiting for review,
   **Then** the read is refused with the same answers the review tool gives.

### Edge Cases

- A "<Class> Subclass" feature with no choice line (subclass not chosen yet):
  the subclass stays unread.
- A choice line under a class with no matching class on the class line: the
  feature keeps the choice; no subclass is written.
- A use line whose count is not a number ("Proficiency Bonus / Long Rest"):
  kept as activation text, uses unread.
- Two rows of the same item with different per-item weights: one entry,
  quantities added, the first row's weight kept, and the item shown as
  uncertain with both weights in the reason (an item's weight cannot carry a
  doubt of its own, so the doubt is on the item; contracts/reading-v2.md).
- An item with weight "--": no weight.
- A quantity of 0: kept as 0; weight per item unknown.
- A spell named with brackets other than "[R]" ("Wall of Light (XGtE)"):
  kept as printed.
- A sheet where some prepared cells say "P" and others "O": "P" is prepared,
  "O" is not prepared (the sheet marks preparation).
- Current hit points printed as a number: that number, as today.
- "(Milestone)" with a number elsewhere: milestone wins; the number is kept
  in the notes.
- An older reading (reader version 1) sent with a reviewed plan: refused as
  today for a reader version mismatch, so the person reads again.
- A re-import onto content staged by version 1: the content's description has
  changed (ritual and concentration marks), so it is staged again as
  "differs", the way spec 048 handles any changed piece.

## Requirements *(mandatory)*

### Functional Requirements

**Features, feats and traits**

- **FR-001**: A "<Class> Subclass" feature followed by a choice line MUST set
  that class's subclass to the choice text, as printed, without a trailing
  "•". The class is the one whose section the feature is under.
- **FR-002**: A choice line (`| text` with no use count) MUST be recorded as
  the feature's choice, never as its activation.
- **FR-003**: A use line MUST be read whether or not it begins with a name and
  a colon: `N / <Rest>` sets uses and recharge, and what follows "•" is the
  activation. A leading name that differs from the feature's own MUST be kept
  as the sub-feature the use belongs to.
- **FR-004**: A "<level>: " prefix on a feature name MUST be removed from the
  name, so the feature matches its unprefixed self (its effect is already in
  the character's scores).
- **FR-005**: Every feature, feat, species trait and spell MUST keep its
  printed source reference.
- **FR-006**: A description that continues from one features column into the
  next MUST be joined as one paragraph when the first column ends mid-sentence.
- **FR-007**: Content names MUST have runs of spaces collapsed to one.

**Spells**

- **FR-010**: "[R]" at the end of a spell name MUST be removed from the name
  and recorded as a ritual mark.
- **FR-011**: A duration that begins "Concentration" MUST add a concentration
  mark; the printed duration is kept.
- **FR-012**: On a sheet where no spell is marked "P", a prepared cell
  holding "O" MUST be read as "not said" (the export then records no
  preparation). On a sheet where some spell is marked "P", "P" is prepared and
  "O" is not. On a re-import, a spell whose prepared state the sheet does not
  say MUST keep the table's prepared state.
- **FR-013**: A save-or-hit cell MUST be read into a save (ability and DC), an
  attack bonus, or both; anything else is kept as printed.
- **FR-014**: The casting time codes A, BA, R, m and h MUST be written out
  ("1 action", "1 bonus action", "1 reaction", "11 minutes",
  "1 hour + 10 minutes"); a code the reader does not know is kept as printed.
- **FR-015**: The spell table's columns MUST all be kept: source class (what
  grants it), save or hit, casting time, range, components, duration, page
  (the source reference) and notes.

**Items**

- **FR-020**: Item names MUST have runs of spaces collapsed (FR-007).
- **FR-021**: An item's weight MUST be its row's printed weight divided by its
  row's quantity: the export's WEIGHT column is the row's total.
- **FR-022**: Rows naming the same item MUST become one inventory entry whose
  quantity is the sum of the rows.
- **FR-023**: An item in ATTUNED MAGIC ITEMS MUST be attuned; if it is also an
  equipment row, it is the same entry.
- **FR-024**: Because the export never prints equipped, an import MUST NOT
  change whether an item the actor already has is equipped. A new item starts
  unequipped.

**The character's state**

- **FR-030**: "(Milestone)" MUST be recorded on the character as milestone
  levelling, and its experience points left as they are.
- **FR-031**: A blank current hit point box MUST mean full hit points on a
  first import, shown as an assumption the person can correct; on a re-import
  current hit points stay play state, as today. Temporary hit points "--" are
  0, as today.
- **FR-032**: A saving throw modifier sentence of the forms "Advantage on
  <ability or all> saving throws[ <condition>]", "Disadvantage on …", and
  "+N to <ability or all> saving throws[ <condition>]" MUST be read as a
  structured modifier (mode, ability or all, condition text). The sentence
  also stays in the notes. A sentence not of these forms MUST stay in the
  notes only.
- **FR-033**: The 5e character sheet MUST show saving throw modifiers beside
  the saving throws, in plain words. Rolling a save does not apply them yet
  (Out of Scope).

**Cut-off text**

- **FR-040**: A free-text value from a box D&D Beyond's PDF is known to cut
  (personality traits, ideals, bonds, flaws, appearance, backstory, allies,
  additional notes, the last filled features column) that ends without a
  sentence-ending mark, on a word in lower case, MUST be shown as uncertain, with the reason "D&D
  Beyond's PDF may have cut this off; check it against the character on D&D
  Beyond." Its value is kept as printed. A box ending on a capitalised word
  ("The Ford Wardens") is a name or a list and is taken as whole
  (implementation finding, 2026-12-18: the allies box of spec 048's own
  reference fixture ends that way, and flagging it would be noise).

**Reader and review**

- **FR-050**: The PDF reader's version MUST change, so a plan reviewed against
  the old reading is refused and read again.
- **FR-051**: The review MUST show the new values (subclass, choices, uses,
  ritual and concentration marks, per-item weight, milestone, the hit point
  assumption, saving throw modifiers) in plain words.

**Assistants**

- **FR-060**: A new assistant read tool MUST return an import's plan (field
  changes with old and new values, content changes, values kept in play,
  values going to the notes) and its fingerprint, with optional corrections,
  for an import of the caller's that is waiting for review.
- **FR-061**: It MUST be reachable under the same scope, reach and refusals as
  `dndBeyondImportReview`, MUST NOT return anything the caller could not see
  in the app's review, and the assistant tool count and surface tables MUST
  be updated.
- **FR-062**: `dndBeyondImportReview`'s description MUST name the new tool
  instead of `sheetImportPreview`.

**The character data source (User Story 5: OUT OF SCOPE unless D&D Beyond grants permission; kept as a record)**

- **FR-070**: The character data source MUST be behind its own runtime switch,
  off by default, listed in the admin Features section, separate from
  `feature.dndbeyond_import`.
- **FR-071**: It MUST declare, per ADR-125 §6, exactly one host and path shape
  (D&D Beyond's character service, one character by id, no query string),
  refuse redirects that leave it, refuse private, loopback and link-local
  addresses, and limit connect time, total time and size.
- **FR-072**: It MUST be asked without any credential. A saved sign-in MUST
  NOT be sent to it.
- **FR-073**: Any failure (refused, not found, timed out, too large,
  redirected, unrecognised) MUST fall back to the PDF in the same job, and
  MUST NOT be retried.
- **FR-074**: The character data reader MUST produce the same kind of reading
  as the PDF reader, so the review, apply, rollback and re-import rules are
  unchanged. The review MUST say which source was used, and why the data
  source was not, when it was not.
- **FR-075**: Telemetry MUST count, per import, which source was used and a
  fixed reason when the data source was skipped, never an id, username, link
  or URL.

### Key Entities

- **Reading** (spec 048's neutral character): gains a class's subclass from
  its choice, a feature's choice and sub-feature, a spell's
  ritual and concentration marks and split save/attack, the advancement mode,
  and saving throw modifiers.
- **Saving throw modifier**: mode (advantage, disadvantage, bonus with an
  amount), ability or all, condition text.
- **5e character**: gains its advancement mode (experience points or
  milestone) and a list of saving throw modifiers.
- **Inventory entry** (spec 048): one per distinct item, quantity summed.
- **Import job** (spec 118): records which source a reading came from, and
  why the data source was skipped.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On the pilot sheet, read locally, every gap M1 to M20 reads as
  this spec says: both subclasses or choices, all four use lines, all 9
  rituals, all 63 spells "not said" for prepared, 2 daggers, oil at 1 lb.,
  milestone, full hit points, one saving throw modifier, the personality
  traits flagged.
- **SC-002**: No value the pilot sheet read correctly before reads
  differently, except where this spec changes it on purpose, shown by a
  field-by-field comparison of the version 1 and version 2 readings of the
  pilot, run locally.
- **SC-003**: A player can bring the pilot character in and play it without
  editing its subclass, feature uses, inventory quantities or spell names by
  hand.
- **SC-004**: An assistant can take an import from start to accepted without
  any tool it is not offered.
- **SC-005**: No request ever reaches D&D Beyond's character data host (the
  source is not built).

## Assumptions

- The pilot's layout (2024 sheet, D&D Beyond's 2026 export) is what current
  exports look like; older exports keep reading as before (spec 048's
  fixtures stay green).
- Synthetic fixtures generated like spec 048's stand in for the pilot in every
  committed test.
- Feature choices are the text after "|" when no use count follows; D&D
  Beyond prints no other marker for them.
- Milestone levelling is a property of the character, as D&D Beyond holds it;
  whether a world should also have a levelling setting is not decided here.

## Open Questions (owner only)

None. Q1 (the character data source), Q2 (private characters through it)
and Q3 (applying saving throw modifiers to rolls) were answered on
2026-12-18; see Clarifications.

## Out of Scope

- Applying saving throw modifiers to rolls: they are informational.
- D&D Beyond's character data (User Story 5) unless D&D Beyond grants
  permission, and with it everything the PDF does not print (equipped items,
  prepared spells on exports that do not mark them, uncut text).
- A world-level levelling setting.
- Exchanging a D&D Beyond sign-in for any other credential.
- Changing spec 048's adoption, staging, rollback or play-state rules beyond
  FR-012 and FR-024.

## Dependencies

- Spec 048's reader, planner, apply and review; spec 118's job, review and
  assistant tools; ADR-125; spec 107's assistant surface tables; spec 115's
  admin Features section (User Story 5 only, out of scope).
