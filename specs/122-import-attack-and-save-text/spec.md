# Feature Specification: One Rule, Each Character's Own Numbers

**Feature Branch**: `122-import-attack-and-save-text`

**Created**: 2026-12-19

**Status**: Draft

**Input**: Project owner (2026-12-19), through the coordinating session:
two importer defects found loading the owner's party from D&D Beyond sheet
PDFs, widened the same day to "fix all the issues with those sheets while
you're at it". Four sheets were imported into one world with spec 119's
importer: Birdie (Wizard/Cleric, Goblin), Sir Grabs McGurt (Barbarian),
Sgt. HEF-A (Artificer 12, Warforged) and Kolgrim (Barbarian 12, Goliath).

## Context

### What already exists, and is not respecified here

- **Spec 048** (*Bringing a Character In*): the reader, the review, apply,
  versioned imports with rollback, re-imports that keep play state, and
  staging of content a world does not have yet. A piece of content resolves
  by kind and name: to the world's entry when the world has one (WORLD), to
  a staged piece when the same content is waiting for the Game Master, or to
  a new staged piece, marked as differing when a piece of that name is
  staged with other content (DIFFERS).
- **Spec 046** (*A Fight That Resolves*): an attack rolls its ability's or
  item's to-hit and damage on the server.
- **Spec 119** (*The Whole D&D Beyond Sheet, Read In*): feature choices,
  uses, saving throw modifiers as data, split spell save and attack, and
  re-imports that keep their links (T092, T093).

### What the four sheets showed

Each sheet was read locally for diagnosis; none of their text is committed,
quoted in tests or sent anywhere.

