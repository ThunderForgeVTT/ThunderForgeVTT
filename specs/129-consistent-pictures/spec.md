# Feature Specification: Characters and Places That Look the Same in Every Picture

**Feature Branch**: `129-consistent-pictures`

**Created**: 2026-12-24

**Status**: Draft

**Input**: Owner, 2026-12-24, on a proposal from the shared crates session:
"yes, start the spec for consistent character and place pictures and i like
your suggestions". The suggestions: a person approves one reference sheet per
character and saved views per place, and later pictures are painted from
them; places are location lore entries, not scenes; every assistant tool has
a matching screen; hidden characters never leak; storyboards, films and sound
are later specs.

**Amended in planning, 2026-12-26**: FR-007 added (short description);
FR-001 (a view may wait for its picture), FR-033 (which copies carry
references, since a whole-world copy does not exist and a shared copy could
leak them) and FR-051 (which permission covers reading and editing) made
exact.

## Overview

Spec 112 lets a person make a picture on their own graphics card. Each
picture starts from words alone, so the same knight has a different face in
his portrait, on his token and on the cover of the lore entry about him, and
the same keep is a different building every time it is drawn.

This feature gives a character a **reference sheet** and a place a set of
**views**: pictures a person made or chose, looked at, and approved as how
this character or place looks. From then on, a generated picture that shows
them is painted from those approved pictures, not from words alone.

A place is a **location lore entry**. It is not a scene: a scene here is a
battle map seen from above, which is the wrong picture of what a place looks
like to someone standing in it.

**The stance is spec 112's, unchanged** (ADR-051): a person or their
assistant asks for every picture, one at a time, for something they may
already change, and a person's approval decides what is used. Nothing here
draws, approves or attaches a picture on its own or in reaction to play.

**Out of scope, each a later spec**:

- drafting and editing storyboards;
- rendering films, with a retake of a single shot, under an assistant
  permission of its own (`films:generate`);
- voices, music and sound (with spec 038).

Also out of scope: editing part of a picture, copying a real person's
likeness as a feature, and views of battle-map scenes.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A character keeps the same face (Priority: P1)

The Game Master opens Ser Anwen's sheet and chooses **Draw a reference
sheet**. The description is filled in from what they last used for her
portrait, and they edit it. The sheet comes back as a candidate; they try
again once, then choose **Approve as her reference**. Next they generate her
token. The dialog says "Painted from her reference sheet", and the token is
recognisably the same woman.

**Why this priority**: it is the whole idea on the most used target, and
useful with nothing else built.

**Independent Test**: with a test generator that records what it was given,
approve a sheet for an actor, generate a portrait, and see that the job
carried the approved sheet; turn the reference off and see that it did not.

**Acceptance Scenarios**:

1. **Given** a character the person may change, **When** they ask for a
   reference sheet, **Then** a candidate is made and the character has no
   sheet until they approve it.
2. **Given** a character with a portrait and no sheet, **When** they ask for
   a sheet, **Then** they may start it from that portrait.
3. **Given** a picture the person already has, **When** they upload it as
   the sheet, **Then** it is the sheet, by the same checks as a portrait
   upload.
4. **Given** an approved sheet, **When** they generate the character's
   portrait or token, **Then** the sheet is used unless they switch it off
   for that picture, and the dialog shows which.
5. **Given** an approved sheet, **When** a new one is approved, **Then** new
   pictures use the new one, and pictures already made are unchanged.
6. **Given** a player whose world lets players set their character's art,
   **Then** they can do all of this for their own character and for no
   other.

---

### User Story 2 - A place is the same place each time (Priority: P1)

On the lore entry *Emberhold Keep*, a location, the Game Master saves two
views: "the gate from the road" and "the great hall". Each has its own words
and picture, approved like a sheet. Generating the entry's cover, they pick
"the gate from the road" and ask for it at night in snow. The cover is the
same gate.

**Why this priority**: places are half of the promise, and lore covers are
the pictures the owner makes most.

**Independent Test**: approve two views on a location, generate a cover from
the second, and see that the job carried the second view's picture only.

**Acceptance Scenarios**:

1. **Given** a location the person may edit, **When** they add a view with a
   name and words and approve a picture for it, **Then** it is listed on the
   entry for those who may edit it.
2. **Given** a place with several views, **When** they generate a picture of
   it, **Then** they choose at most one view, and the first is suggested.
3. **Given** 12 views, **When** they add another, **Then** it is refused,
   saying the limit.
