# Feature Specification: Connections Page

**Feature Branch**: `114-connections-page`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "A Connections page in the profile. The user menu
dropdown is overhauled so it has a Connections entry leading to one page,
/settings/connections, that gathers every outside connection a person has
made: MCP assistant connections (spec 107), Local AI suite connections (spec
112), and room for future kinds of connection without redesign. The current
pages become sections of, or redirect to, the Connections page, and the
welcome page cards point there. It must work on a phone the way the rest of
the profile does. Feature-flagged sections stay hidden when their flag is
off."

## Background

A person can connect two kinds of outside thing to their ThunderForge account
today, and each has its own page, reached only from a card on the welcome
page:

- **Assistants** (spec 107, `/settings/assistants`): AI assistants connected
  over MCP. Each shows its name, the worlds it reaches and as whom (Game
  Master or a character), what it may do (its scopes), when it was connected
  and last used, its recent calls, and Disconnect.
- **Local AI suites** (spec 112, `/settings/local-ai`): image generators on
  the person's own machine. Each key shows its name, whether it is connected
  now, the model it reported, when it was last seen, and Disconnect; a new
  key is made there and its secret shown once.

The header's menu (welcome hall or admin command center, world archive, your
account, the demo, sign out) leads to neither. Someone who wants to see what
can act for them has to know which card on which page to look for, and every
new kind of connection would add another card and another page.

AI in ThunderForge assists a human Game Master and never replaces one. This
page lists and controls what a person has connected; it adds no new kind of
AI and suggests none.

## Clarifications

### Session 2026-12-17

- Q: Where does the Connections entry sit in the header menu, and how is it
  marked? → A: The owner: "there's a menu button in the upper right hand
  corner above the Your Account item; can we get a Connections [item] which
  takes us to the new connections page, with a nice connections logo." So the
  entry sits directly above "Your account" (not after it), opens
  `/settings/connections`, and carries a clear connections icon (a cable with
  two plugs) from the menu's own icon set, beside the other entries' icons.
- Q: Should an image slot still show a disabled Generate button, with how to
  connect, when no local AI suite is connected? → A: No. The owner: "if the
  user has a local agent connected via the mcp with image generation turned
  on we should display a button on the page to generate image but only if
  the prerequisites all connected". Generate shows only when image
  generation is on, one of the person's own suites is connected (the
  server says generation is available), and the person may upload to that
  slot; otherwise the slot shows nothing about generating. The Connections
  page is where a person learns how to connect. A dialog already open stays
  open if the suite drops, showing what happened to its picture.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One place for everything connected (Priority: P1)

A person opens the header menu, chooses **Connections**, and sees every
outside connection on their account on one page, grouped by kind: their
assistants and their local AI suites. Each connection says what it is, what
it may reach, when it was last used, and offers Disconnect, exactly as the
separate pages do today.

**Why this priority**: The point of the feature. Seeing at a glance what can
act for you, and cutting any of it off, is a safety control; it should be one
menu choice away from anywhere.

**Independent Test**: Sign in as a person with one assistant connection and
one local AI key, choose Connections from the header menu, and check both
appear with their details and Disconnect works for each.

**Acceptance Scenarios**:

1. **Given** a signed-in person, **When** they open the header menu, **Then**
   it has a Connections entry with a connections icon directly above "Your
   account", and choosing it, by pointer or by keyboard, opens the
   Connections page.
2. **Given** a person with assistant connections and local AI keys, **When**
   they open the Connections page, **Then** they see an Assistants section and
   a Local AI suites section, each listing its connections with every detail
   the old pages showed (for assistants: name, worlds and as whom, scopes,
   connected and last used, recent calls with "more"; for suites: name,
   connected now or not, model, last seen).
3. **Given** a listed connection, **When** the person chooses Disconnect and
   confirms, **Then** it stops working at once and leaves the list; choosing
   Cancel changes nothing.