| # | On the sheet | Today | This spec |
|---|---|---|---|
| D1 | The saving throw modifiers box prints "Advantage on DEX  unless you are Incapacitated." (Danger Sense, two sheets). The words "saving throws" are not in the box's value or its drawing: the export leaves them out when a modifier's condition does not itself name saving throws, and the double space is where they would be | Not read as a modifier; the note repeats the gap | Read as advantage on Dexterity saves with the condition "unless you are Incapacitated"; the note reads as a sentence (FR-001, FR-002) |
| D1b | "Advantage against being poisoned" (Warforged) | Not read | Advantage on all saves with that condition (FR-003) |
| D2 | An attack with no item to ride on (Unarmed Strike) becomes a world feature holding the first importer's numbers (+6 / 3). Every later character links to it: +8 / 5 and +9 / 6 characters show +6 / 3 | Wrong numbers for every character but the first | Each character's attack numbers are its own (FR-010 to FR-014) |
| D2b | A spell's attack and save (Fire Bolt +9 for one caster, +7 for another) | The second caster links to the first's spell and rolls +9 | The same (FR-010, FR-012) |
| D2c | A weapon's attack rides on the world's item (a Longsword's to-hit) | Same risk as D2 | The same (FR-010) |
| D2d | Feature text with the character's computed numbers ("your base AC equals 17", "becomes 24", "gain 12 Temp. HP", "3 kinds" / "4 kinds", "increases by 24") | One staged variant per character, each DIFFERS, for what is one rule | One piece per rule; each character keeps its own printed text (FR-020 to FR-022) |
| D3 | The defences box prints the kind first: "Resistances - Poison", "Immunities - Disease, Magical Sleep", "Immunities - Critical Hits" | Only "Poison - Resistance" is understood; resistances and immunities come out empty and the whole box goes to notes | Both orders read; what is neither a damage type nor a condition stays in the notes (FR-030, FR-031) |
| D4 | Species traits with generic names (Age, Size, Speed, Languages, Ability Score Increase) | Goblin "Languages" and Warforged "Languages" are one world entry; Goblin "Speed" and Warforged "Speed" are DIFFERS variants | Qualified by the species they come from (FR-040) |
| D5 | Rage prints no uses, no recharge and no text anywhere on the sheet (not in the features, the actions or a resource box) | No uses | Uses planned from the Barbarian level, marked as the rules' number, not the sheet's (FR-050) |
| D6 | Weapon Mastery as a feat prints two choices ("Halberd (Cleave) •", "Light Hammer (Nick) •"), each with its mastery's text, and one labelled activation each | Choice is the last one; both texts become the feat's description; the activation is the last label | Every choice kept; the choices' texts and activations are this character's, not the feat's (FR-060 to FR-062) |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Each character rolls its own attacks (Priority: P1)

A player imports a character into a world where another character already
brought in Unarmed Strike, Fire Bolt or a Longsword. The world keeps one
entry for each, and the player's character attacks with its own to-hit and
damage, as its sheet prints them, wherever the player rolls: the combat
tracker, the play dock's rolls, the sheet.

**Why this priority**: wrong numbers in a fight are the defect players notice
first, and they are wrong today for three of the four characters.

**Independent Test**: import two characters whose sheets print different
numbers for the same attack; make the attack with each; each roll uses that
character's formula, and the world holds one entry.

**Acceptance Scenarios**:

1. **Given** a world whose Unarmed Strike came in with +6 to hit and 3
   damage, **When** a character whose sheet prints +8 and 5 is imported,
   **Then** the plan links the world's Unarmed Strike, and that character's
   attack with it rolls 1d20+8 and 5.
2. **Given** two casters whose sheets print Fire Bolt at +9 and +7, **When**
   both are imported, **Then** each attacks at its own bonus, and the world
   has one Fire Bolt.
3. **Given** a character that was imported before this spec and links
   another character's numbers, **When** its sheet is imported again,
   **Then** its own numbers show and are rolled, nothing is staged twice and
   no link is duplicated.
4. **Given** an ability or item a Game Master attached by hand (no sheet
   numbers on the link), **When** it is used, **Then** it rolls the world
   entry's own formulas, as today.

---

### User Story 2 - One rule is one world entry (Priority: P1)

A Game Master reviewing staged content sees one *Unarmored Defense*, one
*Relentless Rage*, one *Weapon Mastery*, however many characters brought them
in with different computed numbers or different choices; each character's
sheet still shows the text its own sheet printed.

**Why this priority**: today the GM is asked to adopt five variants of one
rule, and adopting any of them gives every character the wrong text.

**Independent Test**: import two characters whose sheets print the same
feature with different numbers; the second resolves to the first's staged
piece (or world entry), not DIFFERS; each character's feature text is its own.

**Acceptance Scenarios**:

1. **Given** *Unarmored Defense* staged from a sheet printing "16", **When** a
   sheet printing "17" is imported, **Then** it links the same staged piece,
   and that character's feature reads "17".
2. **Given** two characters who chose different weapon masteries, **When**
   both are imported, **Then** both link one *Weapon Mastery* feat, each with
   its own choices and their texts.
3. **Given** two species with a trait called *Speed*, **When** both are
   imported, **Then** each links its own species' trait, never the other's.

---

### User Story 3 - The sheet's saving throw modifiers and defences are read (Priority: P2)

A Barbarian's Danger Sense, a Warforged's poison advantage and resistance,
and a sheet's immunities arrive as the 5e sheet's data, shown under the
saves and in the defences, rather than as notes.

**Why this priority**: they are read for the pilot already; these are the
forms the other three sheets print.

**Independent Test**: import a generated sheet printing those forms; the
reading has the modifiers, resistances and condition immunities, and the
notes keep only what has no field.

**Acceptance Scenarios**:

1. **Given** "Advantage on DEX  unless you are Incapacitated.", **Then** one
   modifier: advantage, Dexterity, condition "unless you are Incapacitated",
   and the note reads "Advantage on DEX saving throws unless you are
   Incapacitated."
2. **Given** "Advantage against being poisoned", **Then** advantage on all
   saves, condition "against being poisoned".
3. **Given** "Resistances - Poison" and "Immunities - Disease, Magical Sleep",
   **Then** resistance to poison; disease and magical sleep in the notes as
   "Immunities - Disease, Magical Sleep".
4. **Given** "Immunities - Poisoned, Critical Hits", **Then** a condition
   immunity to poisoned; "Immunities - Critical Hits" in the notes.

---

### User Story 4 - Rage has its uses (Priority: P3)

A Barbarian's Rage arrives with its uses and recharge although the sheet
prints neither, and the review says where the number came from.

**Independent Test**: import a Barbarian 12 whose sheet prints Rage with no
use line; the plan gives Rage 5 uses per long rest, marked as from the rules.

**Acceptance Scenarios**:

1. **Given** a Barbarian 12 sheet with no Rage uses, **Then** Rage has 5
   uses, recharging on a long rest, uncertain with the reason naming the
   Barbarian level.
2. **Given** a sheet that does print Rage uses, **Then** the sheet's number
   is used and nothing is derived.

### Edge Cases

- A feature whose text has numbers that are the rule, not the character's
  ("within 5 ft.", "1d10"): it is compared without its numbers too. Two
  rules differing only in a number are one piece; the character's own text
  always shows on its sheet, so nothing a player reads is lost. Spells and
  items keep their numbers in what they are compared by.
- A sheet with no attack numbers for a piece (a save-only cantrip): no
  numbers are kept on the link for the attack; the spell's printed save DC
  is the character's, kept with its link.
- Content staged by the earlier comparison and not yet adopted: on the next
  import it is staged once more as differing, under the new comparison; the
  GM rejects the older piece (as spec 119 R4 accepted for its own change).
- A multiclass character with one spell granted twice: the first printed
  numbers are kept.
- Rage for a character with no Barbarian level, or a Barbarian level above
  20: nothing derived.
- Re-import with a world entry renamed: the link is kept by piece (spec 119
  T092) and its numbers updated.

## Requirements *(mandatory)*

### Functional Requirements

**Saving throw modifiers (D1)**

- **FR-001**: A modifier sentence of the form "*Mode* on *ABILITY*
  *condition*" (no "saving throws" between ability and condition) MUST be
  read as a saving throw modifier on that ability with that condition.
- **FR-002**: The saving throw modifiers note MUST read as a sentence: where
  the export left the words out, the note says "saving throws" in their
  place, with single spaces.
- **FR-003**: "*Mode* against *condition*" with no ability MUST be read as a
  modifier on all saves with that condition.

**Per-character numbers (D2)**

- **FR-010**: The to-hit, damage and save DC the sheet prints for an attack
  (an item's, a spell's or one of its own) MUST be kept with the
  character's link to that piece, not only on the world's entry.
- **FR-011**: Those numbers MUST NOT decide whether a piece is the same as one
  the world has staged; a piece's attack shape (reach, range, damage type,
  save ability) still does.
