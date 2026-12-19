# Feature Specification: Character View and Edit Modes

**Feature Branch**: `120-character-view-edit-modes`

**Created**: 2026-12-19

**Status**: Draft

**Input**: Project owner (2026-12-19): "Improve the GM view of a player so it's
more organized and fits on a multitude of resolutions nicely, and have 2 modes:
view mode where markdown is rendered and all, and an edit mode — in edit mode
an upload sheet button and all. These modes should also be for the player's
view of their character, with an upload sheet button that can add and remove
skills/abilities from their profile, the works, as their character evolves."

## Context

### What already exists, and is not respecified here

- **Spec 010 / 031 / 063**: one character page per actor, reachable at a view
  address and an edit address. Who may edit is the server's answer
  (Game Master, owner, an explicit share, or the player holding the character:
  a claim grants Editor). A viewer sent to the edit address lands on view.
- **Spec 032 / 048 / 100**: each game system draws its own sheet inside the
  page (D&D 5e and Roll for Shoes contribute their own; the other systems use
  the declared sheet). The 5e sheet already lays itself out by the width it is
  given, and shows every value as text when it may not be edited.
- **Spec 048 / 118 / 119**: bringing a character in from a sheet (a PDF, or a
  D&D Beyond link where that switch is on): a review that says what each value
  becomes, what content is added, what differs from the world's, what has left
  the sheet and is removed, and what play state (hit points, slots spent) is
  kept. Imports are versioned and a Game Master may roll one back. Content the
  world does not hold yet is staged for the Game Master, who alone adopts or
  declines it; until then the sheet marks it "awaiting the GM".
- **Spec 105**: the description is shown as Markdown, rendered by the server
  with its links resolved for the reader.

### What is wrong today

- The page reads as a stack of cards in the order they were added over many
  specs. The way in to an import, the D&D Beyond link controls, the Game
  Master's switches and the character's own content compete at one level.
- View and edit differ only in whether inputs are drawn. The 5e sheet's
  editing hints ("Edit to tick proficiencies") show while reading; the sheet's
  long text (notes, backstory, beliefs, a Roll for Shoes description) is shown
  as raw text, so Markdown a player wrote reads as asterisks and hashes.
