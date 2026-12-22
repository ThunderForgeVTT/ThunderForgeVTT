# Feature Specification: Dice From the Shared Crate, in ThunderForge's Dialect

**Feature Branch**: `128-mbr-dice`

**Created**: 2026-12-22

**Status**: Draft

**Input**: Project owner, 2026-12-22: replace `crates/thunderforge-dice` with
the shared crate `mbr-dice` v0.6.1 ("let it know about the formula reqs so it
can support it then we can roll it out in our repo"). The shared team shipped
a ThunderForge dialect for it in v0.6.1; this spec rolls it out.

## Context

ThunderForge reads and rolls dice formulas in many places: the `rollDice`
mutation and its validator, combat attacks and saves, rerolls and Luck
Points (replays), the D&D 5e pack's attack facets (which rewrite a formula's
dice), the dice throw drawn on the board and its readout, the browser dice
the demo, landing page and engine sandbox roll with, and the Discord posts
that describe a roll. Every one of these today goes through ThunderForge's
own dice engine.

The shared crate `mbr-dice` now does the same job for every project. Read in
its ThunderForge dialect, each formula ThunderForge accepts means what it did
and the same seed rolls the same dice. Read in its default dialect, some
formulas give different results (for example `6d6xcs>=5`) and some become
errors (`dc`). ThunderForge must therefore never use the default dialect.

What the dialect changes, as the shared team reported it:

- Newer notation now parses: `flip` (a coin), `d%`, `!`, `xp`, `xs`, `i`,
  `d{faces}`, and labels such as `2d6[fire]`. `flip` can no longer be a
  placeholder name.
- A modifier's number over 4,294,967,295 is refused.
- When a die has the same counting modifier twice (`6d6cs3cs5`), the dice
  breakdown marks dice by the first, where ours marked them by the last. Both
  engines always counted the first.
- A pool's total can come out as 0 where ours stored -0.
- The three limit refusals (too long, too deep, die too large) become parse
  errors with different wording.

Findings made while writing this spec:

- **No `flip` placeholder.** No pack, sheet, system rule or stored formula
  shape in this repository uses `flip` (any case) as a placeholder name.
  There is no owner decision to record.
- **Messages matched on.** Nothing in the web app or the e2e suite matches a
  dice refusal's wording. The server's own limit tests match "longer than
  1000 characters" and "nested too deeply"; the dice crate's tests also match
  "more than 10000 sides".

## Clarifications

### Session 2026-12-22

Decided (recorded as decisions, not open questions):

- **Refusal wording stays as it is.** What a user reads when a formula is
  refused stays word for word what it is today, including the three limit
  refusals. ThunderForge maps the shared crate's limit refusals back to its
  own wording; no owner decision is needed because nothing visible changes.
- **A thin ThunderForge dice crate stays.** The old engine is removed. In its
  place a small crate of the same name re-exports the shared crate's types
  and offers only dialect-pinned entry points, so a call site cannot reach the
  default dialect by accident. The browser build of it pins the dialect too,
  so no page has to remember to ask for it.
- **The newer notation is accepted where formulas are typed.** The dialect
  accepts it, so `rollDice` does too. Dice of listed faces, penetrating
  explosions, implosions and labels are carried through to every surface that
  shows a roll, rather than refused.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Every roll reads and rolls as it did (Priority: P1)

A player or Game Master rolls a formula, attacks, makes a save, rerolls a
die or spends a Luck Point. The formula means what it meant yesterday, the
same seed gives the same dice, and the result is stored and shown as before.

**Why this priority**: Rolls are the core of play. A silent change in what a
formula means would change outcomes at the table.

**Independent Test**: Roll a recorded corpus of formulas with fixed seeds
through the new dice and compare against results recorded from the old
engine before it was removed.

**Acceptance Scenarios**:

1. **Given** a formula from the corpus and a seed, **When** it is rolled,
   **Then** the dice, steps, kept flags, values and result equal those the
   old engine recorded for that seed (a -0 total compares equal to 0).
2. **Given** a formula the old engine refused, **When** it is validated or
   rolled, **Then** it is refused with the same words.
3. **Given** an attack, save, reroll or Luck Point, **When** it is made,
   **Then** its dice and outcome match the old engine's for the same seed.

---

### User Story 2 - Stored rolls keep loading and showing (Priority: P1)

A world has months of stored roll records and formulas. After the change
they load, display, replay and post to Discord unchanged, with no data
migration.

**Why this priority**: History that stops loading is data loss to a user.

**Independent Test**: Load synthetic record fixtures shaped like every kind
of stored roll (before and after explosion steps, Fate, coins, dropped dice,
success counts) and check what each surface shows.

**Acceptance Scenarios**:

1. **Given** a stored roll record without steps, **When** it loads, **Then**
   it reads as before and shows the same values.
2. **Given** a stored roll, **When** it is rerolled or replayed, **Then** the
   dice it keeps are its own.
3. **Given** stored formulas from packs and sheets, **When** they are
   validated, **Then** every one still validates.

---

### User Story 3 - Labels are shown, never run (Priority: P2)

A player types `2d6[<b>fire</b>] + 1d8[**cold**]`. Wherever the roll is
shown (the roll log, the dice readout on the board, the Discord post) the
label reads as the text typed, never as markup.