4. **Given** a person with no connections of a kind, **When** they open the
   page, **Then** that section says so in a sentence and says how to make one
   (for assistants, a link to the guide; for suites, the create-a-key form).
5. **Given** a person on the Connections page, **When** they create a local
   AI key, **Then** its secret is shown once, with the same warning and copy
   control as today, and the new key appears in the list.

---

### User Story 2 - Old addresses and links still work (Priority: P1)

Bookmarks, the guides, server messages and the welcome page's cards all
point at the old pages. They keep working and land on the right section of
the Connections page, and the words that tell people where to go name the
new place.

**Why this priority**: Breaking a link to the place where you revoke access
is a safety regression, and assistants already quote these words to people
("connect it under Profile → Local AI suite").

**Independent Test**: Visit `/settings/assistants` and `/settings/local-ai`
directly and check each lands on the Connections page at its section; follow
each welcome page card and check the same.

**Acceptance Scenarios**:

1. **Given** a signed-in person, **When** they visit `/settings/assistants`,
   **Then** they arrive at the Connections page with the Assistants section in
   view, and the address bar shows the Connections page's address for that
   section.
2. **Given** a signed-in person, **When** they visit `/settings/local-ai`,
   **Then** they arrive at the Connections page with the Local AI suites
   section in view.
3. **Given** a signed-out visitor, **When** they visit any of the three
   addresses, **Then** they are asked to sign in and return to the
   Connections page at the same section afterwards.
4. **Given** the welcome page, **When** the person looks for assistants or
   their local AI suite, **Then** one Connections card replaces the two
   separate cards and leads to the Connections page.