4. **Given** a lore entry that is not a location, **Then** it offers no
   views.
5. **Given** a view being drawn for a place that has others, **Then** it is
   drawn from words and not from the other views, because a reference
   picture also fixes where the viewer stands.

---

### User Story 3 - Several of them in one picture (Priority: P2)

For a session recap's lore entry, the Game Master describes "Ser Anwen and
Brakk argue in the great hall", adds both characters and the hall's view, and
gets one picture with both of them, there.

**Why this priority**: it is where consistency is most visible, but it builds
on stories 1 and 2.

**Independent Test**: generate with two characters and a view; the job
carries three references in a stated order, and the record names all three.

**Acceptance Scenarios**:

1. **Given** any picture target, **When** the person adds up to three
   characters and one view, each with an approved picture and each theirs to
   change, **Then** the picture is painted from all of them.
2. **Given** a fourth character, **Then** it is refused, saying the limit.
3. **Given** a character with no approved sheet, **Then** it cannot be
   added, and the dialog says a sheet is needed and offers to draw one.

---

### User Story 4 - An assistant does the same (Priority: P2)

The owner asks their assistant for matching portraits, tokens and covers for
five deities. The assistant draws a sheet for each, shows the candidates, and
the owner says which to approve. It then makes the other pictures from the
approved sheets.

**Why this priority**: it is how the owner works with their world, and the
constitution asks for it, but the screens prove the feature first.

**Independent Test**: through the assistant surface alone, draw and approve a
sheet, make a portrait from it, and read back which references it used.

**Acceptance Scenarios**:

1. **Given** a connection with the image permission, **Then** every action
   in stories 1 to 3 is available to it, with the same checks and refusals.
2. **Given** a sheet or view is waiting as a candidate, **Then** the tool
   that approves it tells the assistant to show it to the person and get
   their yes first.
3. **Given** a connection without permission to delete content, **Then** it
   cannot remove a sheet or a view.

---

### User Story 5 - The suite can paint from references (Priority: P1)

Someone who runs the local AI suite updates it, downloads the new default
model once, and starts it with the same key. Their profile shows the
generator connected, the model, and "Can paint from reference pictures".

**Why this priority**: today's suite cannot take a reference picture, so
nothing above works without this.

**Independent Test**: start the updated suite against the test generator with
an existing key; see the capability reported. Start one that reports it
cannot; a request with references is refused before it is queued.

**Acceptance Scenarios**:

1. **Given** an existing key, **When** the updated suite starts with it,
   **Then** it connects without being paired again.
2. **Given** a generator that cannot use references, or has not said,
   **When** a request carries references, **Then** it is refused at once,
   saying why, and offers the same picture without them. References are
   never quietly dropped.
3. **Given** a suite that has not been updated, **Then** pictures without
   references are still made as before.

### Edge Cases

- **A hidden character in a picture players will see**: a person who adds a
  character or place players cannot see, to a target they can, is told so
  before accepting. It is their choice; it is never made for them.
- **Rights lost after asking**: rights to every reference are checked when
  the job is asked for, when a worker takes it, and at accept.
- **A sheet replaced, or a character deleted, while a job waits**: the job
  uses the reference it was asked with if that still exists; if it was
  removed, the job ends saying which reference is gone.
- **A location becomes another kind of entry**: its views are kept but not
  offered; they return if it becomes a location again.
- **Removing a sheet or a view**: pictures already made from it stay, and
  their record says the reference was removed.
- **A sheet or view is taken down after a notice**: it can no longer be used
  as a reference. Pictures already made from it are listed for the
  administrator answering the notice, and are not removed automatically.
- **Someone else's generator** (spec 125): the references travel to the
  sharer's machine with the description, and the dialog says so before the
  person asks.
- **A character drawn twice, or a wrong detail**: models do this. "Try
  again" keeps the same references.
- **A character is moved to its player's account**: its approved references
  go with it. **A character or place is copied some other way**: they go
  with it only for someone who could change the original (FR-033).
- **Play is paused**: drawing, uploading and approving are refused as an
  upload to that character or entry is.

## Requirements *(mandatory)*

### Functional Requirements

**Reference sheets and views**

- **FR-001**: A character MUST be able to have one approved reference sheet.
  A location lore entry MUST be able to have up to 12 views, each with a
  name, words and one approved picture of its own; a view with no approved
  picture yet counts towards the 12 and cannot be used as a reference. A scene MUST NOT have either.