- **FR-012**: A spell's printed save DC and attack bonus MUST be the
  character's (kept with the link) and MUST NOT decide sameness.
- **FR-013**: An attack made by a creature whose actor's link carries numbers
  MUST roll those numbers; otherwise the world entry's. The play dock's
  rolls MUST show the same formulas the server rolls.
- **FR-014**: A re-import MUST write the character's numbers onto links it
  keeps, so an actor linked to another character's numbers is corrected by
  importing its sheet again, without new staged pieces or duplicate links
  for attacks.

**Per-character text (D2d)**

- **FR-020**: A feature's, feat's or species trait's description MUST be
  compared without its numbers when deciding whether a piece is the same as
  one already staged.
- **FR-021**: When the printed description has numbers, or the feature has
  choice text (FR-061), the character's printed text MUST be kept with its
  link, and the character's sheet MUST show it in place of the world entry's
  text.
- **FR-022**: The review's content row MUST show that the character's own
  text is kept.

**Defences (D3)**

- **FR-030**: The defences box MUST be read in both orders: "*Type* -
  *Kind*" and "*Kind* - *type*, *type*", one kind per line.
- **FR-031**: A listed type that is neither a damage type nor a condition
  MUST stay in the notes, under its kind ("Immunities - Disease, Magical
  Sleep").

**Species traits (D4)**

- **FR-040**: A species trait whose name is generic (Age, Alignment, Size,
  Speed, Languages, Creature Type, Ability Score Increase(s)) MUST be named
  with its species ("Goblin Speed"), so it matches only that species' trait.

**Rage (D5)**

- **FR-050**: A Barbarian's Rage with no uses on the sheet MUST be planned with
  the rules' uses for the Barbarian level (2 at 1, 3 at 3, 4 at 6, 5 at 12, 6
  at 17), recharging on a long rest, uncertain, the reason naming the level.