5. **Given** any message the product shows or sends that tells a person where
   to connect or disconnect something (the server's "no image generator is
   connected" refusal an assistant relays, the guides), **When** it is read, **Then** it names
   **Profile → Connections** (or the Connections page), not the old page
   names.

---

### User Story 3 - Works on a phone (Priority: P2)

A person on a phone opens the menu, reaches Connections and disconnects an
assistant with their thumb, with nothing cut off, overlapping or needing a
sideways scroll.

**Why this priority**: The reason to disconnect something is often urgent
and away from a desk. The rest of the profile already works on a phone, and
this page must not be the exception.

**Independent Test**: At a 375 px wide viewport, open the menu, choose
Connections, and check every section, detail and button is readable and
reachable without horizontal scrolling, with long names and many worlds.

**Acceptance Scenarios**:

1. **Given** a 375 px wide screen, **When** the person opens the header menu,
   **Then** Connections is visible and has a touch target at least as large as
   the menu's other entries.
2. **Given** a 375 px wide screen and a connection with a long client name,
   many worlds and many scopes, **When** the Connections page is shown,
   **Then** nothing overflows the screen sideways and Disconnect stays
   reachable.
3. **Given** a phone, **When** a local AI key's secret is shown once, **Then**
   it wraps rather than overflows and can be copied with one tap.

---

### User Story 4 - Room for the next kind of connection (Priority: P3)

When ThunderForge gains a new kind of outside connection, it appears as one
more section on the same page, built the same way, without moving or
renaming the existing ones, and without a new menu entry or a new welcome
card.

**Why this priority**: Not visible to people now, but it is what keeps the
menu and the welcome page from growing a card per feature.

**Independent Test**: Review that each section is self-contained (its own
heading, empty state, list and Disconnect) and that the page decides which
sections to show from one list, so adding a section is adding an entry to
that list.

**Acceptance Scenarios**:

1. **Given** the Connections page, **When** its sections are listed, **Then**
   each has a heading, a one-sentence description of what that kind of
   connection can do, its list, its empty state, and its own anchor that an
   address can point at.
2. **Given** a section whose feature is switched off, **When** the page is
   shown, **Then** that section is absent, and the page's other sections and
   the in-page navigation are unaffected.

---

### Edge Cases

- **Both features off**: if assistants and image generation are both switched
  off on the instance, the menu entry and welcome card are still offered, and
  the page says plainly that this instance offers no outside connections at
  the moment.
- **A feature switched off with connections left**: the section is hidden
  while its feature is off. Connections of that kind cannot act while it is
  off (the instance refuses them), and they reappear, unchanged, when it is
  switched back on.
- **Deep link to a hidden section**: visiting `/settings/local-ai` (or the
  section's anchor) while image generation is off lands on the Connections
  page with a one-line note that the instance has image generation switched
  off, rather than an empty page or an error.
- **Loading fails for one kind**: if one section's list cannot be loaded, that
  section shows the error with a way to try again; the other sections still
  show theirs.
- **Disconnect while it is in use**: disconnecting a local AI suite that is
  making a picture stops that picture, and the confirmation says so (as
  today); disconnecting an assistant mid-call ends its access at once.
- **Demo visitor**: the demo build has no account, so it shows no Connections
  entry, as it shows no Sign out today.
- **Administrator**: an administrator's own Connections page shows only their
  own connections; the instance-wide view of suites and generations stays in
  the admin area.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The header menu MUST offer a **Connections** entry to every
  signed-in person (not in the demo build), leading to the Connections page.
  It MUST sit directly above "Your account", MUST carry a connections icon
  from the menu's icon set (decorative: the entry's accessible name is its
  label "Connections"), and MUST be reachable and chosen with the keyboard
  (arrow keys and Enter), announced as a menu item by a screen reader, and
  usable by touch on a phone. The menu's existing entries stay, in their
  order.
- **FR-002**: The Connections page MUST be at `/settings/connections`, require
  sign-in, and show one section per kind of outside connection the instance
  offers: **Assistants** and **Local AI suites**.
- **FR-003**: The Assistants section MUST show, for each of the person's
  assistant connections, everything `/settings/assistants` shows today (client
  name, worlds and as whom, scopes with their explanations, connected and last
  used, recent calls with "more", the 90-day note) and MUST offer Disconnect
  with the same confirmation and effect.
- **FR-004**: The Local AI suites section MUST show, for each of the person's
  keys, everything `/settings/local-ai` shows today (name, connected now or
  not, model label, last seen) and MUST offer creating a key (secret shown
  once, with its warning and copy control) and Disconnect with the same
  confirmation and effect, including the limit of five keys.
- **FR-005**: A section MUST be shown only while its feature is switched on
  for the instance: Assistants under `feature.ai_assistants`, Local AI suites
  under `feature.image_generation`.
- **FR-006**: Each section MUST be reachable by its own address
  (`/settings/connections#assistants`, `/settings/connections#local-ai`), and
  the page MUST scroll that section into view and move focus to its heading on
  arrival.
- **FR-007**: `/settings/assistants` and `/settings/local-ai` MUST redirect to
  the Connections page at the matching section, replacing the address in the
  browser's history so Back does not bounce. Signing in on the way MUST return
  the person to the same section.
- **FR-008**: The welcome page MUST replace its separate Connected assistants
  and Local AI suite cards with one **Connections** card leading to the
  Connections page. The card MUST be shown whenever the menu entry is.
- **FR-009**: Every user-facing text that names where to connect or
  disconnect an assistant or a local AI suite MUST name the Connections page
  ("Profile → Connections"): the server's refusal when no generator is connected, the assistants and local AI
  suite guides, and the README if it names them.
- **FR-010**: The page MUST be usable at a 375 px wide viewport: no
  horizontal scrolling, long names and secrets wrap, and every control keeps a
  touch target at least 44 by 44 CSS px.
- **FR-011**: The page MUST be reachable and operable by keyboard and screen
  reader: one page heading, a heading per section, an in-page list of the
  sections shown, and each Disconnect named with what it disconnects
  ("Disconnect Claude").
- **FR-012**: Each section MUST load and fail independently; a failure in one
  shows an error and a retry in that section only.
- **FR-013**: When no section is shown (every connection feature off), the
  page MUST say that this instance offers no outside connections at the
  moment. When a redirect or anchor names a hidden section, the page MUST say
  that feature is switched off on this instance.
- **FR-014**: Adding a kind of connection MUST need only a new section: the
  page MUST decide which sections to show, in what order, from one list, and
  sections MUST NOT depend on one another.
- **FR-015**: Nothing on the page MAY add, describe or suggest an AI that runs
  a game in place of a Game Master. Section descriptions say what each kind of
  connection does for the person, in the terms the existing pages use.
- **FR-016**: The change MUST NOT alter what a connection can do, how it is
  made through an assistant's consent screen, or how it is revoked on the
  server. The server and its data are unchanged apart from the wording of
  FR-009.
- **FR-017**: The page's code MUST load only when the page is visited (as the
  pages it replaces do), and each section's data MUST be fetched only when
  that section is shown.
