# Feature Specification: Generated Characters Keep Their Gender

**Feature Branch**: `131-character-gender`

**Created**: 2026-12-29

**Status**: Draft

**Input**: Owner, 2026-12-29, after the timed run of spec 129: "it worked
pretty good but it does swap genders a lot lol fails to apply the refcernce
on a stronger weight". Shown the cause and two proposed changes, the owner
answered: "yes, write the follow-up spec". The changes: ask whether a
character is a woman, a man or something else and say so in every picture;
and make a sheet's second box optional, labelled "Clothes and pose".

## Overview

Spec 129 paints a character's pictures from an approved reference sheet and
a short description. When that description does not say whether the
character is a woman or a man, the generator guesses, and guesses again for
every picture. The owner's red-haired rider was a woman in the portrait,
where the owner had typed "lady", and a man on the token, where they had not.

The sheet was not being ignored. Where the sheet and the words disagree,
the words win. The same token was painted again with the same three seeds,
changing only the words:

| Description | Result, 3 pictures each |
|---|---|
| "tall big haired red head" | at least 2 read as a man; the outfit is replaced by armour |
| "tall woman with big red hair" | 3 women; the outfit is mostly kept |
| the same, plus "with the same face, sex, hair, build and clothes as in image 1" | no clear gain over the row above |

New sheets behaved the same way: 3 of 3 were men without the word "woman",
and 3 of 3 were women with it.

The run showed a second fault. "Describe the picture" had to be filled in to
draw a sheet, and it invited a scene. The owner wrote one, so the sheet
shows the character on a horse, three times over, and the horse came back in
later pictures.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Say it once, and every picture agrees (Priority: P1)

A Game Master draws a reference sheet for a character. Beside the short
description they choose **Woman**, **Man** or **Something else**. The sheet
shows it, and so does every later portrait, token, scene or cover painted
from that character, without their writing it again.

**Why this priority**: it is the fault the owner reported, and it makes a
reference sheet worth having.

**Independent Test**: describe a character without a gendered word, choose
Woman, draw and approve the sheet, then ask for a portrait and a token with
only a scene in the words. All three show a woman.

**Acceptance Scenarios**:

1. **Given** a character with no sheet, **When** the Game Master opens the
   dialog to draw one, **Then** the question is there with nothing chosen,
   and the sheet cannot be drawn until it is answered.
2. **Given** "a tall red head" and Woman, **When** the sheet is drawn,
   **Then** the words the generator reads say the character is a woman.
3. **Given** that sheet is approved, **When** the Game Master asks for a
   token with the words "on an armoured horse", **Then** the words the
   generator reads say that the character from the sheet is a woman.
4. **Given** "a tall woman in dented silver plate" and Woman, **When** a
   picture is asked for, **Then** the words say it once, not twice.
5. **Given** Something else and the words "a brass automaton", **When** a
   picture is asked for, **Then** the generator reads those words and
   neither "woman" nor "man" is added.
6. **Given** Something else with nothing written, **When** a picture is
   asked for, **Then** nothing is added to the description.

---

### User Story 2 - A sheet that shows only the character (Priority: P2)

When drawing a reference sheet, the second box is called **Clothes and
pose** and may be left empty. A short hint says that places and scenes
belong in later pictures.

**Why this priority**: whatever is on the sheet returns in later pictures,
so a stray horse or room does lasting harm. It is smaller than Story 1
because an attentive person can already avoid it.

**Independent Test**: draw a sheet with the second box empty; it is painted
and shows one character from the front, side and back.

**Acceptance Scenarios**:

1. **Given** the dialog is drawing a sheet, **When** the description is
   written, the question is answered and the second box is empty, **Then**
   Generate can be pressed and a sheet is painted.
2. **Given** the dialog is making any other picture, **When** it opens,
   **Then** the box is still "Describe the picture" and still required.
3. **Given** words in Clothes and pose, **When** the sheet is drawn,
   **Then** they are part of what the generator reads.

---

### User Story 3 - Fix the characters that already have a sheet (Priority: P3)

Sheets approved before this feature have no answer. The character's page
says so beside the sheet, and the Game Master can answer there, or change an
answer, without drawing the sheet again.

**Why this priority**: few such sheets exist, since spec 129 is off by
default, but they keep swapping until someone answers.

**Independent Test**: take a character whose sheet has no answer, choose
Woman beside the sheet, ask for a token; its words say she is a woman and
the sheet's version has not changed.

**Acceptance Scenarios**:

1. **Given** a sheet with no answer, **When** a picture is painted from it,
   **Then** it works as it does today, and the sheet panel asks for an
   answer.
2. **Given** a sheet, **When** its answer is changed, **Then** later
   pictures use the new one and pictures already made are untouched.

### Edge Cases

- **The answer and the description disagree** ("an old man", Woman): the
  person is told before drawing and may go on. The answer is what the
  generator is told, and the description is left as they wrote it.
- **The picture's own words disagree** ("a man at a forge" for a woman's
  sheet): nothing is refused or rewritten, since the scene may have a
  second person in it.