**Choices (D6)**

- **FR-060**: Every choice line of a feature MUST be kept, in order, joined
  with "; ".
- **FR-061**: Text and activations printed after a feature's first choice line
  MUST be the character's (FR-021), not the feature's description or
  activation.
- **FR-062**: Uses printed under a choice MUST still be the link's uses.

**Contract and compatibility**

- **FR-070**: The reader's version MUST change, so a plan reviewed against
  the earlier reading is read again.
- **FR-071**: The GraphQL contract MUST change only additively.
- **FR-072**: Spec 119's re-import guarantees (T092, T093) MUST still hold.

### Key Entities

- **Character's link to a piece** (actor ↔ ability, actor ↔ inventory item):
  gains the character's attack numbers and, for abilities, the character's
  own printed text.
- **A piece's identity**: what two readings of a piece are compared by. Now
  without the character's numbers.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Imported again, each of the four sheets rolls its own Unarmed
  Strike and spell attack numbers: 4 of 4 correct (today 1 of 4).
- **SC-002**: Imported again, the four sheets stage at most one piece per
  rule for the features listed in D2d (today up to one per character).
- **SC-003**: 0 saving throw modifier sentences of the D1 forms left unread
  on the four sheets.
- **SC-004**: The Warforged sheet's poison resistance is read; 0 damage types
  or conditions from a defences box left in the notes.
- **SC-005**: Spec 119's fixture readings change only where this spec says
  (the reader version, choices, choice texts).

## Assumptions

- **A1 (D1)**: the words are missing in D&D Beyond's export itself (the
  field's value and its drawn appearance both lack them; the feature's own
  text says "saving throws"). The reader restores them in the note; it does
  not invent anything else.
- **A2 (D2)**: printed numbers are kept per character rather than derived.
  Deriving needs the modifiers D&D Beyond folds in (magic weapons, fighting
  styles, Martial Arts, feats), which ThunderForge does not model; the sheet
  has already computed them. See research R2.
- **A3 (D2)**: the world entry keeps the first importer's numbers as its own
  formulas, for anyone without numbers on their link (a GM-attached NPC).
- **A4**: existing actors are corrected by a re-import of their sheet; no
  backfill runs without one (the stored readings would have to be re-planned,
  and the GM's adoption choices since then would be overridden).
- **A5 (D2d)**: when a description carries numbers, the whole printed text is
  kept on the link (not only the numbers).
- **A6 (D4)**: the qualified name is "<Species> <Trait>", which a re-import
  stages as a new piece once; the old shared entry stays in the world for
  the GM to remove.
- **A7 (D5)**: only Rage is derived; other features with no printed uses are
  left as the sheet has them. The 2024 table is used (2014 differs only at
  level 20, unlimited, where nothing is derived).
- **A8 (D6)**: Weapon Mastery's choices as read ("Halberd (Cleave); Light
  Hammer (Nick)") are right; the class feature *Weapon Mastery* and the feat
  *Weapon Mastery* stay two pieces (feature and feat).
- **A9 (D3)**: "Critical Hits", "Disease", "Magical Sleep" have no field in
  the 5e pack; they stay in the notes.
- **A10**: Rage's text is not on the sheet; it is not invented.