- **FR-018** (owner, 2026-12-17): An image slot's **Generate** button MUST be
  shown only while every prerequisite holds: image generation is switched on,
  one of the person's own local AI suites is connected (generation is
  available to them), and the person may upload to that slot. Otherwise the
  slot MUST show neither a disabled Generate nor a hint about connecting.
  The button MUST appear within a few seconds of a suite connecting, and go
  away within a few seconds of it disconnecting, without a reload. A
  Generate dialog already open MUST stay open if the suite drops, showing
  the picture's interrupted state.

### Key Entities

- **Connection kind**: a kind of outside thing a person can connect to their
  account. Has a name, a one-sentence description, an anchor, the feature
  flag that offers it, and a section that lists, makes (where the kind is
  made here) and disconnects connections of that kind. Today: Assistants,
  Local AI suites.
- **Assistant connection** (spec 107): unchanged.
- **Local AI suite key** (spec 112): unchanged.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From any page of the signed-in product, a person reaches the
  list of everything connected to their account in two interactions (open the
  menu, choose Connections).
- **SC-002**: A person disconnects any one connection in at most three
  interactions from the Connections page (Disconnect, confirm), on a desktop
  and at a 375 px wide viewport alike.
- **SC-003**: Every old address and every welcome page card that led to an
  assistants or local AI page leads to the right section of the Connections
  page: 100% of them, with none ending on an error or an empty page.
- **SC-004**: No user-facing text names the old pages as where to connect or
  disconnect something: a search of the product's messages and guides finds
  none.
- **SC-005**: At a 375 px wide viewport the page never scrolls sideways, with
  a 60-character client name, ten worlds and every scope.
- **SC-006**: Adding a third kind of connection later touches the list of
  kinds and adds one section; the menu, the welcome page and the other
  sections need no change.

## Assumptions

- **Profile**: "the profile" means the signed-in person's own settings pages
  under `/settings/*`. The Connections page sits beside them and looks like
  them; the other settings pages (account, security, storage, feedback,
  standing) are not regrouped by this spec.
- **Menu**: the header menu keeps its current entries and order, with
  Connections added directly above "Your account" (owner, 2026-12-17). A
  wider redesign of the menu or a
  settings navigation shared by every settings page is out of scope; this
  spec adds the entry and the page.
- **Flags**: the web hides a section whose flag is off, as spec 112's owner
  decision does for the local AI suite. The server already refuses
  connections of a switched-off kind, so a hidden section hides nothing that
  could act.
- **Welcome page**: the one Connections card is shown even when both features
  are off, since the menu entry is; the page then says no connections are
  offered (FR-013).
- **Wording**: the server's "no image generator is connected" message changes
  its words only. Assistants quote it, so the new words reach people through
  them too.
- **No new data**: connections, keys, scopes and their rules are those of
  specs 107 and 112.
- **Testing**: proven in e2e at desktop and phone widths in the slices that
  own the assistants and local AI pages today, plus a layout case for the
  page's sections at stress sizes.