- **Several characters in one picture**: each is described with its own
  answer.
- **A sheet drawn from a portrait, or uploaded**: the question is asked in
  the same way, because later pictures still depend on the words.
- **A trait the generator ties to one gender**, such as a bearded dwarf
  woman: the answer is in the words, but the picture may still be wrong. In
  the rehearsal "a stocky dwarf woman with a black braided beard" was
  painted as a man. The guide says so and suggests an uploaded sheet.
- **An assistant asks for a sheet without an answer**: refused, with the
  choices named, so that the assistant can ask the person.

## Requirements *(mandatory)*

### Functional Requirements

**The question**

- **FR-001**: A character's reference sheet MUST hold an answer to what the
  character is: woman, man, or something else. Something else MAY carry up
  to 60 characters of the person's own words.
- **FR-002**: The question MUST be answered before a sheet is drawn or
  uploaded. Nothing MUST be chosen in advance, and no answer MUST be guessed
  from the name, the description or the character's data.
- **FR-003**: The answer MUST be shown beside the approved sheet, and
  whoever may change the short description MUST be able to change it there,
  without a new sheet version.
- **FR-004**: Changing the answer MUST affect later pictures only.
- **FR-005**: A sheet with no answer MUST keep working as it does today, and
  the panel MUST ask for one.

**What the generator reads**

- **FR-010**: The answer MUST be part of the words for the sheet and for
  every picture painted from it, for each referenced character, whatever the
  target. The person MUST NOT have to repeat it.
- **FR-011**: When the description already says the same, the words MUST NOT
  say it twice.
- **FR-012**: Something else with nothing written, or no answer, MUST add
  nothing.
- **FR-013**: When the description plainly says the opposite of the answer,
  the person MUST be told before drawing, and MAY go on.
- **FR-014**: A picture's record MUST keep the words as the generator read
  them, as it does today.

**Drawing a sheet**

- **FR-020**: When the target is a reference sheet, the second box MUST be
  labelled "Clothes and pose", MUST be optional, and MUST carry a hint that
  scenes belong in later pictures.
- **FR-021**: For every other target the box MUST stay as it is, and
  required.

**Parity, privacy and switches**

- **FR-030**: Everything here MUST be doable in the app and through an
  assistant with the same checks (Constitution VIII):

  | In the app | Through an assistant |
  |---|---|
  | Answer when drawing a sheet | give it in the request |
  | Answer when uploading a sheet | give it when asking for the upload link |
  | See or change the answer | read or edit it with the short description |
  | Leave Clothes and pose empty | leave the words out, for a sheet only |
  | Be told the answer and description disagree | the same notice in the reply |

- **FR-031**: An assistant's request for a sheet without an answer MUST be
  refused before anything is queued, with a fixed reason naming the choices.
- **FR-032**: The answer MUST be readable only where spec 129 FR-020 lets
  the short description be read, and MUST be copied, exported and deleted
  with it.
- **FR-033**: The feature MUST sit under spec 129's existing switch and
  permissions, and MUST NOT add or widen any.
- **FR-034**: Telemetry MUST NOT carry the answer or its words
  (Constitution VII).
- **FR-035**: The guide for the local AI suite MUST explain the question,
  what belongs on a sheet, and the bearded-dwarf limit.

### Key Entities

- **Reference sheet** (spec 129): gains the answer (woman, man, something
  else, or not answered) and, for something else, the person's own words. It
  sits beside the short description and, like it, is not part of a version.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For three characters whose descriptions have no gendered word
  (two answered Woman and one Man), ten later pictures each, with only a
  scene in the words: the owner says at least 28 of 30 show the answer.
- **SC-002**: Of ten sheets drawn with Clothes and pose empty, at least nine
  show the character alone, with no scene.
- **SC-003**: Spec 129 SC-003 is met on a repeat run: from no sheet to an
  approved sheet and a matching portrait in under five minutes, describing
  the character once.
- **SC-004**: Spec 129's likeness does not drop: its matching test still
  reaches 27 of 30.

## Assumptions

- The question is about how the character is painted. It is not a rules
  field, does not appear on the character sheet, and players do not see it.
- Three choices are enough, because Something else takes the person's own
  words ("a nonbinary elf", "a girl of ten", "a grey wolf").
- A game system's own gender field is not read or suggested in this version.
  Not every system has one, and it is free text.
- There is no strength to turn up: the picture request the suite sends has
  no setting for how strongly a reference counts.
- The comparison above used few pictures. SC-001 is the real test.

## Dependencies

- Spec 129 (reference sheets), merged and off by default; spec 112
  (generation); spec 116 (what a generator reports).
- The wording comes from the shared casts-and-places library (spec 129
  FR-041). If it needs a change, that is proposed there, not forked here.

## Out of scope

- Age, build, skin or other traits as questions of their own.
- Detecting a scene in Clothes and pose, or a wrong gender in a finished
  picture. "Try again" remains the answer to a bad picture.
- Characters painted twice in one picture, and weather that hardly shows,
  both seen in spec 129's matching test.
