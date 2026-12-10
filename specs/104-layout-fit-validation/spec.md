# Feature Specification: Layout Fit Validation

**Feature Branch**: `104-layout-fit-validation`

**Created**: 2026-12-10

**Status**: Draft

**Input**: User description: "Programmatic layout validation suite: a fast suite
that renders every routed page of the web app against mocked or seeded data
(no server, no database) and proves by assertion, not by a human looking, that
each screen fits. Mocked data only, for speed and determinism: the demo app's
in-browser backend with a seeded world for world pages, and typed mocks for the
pages the demo does not serve (admin portal, account settings, sign-in,
invites). Stress data beside the normal data: very long names, many rows, empty
states, long unbreakable strings. Every page at six widths (320, 390, 768,
1024, 1440, 2560) in light and dark. One shared fit check replacing the ad-hoc
width checks already in the end-to-end suite: no sideways scroll, nothing past
the viewport outside a scroll container, no clipped text, no overlapping
controls, tap targets of at least 24 px, accessibility (WCAG 2.2 AA, contrast
included), nothing hidden under sticky chrome. Pages that load their sections
as they are scrolled to must be scrolled through first. Failures name the
page, width, theme, element and its box, with a screenshot, so nobody eyeballs
passes. Its own slice, minutes to run, cheap enough to gate any UI change.
Pixel screenshot comparison is out of scope at first. The game board's canvas
is excluded from overlap checks."

## Background

On 2026-12-10 the admin portal and the world's pages became one long page each
(the section stream). The first run of the existing end-to-end specs against
them found a phone layout 1,252 px wide on a 390 px screen, navigation labels
overflowing their rail on desktop, and contrast failures in admin panels that
no spec had ever scanned. Each was found only because a spec that happened to
measure width was run against that page, and each took a person reading
screenshots to understand.

Today about ten specs each carry their own copy of a width check, against a
full server and database, for the handful of pages their authors thought to
measure. Every other page, width and kind of content is checked by someone
looking, or not at all.

## Clarifications

### Session 2026-12-10

- Q: Should every page run at all 6 widths × 2 themes × 3 data sets, or should the full grid be reserved for the stress data? → A: The full grid for everything, split into parallel shards so a full run still finishes in under 10 minutes on one machine.
- Q: When should the layout suite run automatically, and should it block? → A: Two tiers. A quick tier (ordinary content at 390 and 1440 px in both themes, empty content at 390 px in light) runs in `make ci`, blocking, whenever a change touches web UI files. The full grid, stress content included, runs in parallel shards on demand, for larger layout changes, and is not part of every run.
- Q: What should move into the new components package in this spec, so each component gets its own isolated stress tests? → A: The shared UI primitives and the shared layout pieces (section stream, page container, nav strip, panels) move into a components package, each with its own isolated stress tests. Moving every reusable component, world feature components included, is the eventual goal and a later spec.
- Q: When the first run finds existing layout problems, should this spec fix them or only record them? → A: Problems in the components package's primitives and layout pieces are fixed in this spec; problems inside individual pages are recorded as known problems, with reasons, and fixed later.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A layout regression is caught before anyone looks (Priority: P1)

A contributor changes a component, a page or shared styling. Before pushing,
they run one command. In a few minutes it renders every page of the app at
phone, tablet, laptop, desktop and ultrawide widths, and fails if any screen
scrolls sideways, has something sticking out past the screen's edge, cuts text
off, puts two controls on top of each other, or has a control too small to tap.

**Why this priority**: This is the whole point: nobody should have to open
sixty screens at six widths to know nothing broke. Every other story builds on
this check existing and running fast.

**Independent Test**: Introduce a known overflow (a fixed 2,000 px wide element
on one page) and run the command: it fails, naming that page, the widths where
it overflows and the element. Remove it: the run passes.

**Acceptance Scenarios**:

1. **Given** a page whose content is wider than a 390 px screen, **When** the
   suite runs, **Then** it fails for that page at 390 px (and any other width
   affected) and names the widest offending element with its measured box.
2. **Given** a table that scrolls sideways inside its own scrolling container,
   **When** the suite runs, **Then** it passes: scrolling inside a container
   meant for it is not an overflow.