**Why this priority**: Labels are new, and they are text anyone in a world
can type.

**Independent Test**: Render rolls whose labels hold markup on each surface
and check the text shown.

**Acceptance Scenarios**:

1. **Given** a label holding HTML, **When** the roll log shows the roll,
   **Then** the text appears literally and no element is created from it.
2. **Given** a label holding Discord markdown, **When** the roll is posted,
   **Then** the markdown characters are escaped and our own markup (struck
   dropped dice) still works.
3. **Given** a label holding a placeholder's name or non-ASCII text, **When**
   the board's readout shows it, **Then** the placeholder is not substituted
   inside the label and the text is shown in the engine's ASCII font safely.

---

### User Story 4 - No call site can use the wrong dialect (Priority: P2)

A developer adds a new place that parses a formula. If it would use the
shared crate's default dialect, the lint or a test fails.

**Why this priority**: The dialect difference is silent; only a check keeps
it from coming back.

**Independent Test**: Add a call to a default-dialect entry point and watch
the lint fail; depend on the shared crate from another crate and watch the
test fail.

**Acceptance Scenarios**:

1. **Given** code that calls a default-dialect entry point, **When** the lint
   runs, **Then** it fails naming the dialect-pinned replacement.
2. **Given** a crate other than ThunderForge's dice crate depending on the
   shared crate directly, **When** the tests run, **Then** one fails.

### Edge Cases

- A formula of exactly 1,000 characters reads; 1,001 is refused.
- Nesting 32 deep reads; 33 is refused; deep input on a small thread stack
  is refused rather than overflowing it.
- `4294967297d6` is refused, never wrapped to one die; `1d10001` is refused
  when rolled; `1d10000` rolls.
- A modifier number over 4,294,967,295 is refused (new; no stored formula
  has one).
- A pool whose total is zero stores 0, not -0; displays read the same.
- `6d6cs3cs5`: the breakdown marks dice by the first condition.
- A die of listed faces, a penetrating or imploding chain, and a label reach
  the GraphQL roll, the roll log, the board's throw and Discord without
  breaking any of them.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every place ThunderForge parses, rolls, explains, rewrites or
  replays a formula MUST use the ThunderForge dialect: the `rollDice` and
  `validateDiceFormula` resolvers, combat attack and save rolls, reroll and
  Luck Point replays, pack formula rewriting (D&D 5e facets and any other
  pack), the board's dice throw and readout, and the browser dice used by the
  demo, landing page and engine sandbox. The Discord companion does not parse
  formulas; the server writes its posts.
- **FR-002**: A lint or test MUST fail when any code calls a default-dialect
  entry point of the shared crate, or when any crate other than ThunderForge's
  dice crate depends on the shared crate directly.
- **FR-003**: Stored formulas and stored roll records MUST keep loading,
  showing and replaying unchanged, with no data migration. This is proved
  with synthetic fixtures; no data is copied from any running instance.
- **FR-004**: The same formula and seed MUST give the same dice and result as
  the old engine, proved against results recorded from the old engine before
  its removal, over a corpus drawn from our own tests and packs.
- **FR-005**: A refusal's wording MUST stay what users read today, including
  "formula is longer than 1000 characters", "formula is nested too deeply
  (more than 32 levels)" and "a die may not have more than 10000 sides".
- **FR-006**: The limits MUST hold: 1,000 characters, depth 32, 10,000 sides,
  1,000 dice, 100 extra rolls per die. The limit tests already on main and
  the server's `rollDice` limit tests MUST pass unchanged in what they assert.
- **FR-007**: A label MUST be shown as literal text on every surface: escaped
  as markup in the web roll log, escaped as markdown in Discord posts, not
  substituted and ASCII-safe in the board's readout. Each surface has a test.
- **FR-008**: Dice of listed faces, penetrating and imploding chain steps and
  per-die labels MUST be represented on the GraphQL roll, so a roll using the
  newer notation is shown, not dropped or mislabelled.
- **FR-009**: The old engine MUST be removed. What stays under the old crate's
  name is only a dialect-pinning wrapper and the browser build that pins it.
- **FR-010**: The shared crate MUST be depended on by git tag `v0.6.1` only,
  never by path or branch.

### Key Entities

- **Formula**: text a person or pack wrote; stored as written.
- **Roll record**: a stored resolution (dice, steps, kept, values, result)
  beside the formula and the bindings used.
- **Label**: text a person typed after a dice term; part of the formula and
  of each die it names.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of the recorded corpus rolls to the same dice and result
  as the old engine for the same seed.
- **SC-002**: 100% of the synthetic stored-record fixtures load and show the
  same values as before.
- **SC-003**: Zero call sites use the default dialect, and the check that
  says so fails when one is added.
- **SC-004**: Every refusal a user can see reads word for word as before.
- **SC-005**: The roll, combat, rules and exploding-dice journeys pass end to
  end.

## Assumptions

- The shared crate's ThunderForge dialect behaves as its guide states; where
  it differs, the differences are the ones listed in Context.
- New records may store 0 where -0 was stored before; readers compare values,
  not text, so this is not a migration.
- A breakdown that marks dice by the first of two repeated counting
  conditions is acceptable; no pack writes such a formula.
- The browser seed generator stays ThunderForge's own, so a page's seed rolls
  the same dice as before.