- **FR-002**: A sheet or view MUST be made in one of two ways: generated as
  a candidate and approved, or uploaded. A sheet MAY be generated starting
  from the character's current portrait. Uploads and candidates MUST pass
  the checks an upload to that character or entry passes.
- **FR-003**: Only someone who may set that character's art, or edit that
  lore entry, MAY draw, upload, approve, replace, rename, reorder or remove
  its references, with spec 112 FR-001 and FR-002 applying unchanged.
- **FR-004**: Nothing MAY become an approved reference without an explicit
  approval by whoever asked for it. An unapproved candidate MUST expire as
  spec 112's do.
- **FR-005**: Approving a new sheet, or a new picture for a view, MUST
  replace the old one for later pictures only. A removal MUST NOT change
  pictures already made.
- **FR-006**: The words for a sheet MUST be suggested from what is already
  written for the character's pictures, and MUST always be the person's to
  edit before anything is drawn.
- **FR-007**: A sheet MUST also have a short description of what the
  character is ("a tall woman in dented silver plate"), whether it is drawn
  or uploaded, and the person MUST be able to correct it later. It stands in
  for the character's name in what the generator reads, because a generator
  has never heard the name.

**Painting from references**

- **FR-010**: A generation request MUST be able to carry up to three
  characters and one view, for any target spec 112 allows.
- **FR-011**: When the target is itself a character with a sheet, or a
  location with views, that sheet or the first view MUST be preselected, and
  the person MUST be able to see it, change it or turn it off before asking.
- **FR-012**: The worker MUST receive the approved pictures and an
  instruction tying each to the character or place it shows. The person MUST
  be able to write names as they are; they need not know how references are
  numbered.
- **FR-013**: A request carrying references MUST go only to a generator that
  has said it can use them. If none is available it MUST be refused at once,
  with the reason and the offer to ask without them. A reference MUST NOT be
  silently ignored.
- **FR-014**: A view MUST be drawn without the place's other views as
  references.

**Who sees what**

- **FR-020**: Sheets, views, their names and their words MUST be readable
  only by those who may change them (FR-003). A player MUST NOT learn that a
  character or place has references, how many, or what they show, by any
  path: screens, assistants, live updates, direct picture links, copies or
  error messages.
- **FR-021**: A person MUST be able to use as a reference only a character
  or place they may change. Asking for any other MUST be refused in the same
  words whether it is hidden, unreferenced or absent.
- **FR-022**: Rights to every reference MUST be checked when the job is
  asked for, when a worker takes it and when its result is accepted.
- **FR-023**: Before accepting a picture made from a character or place that
  players cannot see, onto a target that players can see, the person (or
  their assistant) MUST be told.
- **FR-024**: A worker MUST be able to fetch only the references of a job it
  holds, only while it holds it.
- **FR-025**: When the chosen generator is shared by someone else, the
  dialog and the assistant's answer MUST say that the reference pictures are
  sent to that person's machine. Spec 125 FR-050 MUST still hold: in
  ThunderForge the sharer sees no more than they do today, plus, for a
  request awaiting their approval, how many references it carries.

**Provenance**

- **FR-030**: A generated picture's record (spec 112 FR-018) MUST also name
  each reference used and which version of it. Those who may see the record
  but may not change a referenced character or place MUST see only that a
  reference was used.
- **FR-031**: An approved sheet or view that was generated MUST carry its
  own record, and one that was uploaded MUST NOT.
- **FR-032**: References MUST fall under the instance's notice-and-takedown
  handling. A reference taken down MUST NOT be usable, and the pictures made
  from it MUST be listed to the administrator answering the notice.
- **FR-033**: References MUST go with a character moved to its player's
  account. Any other copy of a character or entry (a shared character, a
  collection) MUST carry them only when the person making the copy could
  change the original, and MUST otherwise say nothing about them (FR-020).
  References MUST be deleted with their character, entry or world.

**The local AI suite**