3. **Given** a label cut off by its container without the full text being
   available any other way, **When** the suite runs, **Then** it fails and
   names the label.
4. **Given** a label deliberately shortened with an ellipsis whose full text is
   available on hover or to assistive technology, **When** the suite runs,
   **Then** it passes.
5. **Given** two buttons whose boxes overlap, **When** the suite runs, **Then**
   it fails and names both.
6. **Given** a control smaller than 24 by 24 px with no equivalent spacing
   around it, **When** the suite runs, **Then** it fails and names it.
7. **Given** no layout problem anywhere, **When** the suite runs, **Then** it
   finishes in under ten minutes on one machine with no server or database
   running.

---

### User Story 2 - Awkward content is tested, not just tidy content (Priority: P1)

Real worlds have NPCs named "Bartholomew Thistlewood-Grimsby the Unrepentant",
lore pages pasted from elsewhere with URLs that do not break, a fifty-person
roster, and brand-new worlds with nothing in them. The suite renders every
page with ordinary content, and again with stress content: very long names
everywhere a name appears, long unbreakable strings, many rows in every list,
and every list empty.

**Why this priority**: Tidy fixture data hides almost every overflow bug. The
1,252 px phone page found on 2026-12-10 came from content wider than its
column. Without stress content the check passes while the product fails.

**Independent Test**: Run the suite with only the stress content selected; it
renders each page with long names, long unbreakable strings, many rows, and
empty lists, and reports per content set.

**Acceptance Scenarios**:

1. **Given** the stress content, **When** the suite renders a world's page,
   **Then** the world name, NPC names, item names, lore titles and member names
   are all at least 80 characters, and at least one of each is a single
   unbroken word.
2. **Given** the stress content, **When** any list renders, **Then** it holds
   at least 50 rows.
3. **Given** the empty content, **When** any list renders, **Then** it shows
   its empty state, which is checked like everything else.
4. **Given** a failure, **When** it is reported, **Then** the report names
   which content set (ordinary, stress or empty) produced it.

---

### User Story 3 - A failure explains itself (Priority: P1)

When the suite fails, the person reading it learns what broke without
rerunning anything: the page, the width, the theme, the content set, the rule
that failed, the element (by a selector they can search for) and its measured
position and size, beside a screenshot of that screen with the element marked.

**Why this priority**: A check that says only "layout failed" sends someone
back to eyeballing, which is what this replaces.

**Independent Test**: Force one failure of each rule and read only the
report: each names page, width, theme, content set, rule, element and box,
and links a screenshot with the element outlined.

**Acceptance Scenarios**:

1. **Given** any failure, **When** the run ends, **Then** the report lists it
   with page, width, theme, content set, rule, element selector and box.
2. **Given** any failure, **When** the run ends, **Then** a screenshot of that
   exact screen exists with the offending element outlined.
3. **Given** a passing run, **When** it ends, **Then** no screenshots are kept
   and the report is a single summary line per page.

---

### User Story 4 - Every page, including the ones only operators see (Priority: P2)

The suite covers every routed page a person can reach: the world's pages and
their detail pages, character sheets, the admin portal, account settings,
sign-in, sign-up, invites, error and not-found pages. Pages that need a server
for their data get it from mocked answers shaped exactly like the real ones.

**Why this priority**: The admin contrast failures found on 2026-12-10 sat on
pages no spec rendered with a layout check. Coverage has to be the route
table, not the pages someone remembered.

**Independent Test**: Add a new route to the app without adding it to the
suite: the suite fails, saying which route has no layout coverage.

**Acceptance Scenarios**:

1. **Given** the app's route table, **When** the suite runs, **Then** every
   route is either rendered or listed as excluded with a written reason.
2. **Given** a route added to the app and absent from the suite, **When** the
   suite runs, **Then** it fails naming the uncovered route.
3. **Given** the shape of a server answer changes, **When** the mocked answers
   no longer match it, **Then** the project's type check fails before the
   suite ever runs.
4. **Given** a page that loads its sections only as they are scrolled to,
   **When** the suite checks it, **Then** every section has loaded before any
   rule is evaluated.