- Bringing in a sheet sits beside "Edit" in view mode, under a name ("Bring in
  a sheet") that does not say a re-upload is how a character keeps up with
  their play. After accepting, nothing on the character page says what the
  re-import did.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The Game Master reads a player's character at a glance (Priority: P1)

A Game Master opens a player's character from the Players screen to check it
before a session. The page reads first: who the character is (portrait, name,
kind, who plays it, system), then the sheet in clear regions (core stats,
combat, skills and saves, spells, features, inventory, persona and notes),
then what links to them and their history. Long text is rendered as Markdown.
Nothing on the character itself is an input. It reads well on the Game
Master's phone, laptop and a 2560-pixel monitor.

**Why this priority**: it is the owner's first ask and every other story
builds on the page's structure.

**Independent Test**: open a 5e character with notes written in Markdown, in
view mode, as the Game Master at 390, 768, 1280, 1920 and 2560 pixels wide:
the page does not scroll sideways, the identity, sheet and history regions are
visible, the notes show a heading and bold text rendered, and the sheet holds
no inputs.

**Acceptance Scenarios**:

1. **Given** a character whose notes contain `## Allies` and `**Mirt**`,
   **When** the Game Master opens it in view mode, **Then** "Allies" is a
   heading and "Mirt" is bold, and no `#` or `*` characters show.
2. **Given** notes containing `<script>` or an `<img onerror>` element,
   **When** they are shown, **Then** no script runs and the markup is shown
   as text or dropped, never executed.
3. **Given** any width from 360 to 2560 pixels, **When** the page is shown,
   **Then** nothing scrolls sideways and no region is cut off.
4. **Given** view mode, **When** the 5e sheet is shown, **Then** the regions'
   editing hints are not shown and regions with nothing in them collapse into
   one line naming them.

---

### User Story 2 - Edit mode is explicit, and holds the sheet upload (Priority: P1)

Someone who may edit the character switches the page from View to Edit with
one control that always says which mode is on. In edit mode the character's
fields are editable, the editing hints return, and a "Sheet" panel offers
**Upload sheet** (the existing PDF import, review and apply) and, where the
D&D Beyond switch is on, the character's D&D Beyond link with **Resync**.
The panel says in plain words what a re-upload does: values change to the new
sheet's, new spells, features and items are added, ones no longer on the sheet
are removed, play state is kept unless chosen otherwise, and content the world
lacks waits for the Game Master. Leaving edit mode returns to view.

**Why this priority**: the owner asked for the two modes and for the upload to
live in edit mode.

**Independent Test**: as the Game Master on a 5e character, switch to Edit:
the mode control shows Edit as current, the Upload sheet button is present and
opens the import for this character; switch back to View: the upload button
and inputs are gone.

**Acceptance Scenarios**:

1. **Given** view mode and edit rights, **When** the person chooses Edit,
   **Then** the address becomes the edit address, the mode control marks Edit
   as current and the sheet is editable.
2. **Given** edit mode, the sheet import switch on, and a system that reads
   sheets, **When** the Sheet panel is shown, **Then** it holds Upload sheet,
   which opens this character's import review.
3. **Given** the import switch off, or a system that reads no sheets, **When**
   edit mode is shown, **Then** no Upload sheet button is offered and the
   panel does not promise one.
4. **Given** no edit rights, **When** the page is shown, **Then** no mode
   control and no upload are offered, and the edit address sends the person to
   view.

---

### User Story 3 - The player keeps their own character up to date (Priority: P1)

A player opens their own character. They get the same page, the same two
modes, and in edit mode the same Upload sheet button. They upload the newer
sheet after levelling up; the review shows what is added, changed and
removed; they accept. Back on their character, a short notice says what the
upload did (for example "Version 3 brought in: 4 values changed, 2 added,
1 removed, 2 await the GM"), the sheet shows the new state, and pieces the
world does not hold yet are marked "awaiting the GM". The player cannot adopt
them; the Game Master decides.

**Why this priority**: the owner named the player's view as needing the same
modes and the upload "as their character evolves".

**Independent Test**: as a player holding a 5e character, open it, switch to
Edit, choose Upload sheet, accept a sheet; land on view mode with the notice;
staged pieces show as awaiting the GM and offer no adopt action.

**Acceptance Scenarios**:

1. **Given** a player holding a character, **When** they open it, **Then** the
   mode control is offered and edit mode holds Upload sheet.
2. **Given** a player who does not hold the character and has no share,
   **When** they open it, **Then** they see view mode only, with no Edit and
   no Upload sheet.
3. **Given** a re-import accepted, **When** the person returns to the page,
   **Then** a notice states the counts of values changed, content added,
   content removed and content awaiting the GM, and can be dismissed.
4. **Given** staged content on the character, **When** the player looks at
   the sheet, **Then** each piece is marked awaiting or declined and no control
   to adopt it is shown to them.

---

### User Story 4 - The review says what a re-upload changes, up front (Priority: P2)

Before accepting, the review opens with one summary line counting what the
upload will do: values that change, content added, content removed, content
that will wait for the Game Master, and play values kept. The detailed rows
follow as today.

**Why this priority**: the review already holds every detail; the summary
makes "how my character evolves" legible at a glance.

**Independent Test**: review a re-import that adds, changes and removes
content; the summary shows each count matching the rows below it.

**Acceptance Scenarios**:

1. **Given** a review, **When** it is shown, **Then** a summary states the
   number of changing values, added, removed and staged content, and kept
   play values, omitting any count that is zero.
2. **Given** a first import, **When** the summary is shown, **Then** it reads
   as what the sheet writes rather than what changes.

---

### User Story 5 - Every system keeps working (Priority: P2)

Roll for Shoes and the declared-sheet systems get the same page and modes. In
Roll for Shoes the description is rendered as Markdown in view mode, and
rolling skills still works from view mode as it does today. A system without
its own sheet still shows the page with its declared sheet.

**Why this priority**: 5e and Roll for Shoes are the two systems that must be
field-test ready; the others must keep working.

**Independent Test**: open a Roll for Shoes character in view and edit mode at
390 and 1280 pixels: no sideways scroll, the description renders Markdown in
view, edit mode allows changing it and shows Upload sheet where the system
reads sheets.

**Acceptance Scenarios**:

1. **Given** a Roll for Shoes character with a description in Markdown,
   **When** it is viewed, **Then** the Markdown is rendered.
2. **Given** a Roll for Shoes character in view mode, **When** the holder
   rolls a skill, **Then** the roll works as before.

---

### User Story 6 - A character dies, and a new one takes their place (Priority: P1)

*Added by the owner on 2026-12-19:* "If the player chooses to upload a PDF and
the names don't match, we should ask them: do they really wish to overwrite
this whole character? If yes, the old character fades to black before being
replaced by the new character. It handles the death of one PC and the birth
of a new one in games where a PC dies."

A player's character has died. They upload the sheet of their new character
onto the same seat. Because the sheet names someone else, the review stops
before writing and asks, plainly, whether this sheet replaces the old
character entirely. If they replace, everything is overwritten, play state
included, the old character fades to black, and the new character
fades in. If they cancel, nothing changes. The Game Master can still roll the
replacement back and the old character returns.

**Why this priority**: the owner asked for it directly; without it a re-upload
of a different character silently blends two people (the new sheet's values
with the old one's hit points and spent uses).

**Independent Test**: a character brought in from one sheet; upload a sheet
naming someone else; the confirmation names both; Cancel leaves the
character unchanged; Replace overwrites every value including play state,
and the Game Master's rollback brings the old character back.

**Acceptance Scenarios**:

1. **Given** a character brought in from a sheet as "Isolde Maraven", **When**
   a sheet naming "Brannoc Vell" is accepted, **Then** before anything is
   written the page asks the replacement question naming both, and the
   focused action is **Cancel**, not Replace.
2. **Given** that question, **When** the person chooses Cancel, **Then**
   nothing is written and the review stays open.
3. **Given** that question, **When** the person chooses Replace, **Then** the
   import is applied with every play value overwritten (hit points, spent
   uses and hit dice, spell slots spent), content from the old sheet that is
   not on the new one is removed, the name becomes the new sheet's, and the
   old description is cleared.
4. **Given** a replacement applied, **When** it succeeds, **Then** the old
   character fades to black and the new character's page fades in (about two
   seconds in all, never blocking for longer); **When** the person prefers
   reduced motion, **Then** the page switches with no fade beyond a brief
   cross-fade; **When** the apply fails, **Then** no fade plays and the
   failure is shown in the review.
5. **Given** a replacement applied, **When** the Game Master rolls back to
   before it, **Then** the old character's name, values and play state return.
6. **Given** a character that was never filled in (no sheet brought in before
   and almost nothing recorded, such as a placeholder named "ex"), **When** a
   sheet with another name is accepted, **Then** no replacement question is
   asked: the review's name choice applies as today.
7. **Given** names that differ only in letter case or spacing ("ex" and
   " EX "), **When** a sheet is accepted, **Then** they count as the same
   name.
8. **Given** the review's own name choice set to keep the current name,
   **When** the sheet is accepted, **Then** no replacement question is asked:
   the person has said it is the same character.

### User Story 7 - Bringing a D&D Beyond character in says how to make its PDF first (Priority: P2)

*Added by the owner on 2026-12-19:* D&D Beyond serves a character's sheet PDF
only after someone makes it on the character's page (the anvil icon, then
What's Next, then Export as PDF). Until then the link import fails as not
found. The page should say so where the link is pasted, and the failure should
lead with the same steps.

**Why this priority**: the first D&D Beyond import of most characters fails
without it, and the reason given today (privacy) is usually not the cause.

**Independent Test**: open a character's import with the D&D Beyond import on;
the steps sit beside the link field. Start an import of a character with no
exported PDF; the failure leads with the steps, then privacy.

**Acceptance Scenarios**:

1. **Given** the D&D Beyond import is on, **When** a person sees the link
   field (the import page, the Sheet panel's link control, Connections),
   **Then** short help lists: select the anvil icon, then What's Next, then
   Export as PDF, then paste the link.
2. **Given** a Game Master importing a player's character, **When** they read
   the help, **Then** it says the download uses their own D&D Beyond username
   and reaches characters in their D&D Beyond campaign once the PDF has been
   exported.
3. **Given** an import whose sheet is not there, **When** it fails, **Then**
   the message leads with "D&D Beyond hasn't made this sheet's PDF yet, or the
   character isn't public", gives the steps, then names privacy as the other
   cause.

---

### Edge Cases

- A Game Master's table switches (visible to players, unique, lock the look,
  player claiming) are about the table, not the character's content: they stay
  usable from view mode, grouped in one "Game Master" panel, so a Game Master
  does not have to enter edit mode to hide an NPC.
- Access changes while the page is open (the claim is released): the page
  re-reads the actor; if edit rights are gone, the mode control and upload
  disappear, and the server refuses any write regardless.
- A sheet import applied by someone else while the page is open: the page
  refreshes as today; the notice is shown only to the person who accepted.
- Empty text: notes, persona and descriptions with nothing written show a
  quiet "Nothing written yet" rather than an empty box.
- Very long words or links in Markdown (a URL with no spaces) wrap rather than
  widen the page.
- Markdown links open safely: only web and mail links are kept; anything else
  is dropped; external links open in a new tab without access to the opener.
- A character with no system, or a system with no sheet: the page shows
  identity, description, inventory, abilities and history with no sheet
  region and no upload.

## Requirements *(mandatory)*

### Functional Requirements

**Modes**

- **FR-001**: The character page MUST have two modes, View and Edit, each at
  its own address, with View the default.
- **FR-002**: A person with edit rights MUST see a single mode control that
  shows which mode is current and switches to the other; it MUST be reachable
  by keyboard and announce the current mode to assistive technology.
- **FR-003**: A person without edit rights MUST NOT be offered the mode
  control, and the edit address MUST send them to view (unchanged).
- **FR-004**: In view mode the character's own content (sheet, name,
  description, persona, notes) MUST be shown without inputs.
- **FR-005**: In edit mode the character's fields MUST be editable as today
  (name, description, kind; the system sheet's fields).

**Layout**

- **FR-006**: The page MUST be organised as: a header (name, kind, who plays
  it, system, AI-assisted mark, mode control, the page's actions); a rail
  (portrait and token, description, in edit mode the Sheet panel, the sheet
  history, then the Game Master panel); and a main column (the system sheet,
  the character's checks, inventory and abilities, then its rolls, lore, log
  and links). Below the wide layout's breakpoint the rail comes first and the
  main column follows.
- **FR-007**: The page MUST NOT scroll sideways at any width from 360 to 2560
  pixels, and every region MUST remain visible (not clipped) at those widths.
- **FR-008**: The Game Master's table switches MUST be grouped in one panel
  titled "Game Master", shown only to a Game Master, usable in both modes.

**Rich text**

- **FR-009**: In view mode, the sheet's long text (5e notes and persona
  paragraphs, the Roll for Shoes description) MUST be rendered as Markdown
  (headings, emphasis, lists, links, quotes, code).
- **FR-010**: Rendered Markdown MUST NOT execute or render raw HTML from the
  text; only web (http, https) and mail links are kept, and external links
  open in a new tab without opener access.
- **FR-011**: The description MUST continue to be rendered by the server, with
  its in-world links resolved (unchanged).

**5e sheet in view mode**

- **FR-012**: The 5e sheet MUST hide its regions' editing hints in view mode
  and show them in edit mode.
- **FR-013**: In view mode, a 5e region with nothing recorded (spellcasting
  with no casting ability and no slots; defences, proficiencies, features,
  persona, notes, coins and classes with nothing in them) MUST be left out and
  named in one line ("Nothing recorded for: Spellcasting, Coins"), so nothing
  is hidden silently. Identity, ability scores, combat and skills are always
  shown.

**Sheet upload and evolution**

- **FR-014**: In edit mode, where the sheet-import switch is on and the
  character's system reads sheets, a "Sheet" panel MUST offer **Upload sheet**,
  which opens this character's import review (spec 048, unchanged).
- **FR-015**: Where the D&D Beyond switch is also on, the Sheet panel MUST hold
  the character's D&D Beyond link controls and Resync (spec 118, unchanged).
- **FR-016**: The Sheet panel MUST explain, in plain words, what a re-upload
  does: values change, new content is added, content no longer on the sheet is
  removed, play state is kept unless chosen otherwise, and content the world
  lacks waits for the Game Master.
- **FR-017**: The sheet upload and D&D Beyond controls MUST NOT be offered in
  view mode.
- **FR-018**: The import review MUST open with a summary of counts: values
  that change, content added, content removed, content that will await the
  Game Master, and play values kept; zero counts are omitted.
- **FR-019**: After accepting an import, the person MUST land on the
  character's view mode with a dismissible notice stating the same counts.
- **FR-020**: The sheet history (versions and rollbacks) MUST remain visible in
  both modes to those who see it today; rolling back stays the Game Master's.

**Staged content**

- **FR-021**: Staged content MUST stay marked "awaiting the GM" or "declined by
  the GM" on the sheet; the character page MUST NOT offer a player any way to
  adopt or decline it.

**Systems**

- **FR-022**: The modes, layout and upload MUST work for every bundled system;
  5e and Roll for Shoes MUST meet FR-007, FR-009 and FR-014.
- **FR-023**: User-facing text MUST say "collection", never "pack" or
  "bundle", wherever such content is named.

**Replacing a character (User Story 6)**

- **FR-024**: When a sheet is accepted (from a file or a D&D Beyond link) and
  the name it would give the character differs from the character's current
  name, compared without regard to letter case or surrounding and repeated
  spaces, the system MUST ask the replacement question before writing,
  unless the character was never filled in (FR-025).
- **FR-025**: A character counts as never filled in when no sheet has been
  brought onto it before and fewer than three of the values the sheet would
  write hold anything today (the name aside).
- **FR-026**: The question MUST name both characters, say what replacing
  does, offer **Replace** and **Cancel**, and focus Cancel when it opens.
  Copy:
  - Title: "A different character"
  - Body: "This sheet is for **{new name}**, not {old name}. Replace
    {old name} entirely?"
  - What happens: "Every value on the sheet is overwritten. Play state starts
    fresh: hit points, spent uses, hit dice and spell slots. Spells, features
    and items from {old name}'s sheet that are not on this one are removed.
    The description is cleared."
  - Reassurance: "{old name} is not lost: the Game Master can roll this back
    from the sheet history."
  - Actions: "Replace {old name}" and "Cancel".
- **FR-027**: Replace MUST apply the import with every play value the system
  declares chosen for overwrite, and clear the description. A play value the
  new sheet does not record (most sheets leave current hit points blank) MUST
  start fresh: the old value is taken off and the system's default applies.
- **FR-028**: Cancel MUST write nothing and return to the review.
- **FR-029**: After a successful replacement, the person who replaced MUST see
  the old character fade to black (the screen darkens over their name and
  the words "{old name}'s story has ended."), then the new character's page
  fade in with "{new name} joins the
  table.", taking no more than about two seconds and never stopping them
  from using the page afterwards. With reduced motion preferred, the switch
  MUST be immediate or a brief cross-fade. Nothing plays on a failure.
- **FR-030**: Other people watching the character (the Game Master's open
  page) MUST see it update as on any import, without the fade.
- **FR-031**: The replacement MUST be recorded in the sheet history like any
  import, so the Game Master's rollback restores the old character.

- **FR-032**: Wherever the D&D Beyond link import is offered (the import
  page's link panel, the Sheet panel's link control while there is no link or
  it is being changed, Connections), the page MUST show the export steps in
  words, with no picture of D&D Beyond's interface: select the anvil icon,
  then What's Next, then Export as PDF, then paste the link. It MUST say the
  download uses the importing person's own D&D Beyond username, and that a
  Game Master reaches characters in their D&D Beyond campaign once the PDF
  has been exported.
- **FR-033**: A link import that fails as not found MUST say: "D&D Beyond
  hasn't made this sheet's PDF yet, or the character isn't public. On D&D
  Beyond, open the character, select the anvil icon, then What's Next, then
  Export as PDF, and try again. If it still isn't found, the character may be
  private: make it public on D&D Beyond, or check the link and your username
  on Connections. A Game Master's username reaches characters in their own
  D&D Beyond campaign."
- **FR-034**: The D&D Beyond import guide MUST give the same steps, before
  the first import and before a resync after a level up.

### Key Entities

- **Character page mode**: View or Edit; part of the page address.
- **Import summary**: counts derived from an import review: values changing,
  content added, removed, staged, play values kept. Not stored; shown in the
  review and once on the page after accepting.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: At 390, 768, 1280, 1920 and 2560 pixels, the character page in
  both modes, for the Game Master and for the player, has zero sideways
  scroll, and its identity, sheet and history regions are visible.
- **SC-002**: In view mode, the 5e sheet contains zero inputs, and Markdown in
  notes renders headings and emphasis with no Markdown punctuation showing.
- **SC-003**: Markdown containing script or event-handler markup executes
  nothing and renders no element from it (proved by unit tests).
- **SC-004**: A player holding a character reaches its Upload sheet in two
  actions from the character page (Edit, Upload sheet).
- **SC-005**: Every existing sheet-import, D&D Beyond import and character
  page end-to-end check that this spec touches passes after the change.
- **SC-006**: Accepting a sheet that names a different character writes
  nothing until Replace is chosen (Cancel leaves zero changes), and a
  rollback after Replace restores the old character's name and hit points.

## Assumptions

Decisions taken in place of owner answers (the owner could not be asked):

- **No runtime feature flag.** This redesigns an existing page; it adds no
  capability, no data and no outward call. The upload it surfaces is already
  behind `feature.sheet_import` (and D&D Beyond behind its own switch).
- **Modes stay addresses** (`/view`, `/edit`), as today, rather than a toggle
  held in page state: links to either keep working, and the browser's back
  button leaves edit mode.
- **The Game Master's table switches stay usable from view mode**, grouped in
  one panel, rather than moving to edit mode: they are about the table, not
  the character's content, and hiding an NPC should not need edit mode.
- **The sheet history stays in both modes**: it is a record of the character,
  and the Game Master's rollback lives there.
- **"Upload sheet"** is the button's name on the character page; the import
  page keeps its heading. The Players screen's own way in to an import is
  unchanged.
- **Play-state actions stay in edit mode and the play dock** as today (spending
  a slot, hit points): view mode is for reading. Roll for Shoes keeps rolling
  in view mode, as it does today, because rolling is reading the sheet at the
  table, not editing it.
- **Markdown is rendered in the browser** for sheet text (the server renders
  only descriptions), with raw HTML escaped and the output sanitised again.
- **Empty 5e regions collapse only in view mode**; edit mode shows every
  region so there is somewhere to write.
- **The notice after an import** is shown to the person who accepted it, once,
  and is not stored.
- **"Never filled in" (User Story 6)** is: no sheet brought in before, and
  fewer than three of the sheet's values held today. A placeholder such as
  spec 118's "ex" has none; a hand-made character with class, level and
  scores has many and gets the question. The threshold is the decision; it
  can move if play shows otherwise.
- **The question is asked on the person's side**, before the apply call; the
  server's apply is unchanged and still checks permissions. An assistant's
  import (spec 118) is not asked.
- **Clearing the description on Replace**: a D&D Beyond job clears it in the
  same write (spec 118's switch). A file upload has no such switch, so the
  page clears it with an ordinary update straight after the apply; the import
  snapshot was taken before, so a rollback restores the description too.
- **Content on a character that never had a sheet** (attached by hand) is not
  removed by a replacement: only what came from the old sheet is, because
  that is what the import tracks. The copy says so.
- **The fade is local** to whoever replaced. Other clients learn of an import
  through the same sheet-changed event as any import, which does not say it
  was a replacement; they update without the fade.
- **The Players screen's own import way in** gets the same question, since it
  opens the same review.