- **FR-040**: The suite MUST be able to paint from reference pictures with
  its default model, on the one 24 GB card spec 112 is sized for. The
  default model MUST be under a licence allowing free use and commercial
  use, checked and recorded before it ships. This amends spec 112 FR-007 and
  FR-024 (today's packaged generator and default model).
- **FR-041**: The suite MUST use the shared picture-generation library in
  place of ThunderForge's own copy, which MUST then be removed. The shared
  library for casts and places MUST supply the wording of FR-012, so that a
  later storyboard feature describes them the same way.
- **FR-042**: A worker MUST report whether its model can paint from
  references: yes, no, or not said. The profile's generator list, the
  Generate dialog and the assistant's availability answer MUST show it, as
  spec 116 does for "leave out".
- **FR-043**: Existing keys and shares MUST keep working across the change.
  A worker that has not been updated MUST keep making pictures without
  references.
- **FR-044**: Models downloaded by the old suite MUST NOT be deleted by the
  update; the guide MUST say how to remove them.

**Parity, switches and telemetry**

- **FR-050**: Everything here MUST be doable in the app and through an
  assistant with the same checks (Constitution VIII):

  | In the app | Through an assistant |
  |---|---|
  | Draw a sheet or a view | the same request, for that target |
  | Upload a sheet or a view | an upload link for it |
  | Approve, discard or try again | accept, discard, or ask again |
  | See a character's sheet or a place's views | read them |
  | Rename, reword or reorder views; correct a sheet's short description | edit them |
  | Remove a sheet or a view | remove it |
  | Choose references in Generate | name them in the request |

- **FR-051**: Reading, drawing, naming, wording, ordering, approving and
  using references MUST sit under the existing image-generation assistant
  permission; uploads under the one
  that covers that target's uploads today; removals under the
  content-deletion permission. No permission MUST widen: a connection
  approved before this feature gains no access to a character or entry it
  did not have.
- **FR-052**: The feature MUST have a runtime switch of its own, under spec
  112's. With it off, references are kept but not offered or used, and
  spec 112 behaves as it does today.
- **FR-053**: Telemetry MUST count references by kind, their number per
  request, and refusals by fixed reason. It MUST NOT carry names, words,
  pictures or ids (Constitution VII).

### Key Entities

- **Reference sheet**: the approved picture of how a character looks.
  Belongs to one character; has a short description of what the character
  is, the words it was drawn from (if it was drawn), a version, and
  a generation record if it was generated.
- **Place view**: the approved picture of a location lore entry from one
  standpoint. Has a name, words, an order, a version, and a generation
  record if it was generated.
- **Reference use**: which version of which sheet or view a generation was
  asked with, in what order. Part of that generation's record.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For three characters with approved sheets, ten pictures each
  in different settings: the owner, shown them without names, matches at
  least 27 of 30 to the right character.
- **SC-002**: For two places with approved views, five pictures each in
  different light or weather: the owner says at least 8 of 10 show the same
  place.
- **SC-003**: A Game Master goes from a character with no sheet to an
  approved sheet and a matching portrait in under five minutes on a 24 GB
  card, with one description written.
- **SC-004**: A player, trying every path they have, learns nothing about
  any reference that is not their own character's (tests cover each path in
  FR-020).
- **SC-005**: No request carrying references is ever made without them:
  every such request is either painted from all of them or refused.
- **SC-006**: Everyone with the suite already connected is making pictures
  again after updating without pairing a new key.

## Assumptions

- Only lore entries of the built-in **Location** kind have views. A world's
  own kinds (a "Tavern" kind, say) do not in this version.
- One sheet per character. Alternate looks (disguises, ages) are a later
  addition if asked for.
- Two views of one place agree in words and style, not in every object;
  the generator cannot promise more.
- There is no way to copy a whole world today. If one is added, references
  go with it under FR-033's rule.
- References raise likeness; they do not guarantee it. "Try again" remains
  the answer to a bad picture.
- The proposed default model is FLUX.2 [klein] 4B. The shared session
  reports it as Apache 2.0; planning checks that for itself (FR-040).

## Dependencies

- **The shared crates at v0.6.3 or later**, the first release with the
  cast-and-places library and reference pictures in the picture-generation
  library (released 2026-12-24).
- **An ADR** for changing the packaged generator and default model, amending
  ADR-123, before that work starts (Constitution IV).
- Specs 112 (generation), 116 (reported capabilities), 124 and 125 (who sees
  what, shared generators), 044 and 108 (character and lore pictures), 110
  and 111 (upload links), 015 and 052 (takedown).

## Follow-up specs

1. **Storyboards**: an assistant or a person drafts one from approved
   characters and places; a person edits it. Text only.
2. **Films**: a person approves a storyboard and asks for the film; one shot
   can be retaken alone. Needs its own permission, video checks and storage,
   and licence checks for the video model.
3. **Sound**: voices and music for films, with spec 038.