---

### User Story 5 - Both themes, and what sits under sticky chrome (Priority: P2)

Every screen is checked in light and dark. On pages with a header or nav that
stays pinned while the page scrolls, the suite checks the positions a person
actually lands on (the top, and each section reached from the nav) and fails
if a heading or control sits hidden under the pinned chrome there.

**Why this priority**: Contrast is per theme, and pinned chrome covering a
section's heading is a fault people meet daily on phones.

**Independent Test**: Give one section a scroll margin smaller than the pinned
header and run the suite: it fails, naming the section heading covered at that
landing position.

**Acceptance Scenarios**:

1. **Given** text that passes contrast in light but not in dark, **When** the
   suite runs, **Then** it fails in dark only and says so.
2. **Given** a section reached from the nav whose heading lands under the
   pinned header, **When** the suite runs, **Then** it fails naming the section
   and the width.

---

### User Story 6 - Today's known problems do not block tomorrow's work (Priority: P3)

The first run will find existing problems. Those in the shared primitives
and layout pieces (the admin badges' contrast among them) are fixed in this
feature (FR-016a); each one inside an individual page is recorded once, with
the reason it is accepted for now. The suite fails only on problems not on that
record, and fails if a recorded problem no longer occurs, so the record only
ever shrinks.

**Why this priority**: A gate that is red from day one gets switched off. A
recorded baseline lets the suite gate every change immediately while the old
problems are fixed in their own changes.

**Independent Test**: Record one existing failure; the run passes. Fix the
underlying problem without removing the record; the run fails saying the
record is stale.

**Acceptance Scenarios**:

1. **Given** a recorded known problem, **When** the suite meets it, **Then** it
   reports it as known and does not fail.
2. **Given** a recorded problem that no longer occurs, **When** the suite runs,
   **Then** it fails asking for the record to be removed.
3. **Given** a record entry without a reason, **When** the suite runs, **Then**
   it fails.

---

### User Story 7 - The scattered width checks become one (Priority: P3)

The width checks copied into about ten end-to-end specs are replaced by the
one shared check, so a rule is defined and fixed in one place.

**Why this priority**: Worth doing, but the suite delivers its value without
it; the existing specs keep passing either way.

**Independent Test**: Search the end-to-end specs for their own width
measurements: none remain outside the shared check, and those specs still pass.

**Acceptance Scenarios**:

1. **Given** the existing specs that measure page width, **When** this feature
   is done, **Then** each uses the shared check and none measures width itself.

---

### User Story 8 - Each building block proves itself alone (Priority: P2)

The shared UI primitives (buttons, cards, dialogs, tables, tabs, selects and
the rest) and the shared layout pieces (the section stream, the page
container, the nav strip, panels) live in a components package of their own.
Each is rendered alone, with ordinary and stress input (80-character labels,
unbroken words, 50 rows, nothing at all), at every width and in both themes,
and checked by the same fit rules as a page. A failure names the component and
the input that broke it, not a page that happens to use it.

**Why this priority**: Pages are built from these pieces, so a piece that
overflows breaks every page using it. Testing the piece where it is defined
finds the cause directly and runs faster than any page. It is the first step
toward every reusable component living in the package, which is the eventual
goal and a later spec.

**Independent Test**: Give one primitive a fixed minimum width wider than a
phone and run the component tests alone: they fail naming that component,
the width and the input, with no page rendered and no app built.

**Acceptance Scenarios**:

1. **Given** the components package, **When** its tests run, **Then** every
   component it exports is rendered with ordinary, stress and empty input at
   every width in both themes and checked by the fit rules.
2. **Given** a component exported without layout tests, **When** the tests
   run, **Then** they fail naming the component.
3. **Given** the web app, **When** it is built, **Then** it uses the
   primitives and layout pieces from the package, and its pages look and
   behave as before.
4. **Given** the component tests, **When** they run, **Then** they need no
   app, server or database, and finish in under 2 minutes.

### Edge Cases

- The game board's canvas fills the screen by design and draws its own
  controls: it is excluded from overlap and overflow rules, but the page
  chrome around it is checked.
- Pinned chrome (the app header, the section nav strip) intentionally overlaps
  scrolling content: overlap between pinned chrome and the content scrolling
  beneath it is not a failure; overlap between two controls is.
- A dialog or popover open over the page is intentional stacking; the suite
  checks pages with nothing open, and dialogs only where a route opens one by
  itself.
- Visually hidden elements kept for assistive technology (skip links,
  screen-reader-only text) are not visible boxes and are not checked for
  overflow or size.
- Fonts that load late change text width: every check waits for fonts to
  finish loading.
- Animations and transitions settle before measuring; motion is reduced for
  the run.
- A tap target smaller than 24 px is allowed where WCAG 2.5.8 allows it
  (enough spacing around it, inline text links, essential presentation); the
  rule follows those exceptions.
- A page that needs a signed-in role (Game Master, player, operator) is
  rendered as each role that sees a different layout.
- An ultrawide screen (2560 px) must not stretch content past the page's
  maximum width: content wider than the page cap is reported like overflow.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The suite MUST render every routed page of the web app, or list
  the route as excluded with a written reason; a route in neither list MUST
  fail the run.
- **FR-002**: The suite MUST run with no application server, database, object
  store or network access: all data comes from the demo's in-browser backend
  or from mocked answers.
- **FR-003**: Mocked answers MUST be checked against the shape of the real
  answers at type-check time, so a change in the real shape fails before the
  suite runs.
- **FR-004**: The suite MUST provide three content sets for every page:
  ordinary, stress (names of 80+ characters including unbroken single words,
  lists of 50+ rows, long unbreakable strings in free text) and empty.
- **FR-005**: The suite MUST check every page at widths 320, 390, 768, 1024,
  1440 and 2560 px, in light and dark themes, with every content set: the
  full grid, with no combination skipped.
- **FR-005a**: The suite MUST split the full grid into parallel shards that
  share no state, so the shards together finish within SC-001 on one machine.
- **FR-006**: The shared fit check MUST fail when the document scrolls
  sideways.
- **FR-007**: The shared fit check MUST fail when a visible element extends
  past the viewport's left or right edge, unless an ancestor scrolls sideways
  by design.
- **FR-008**: The shared fit check MUST fail when visible text is clipped by
  its container, unless the full text is available to the reader another way
  (a tooltip or an accessible name).
- **FR-009**: The shared fit check MUST fail when two visible interactive
  elements overlap, excluding pinned chrome over scrolling content and the
  game board's canvas.
- **FR-010**: The shared fit check MUST fail when an interactive element is
  smaller than 24 by 24 CSS px, with the exceptions WCAG 2.5.8 allows.
- **FR-011**: The shared fit check MUST run an accessibility scan to WCAG 2.2
  AA, contrast included, in each theme.
- **FR-012**: On pages with pinned chrome, the suite MUST check each landing
  position reachable from the page's own navigation and fail when a section
  heading or control lies under the pinned chrome there.
- **FR-013**: On pages that load sections as they are scrolled to, every
  section MUST be loaded before any rule is evaluated.
- **FR-014**: Each failure MUST be reported with page, width, theme, content
  set, role, rule, element selector and measured box, and a screenshot of the
  screen with the element outlined.
- **FR-015**: A passing run MUST keep no screenshots and report one summary
  line per page.
- **FR-016**: The suite MUST support a record of known problems, each with a
  reason; a recorded problem MUST NOT fail the run, a record entry whose
  problem no longer occurs MUST fail the run, and an entry without a reason
  MUST fail the run.
- **FR-016a**: Problems the first run finds in the components package's
  primitives or layout pieces (the admin badges' contrast among them) MUST be
  fixed in this feature, not recorded; only problems inside individual pages
  may be recorded as known problems.
- **FR-017**: The suite MUST run as its own standalone slice (constitution
  principle VI), selectable by page, width, theme or content set for a quick
  local check.
- **FR-017a**: The suite MUST offer a quick tier: ordinary content at 390 and
  1440 px in both themes, and empty content at 390 px in light.
- **FR-017b**: The quick tier MUST run in the local CI command, blocking,
  whenever a change touches web UI files (the web app, the demo app, shared UI
  packages or styles), and MUST NOT run for changes that touch none of them.
- **FR-017c**: The full grid (FR-005), stress content included, MUST be
  runnable on demand as parallel shards, and MUST NOT be part of the quick tier
  or of every CI run.
- **FR-018**: Pages whose layout differs by role MUST be rendered as each such
  role (operator, Game Master, player, signed out).
- **FR-019**: The end-to-end specs that measure layout themselves MUST use the
  shared fit check instead.
- **FR-019a**: The shared UI primitives and the shared layout pieces (the
  section stream, page container, nav strip and panels) MUST live in a
  components package, and the web app MUST use them from there with no change
  to how its pages look or behave.
- **FR-019b**: Every component the package exports MUST be rendered alone
  with ordinary, stress and empty input, at every width in both themes, and
  checked by the same fit rules as pages; an exported component without such
  tests MUST fail the run.
- **FR-019c**: The component tests MUST run without the web app, a server or
  a database, as their own slice, and MUST also run in the quick tier when the
  components package changes.
- **FR-020**: The suite MUST be deterministic: the same code and content give
  the same result on every run, with fonts loaded, motion reduced and time
  fixed.

### Key Entities

- **Route**: a page address in the app's route table, with the roles that see
  it and whether it is covered or excluded (with reason).
- **Content set**: ordinary, stress or empty data for every page, served by
  the demo backend or mocked answers.
- **Screen**: one route rendered at one width, theme, role and content set; the
  unit a rule is checked against.
- **Rule**: one fit check (sideways scroll, past the edge, clipped text,
  overlap, tap size, accessibility, under pinned chrome).
- **Finding**: a rule failing on a screen, with the element, its box and a
  screenshot.
- **Component**: a primitive or layout piece exported by the components
  package, with its ordinary, stress and empty inputs.
- **Known problem**: a recorded finding accepted for now, with its reason.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A full run (every page, six widths, two themes, three content
  sets, every role) finishes in under 10 minutes on one developer machine
  using parallel shards; a run of one page finishes in under 1 minute.
- **SC-001a**: The quick tier finishes in under 3 minutes on one developer
  machine.
- **SC-002**: 100% of routes in the app's route table are rendered or
  excluded with a reason.
- **SC-003**: Each of the three layout defects found by hand on 2026-12-10
  (the 1,252 px phone page, the overflowing nav labels, the untested admin
  contrast) is caught by the suite when reintroduced.
- **SC-004**: Ten consecutive runs on unchanged code give identical results.
- **SC-005**: A failure report alone lets a reader name the broken element and
  where it is without opening the app, in every seeded failure case.
- **SC-006**: No end-to-end spec outside the shared check measures layout
  itself.
- **SC-007**: The known-problems record never grows without a reviewed reason
  and reaches zero entries as the existing problems are fixed.
- **SC-008**: 100% of the components package's exports have isolated layout
  tests, and those tests finish in under 2 minutes.

## Assumptions

- The demo app (`apps/demo`) and its in-browser backend serve the world pages;
  pages the demo refuses (admin portal, account settings, authentication,
  invites) are served by mocked server answers in the test run.
- The existing Playwright tooling, accessibility fixture and slice runner are
  reused; the suite is a new slice beside them, not a replacement for the
  integration suite, which still proves behaviour against a real server.
- Pixel-by-pixel screenshot comparison is out of scope for this feature;
  structural rules catch overflow without the font and GPU flakiness of image
  diffs. A few golden screenshots may follow in a later spec.
- The game board's canvas content is out of scope; its surrounding chrome is
  in scope.
- World feature components (the play dock, character sheets, compendium
  parts and the like) stay in the web app for this spec and are covered by
  page tests; moving every reusable component into the package is the
  eventual goal and a later spec.
- Existing problems found by the first run in shared primitives and layout
  pieces are fixed in this feature; those inside individual pages are recorded
  as known problems and fixed in their own changes.
- Widths are chosen to cover a small phone (320), a common phone (390), a
  tablet (768), a small laptop (1024), a desktop (1440) and an ultrawide
  (2560); heights follow each device class.
