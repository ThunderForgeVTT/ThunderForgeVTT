# Feature Specification: An Admin Area You Can Read at a Glance

**Feature Branch**: `115-admin-settings-redesign`

**Created**: 2026-12-17

**Status**: Draft

**Input**: The owner, 2026-12-17: "really reorganize
https://vtt-dev.thunderforge.dev/admin/instance?group=image-generation lol like
the whole admin page I think could benefit from breaking it up into smaller
sections ... focuses on making it more user friendly, wizard / WYSIWYG style for
configuration options, and all with an easy to read overview." And, the same
day: "we need a real proper feature flag section which enables and disables
admin panel sections or sub pages, that's a lot more feature focused."

## Overview

The admin area today is one long scrolling page of eleven sections
(`/admin`, `/admin/configuration`, `/admin/instance`, `/admin/readiness`,
`/admin/mail`, `/admin/storage`, `/admin/security`, `/admin/access`,
`/admin/legal`, `/admin/moderation`, `/admin/play-pauses`). Each section loads
as it comes near the screen; on a desktop the sections are listed in a
collapsible rail, and on a phone in a chip strip pinned under the app header.
That shape was the owner's direction on 2026-12-10 and this spec keeps it.

What the owner is reacting to is inside it:

- **The overview counts rows, not health.** It shows users, worlds, tokens,
  events, policies and storage size. It does not say what is switched on, what
  is broken, or what is waiting for a person. That lives in Readiness, Legal,
  Moderation and Mail, each read separately.
- **Instance settings are a key list.** `/admin/instance` lists every declared
  setting by registry group (Operator, Copyright notices, Legal prose, Realm,
  Support, Access, Features, Mail, Storage, Image generation), one raw field per
  key. Image generation, for example, is four numbers and a block of prose with
  no sense of what they add up to, and switching the feature on happens in a
  different group (Features) from its limits.
- **Related things are scattered.** Image generation's switch is under
  Instance → Features, its limits under Instance → Image generation, and its
  records under Storage. Mail is a section of its own and also a group in
  Instance. Sign-in providers are under Configuration, the two-factor rule under
  Security, and who may register under Access.
- **Features are switches without context.** A feature flag (spec 068) is a
  yes/no setting in a group called Features. Nothing says what it depends on,
  what turning it off changes, or where its configuration is, and the admin
  area shows configuration for features that are off.

This spec reorganises the admin area around what an operator is trying to do:
an overview that answers "is my instance all right, and does anything need
me?", one focused section per job, a feature section that switches whole
features and makes the rest of the admin area follow, and guided setup for the
configurations that take more than one value to get right.

### What it builds on

- **Spec 040 (instance setup) and its settings registry.** Every setting is
  declared in one list on the server with its kind, default, environment
  variable, requirement, group and plain-language description. A value fixed by
  the environment is shown with the variable that fixed it and is not
  editable; every change is recorded with who made it. All of that stays true.
- **Spec 042 (admin portal), User Stories 4 and 5:** one place to configure
  the instance, and a view of what is waiting for a human.
- **Spec 064 (the instance that asks only what it needs).** The first-run
  wizard at `/setup` is built from the registry, one step per group, and only
  asks for the legal apparatus when the instance publishes beyond a world. Its
  field rendering is already shared with the admin settings list. The guided
  setups here reuse that wizard's pieces and rules rather than building a
  second set.
- **Spec 007 (sign-in providers):** providers configured from the environment
  or from the admin area, environment first.
- **Spec 068 (feature flags):** a flag is a boolean setting in the Features
  group, resolved per request, enforced by the server. Hiding a control is a
  courtesy; the server refuses what a flag guards while it is off.
- **Spec 086 (telemetry):** where telemetry goes is fixed by the environment;
  the admin area discloses it read-only.
- **Spec 112 (image generation):** the feature, its limits, connected local
  AI suites, and the generation records an administrator opens to answer a
  notice.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The overview says whether the instance is all right (Priority: P1)

An operator opens the admin area and sees, on one screen and without
scrolling on a desktop, whether their instance is healthy, which features are
on and off, and what needs their attention, each with a link to where it is
dealt with. On a phone the same overview reads top to bottom with the most
urgent things first.

**Why this priority**: It is the owner's "easy to read overview", and the first
thing anyone opening the admin area meets. It is valuable alone: an operator
who only ever looks at the overview still learns when something is wrong.

**Independent Test**: On an instance with mail unconfigured, one moderation case
on a clock, image generation on and book import off, open `/admin` at desktop
and phone widths and confirm the overview reports each of those correctly and
that each item links to the place that resolves it.

**Acceptance Scenarios**:

1. **Given** an instance with no gaps and nothing waiting, **When** an operator
   opens the overview, **Then** it says plainly that everything is in order,
   rather than showing an empty list.
2. **Given** a capability the instance cannot provide (for example, it cannot
   send mail), **When** the overview is shown, **Then** the gap appears under
   "needs attention" with one sentence of what is limited and a link to the
   setup that fixes it.
3. **Given** items waiting for a person (a moderation case with a deadline,
   a legal enquiry, feedback that failed to send on, undelivered mail),
   **When** the overview is shown, **Then** each kind appears with its count,
   the most urgent deadline first, and a link to its queue.
4. **Given** the features this instance has, **When** the overview is shown,
   **Then** each appears with whether it is on or off, and whether that is the
   operator's choice or fixed by the environment.
5. **Given** a part of the instance that is unreachable or failing (the
   database answers but file storage does not), **When** the overview is
   shown, **Then** that part is shown as failing, with the time it was last
   checked and what people on the instance will notice.
6. **Given** a phone-width screen, **When** the overview is shown, **Then**
   nothing is cut off or needs sideways scrolling, and "needs attention"
   comes before the counts.

---

### User Story 2 - Features are switched on and off as features, and the admin area follows (Priority: P1)

An operator opens a **Features** section and sees one card per feature
(image generation, AI assistants, book import, character sheet import, the
public demo, downloading in parts, mail, telemetry and any later feature).
Each card says in plain words what the feature does for people on the
instance, whether it is on, what it needs in order to work, and what turning
it on or off will change. Switching a feature off removes its configuration
from the rest of the admin area; switching it on brings its setup back and,
where the feature needs setting up, starts its guided setup.

**Why this priority**: The owner asked for it by name as "a real proper
feature flag section", and the rest of the redesign depends on it: the admin
area can only show "configuration for what is on" once features are things
the admin area knows about.

**Independent Test**: Turn image generation off from its card; confirm the
image generation section and its nav entry leave the admin area, the overview
lists it as off, and a member is refused generation. Turn it back on; confirm
the section returns with the values it had before and the card offers its
guided setup.

**Acceptance Scenarios**:

1. **Given** the Features section, **When** an operator reads a card, **Then**
   it shows the feature's name, a one- or two-sentence description written for
   an operator, its state, what it depends on, and what changes when it is
   switched (for example "Members will no longer see Generate; pictures already
   made can still be used for their 24 hours").
2. **Given** a feature that is on, **When** the operator switches it off and
   confirms, **Then** the server stops allowing what it guards, the feature's
   configuration section and its nav entry no longer appear in the admin
   area, and the change is recorded with who made it.
3. **Given** a feature that is off, **When** the operator switches it on,
   **Then** its configuration section appears in the admin area, and if the
   feature has a guided setup that has never been completed, the operator is
   offered it right away.
4. **Given** a feature fixed on or off by the environment, **When** its card
   is shown, **Then** it shows the state and the variable that fixed it and
   offers no switch, as every environment-fixed setting does today.
5. **Given** a feature that depends on something not available (image
   generation needs file storage that works), **When** the operator tries to
   switch it on, **Then** the card says what is missing and links to its
   setup. [NEEDS CLARIFICATION: when a feature depends on another *feature*
   that is off, should switching it on also switch the dependency on after
   one confirmation, or refuse until the operator switches the dependency on
   themselves?]
6. **Given** an address inside a switched-off feature's section (a bookmarked
   `/admin/image-generation`), **When** it is opened, **Then** the operator
   lands on that feature's card in the Features section with a sentence saying
   the feature is off, rather than on a blank page or an error.
7. **Given** a feature has records an operator may need for a legal or
   moderation duty (image generation's generation records), **When** the
   feature is off, **Then** those records stay reachable for an operator,
   because switching a feature off does not end a duty about what it already
   did.
8. **Given** a member's session already open, **When** the operator switches
   a feature, **Then** the server enforces the new state on that member's next
   request, as it does today; the operator who switched it sees the change
   without reloading.

---

### User Story 3 - Settings live in small sections, one per job (Priority: P1)

The single "Instance" key list is broken up. Each setting appears in the
section for the job it serves (who runs the instance, sign-in and access,
mail, file storage, image generation, legal and notices, appearance and
welcome), next to the status and actions for that job. An operator looking for
"the daily picture limit" finds it in Image generation, beside its switch and
its records, not in a list of every key.

**Why this priority**: The owner's first ask ("breaking it up into smaller
sections"). It is independently valuable even before any guided setup exists:
the same fields, found where an operator expects them.

**Independent Test**: For every setting the server declares, confirm it can be
reached from exactly one section of the admin area (its home), that its
source, history and environment lock still show, and that it saves exactly as
it does today. Old links such as `/admin/instance?group=image-generation`
land on the new home of that group.

**Acceptance Scenarios**:

1. **Given** the admin area, **When** an operator scans its navigation,
   **Then** each entry names a job in plain words, and no entry is a bare
   registry group name.
2. **Given** any declared setting, **When** the operator opens its home
   section, **Then** the setting shows its value, where the value came from,
   who last changed it, and, when fixed by the environment, the variable that
   fixed it, with no control offered.
3. **Given** a link from before this change (`/admin/instance?group=<group>`,
   `/admin/configuration`, `/admin/readiness`, or another existing section
   address), **When** it is opened, **Then** it lands on the section that now
   holds that group or content.
4. **Given** a new setting declared on the server in an existing group,
   **When** the admin area is next loaded, **Then** the setting appears in
   that group's home section without any change to the admin area.
5. **Given** a phone, **When** an operator moves between sections, **Then**
   the sections are reached from the pinned chip strip and every section's
   controls fit the screen.
6. **Given** an operator who wants to see every setting at once (for
   example to audit what is set from the environment), **When** they open
   **All settings**, **Then** they see the complete list, filterable by
   section, by source and by "not set", each row linking to its home section.

---

### User Story 4 - Multi-step setups are guided, and show what they will do (Priority: P2)

Setting up something that takes several values that only work together (mail,
a sign-in provider, file storage, image generation) is a short guided flow:
one question at a time, in plain language, with sensible defaults filled in,
each value checked as it is entered, a test of the result before it is saved
(a test message, a storage round-trip, a sign-in provider's address check),
and a summary of what the instance will do once it is saved. The same flows
are used whether it is the first time or a later change.

**Why this priority**: The owner's "wizard / WYSIWYG style for configuration
options". It depends on Stories 2 and 3 for a place to live, so it is P2; mail
and file storage are the first, because a wrong value in either breaks the
instance for everyone.

**Independent Test**: With mail unconfigured, run the mail setup: choose a
common provider preset, enter credentials, send a test message, and save.
Confirm the overview stops reporting the mail gap and the values carry their
change records. Repeat with a wrong password and confirm the test fails with a
readable reason and nothing is saved.

**Acceptance Scenarios**:

1. **Given** a guided setup, **When** the operator moves through it, **Then**
   each step asks one thing, explains why in a sentence, and starts from the
   declared default or a preset where one exists.
2. **Given** an invalid value (a port out of range, an address on a reserved
   domain), **When** it is entered, **Then** the step says what is wrong next
   to the field before the operator moves on, using the same rules the server
   applies.
3. **Given** a setup with a test (mail, storage), **When** the operator
   reaches its last step, **Then** they can run the test against the values
   entered, see whether it worked, and read a plain reason when it did not.
4. **Given** a setup's last step, **When** the operator saves, **Then** the
   values are recorded as one change set with who made it, and the section
   shows the new state. [NEEDS CLARIFICATION: should values be saved only at
   the final confirmation, leaving the live configuration untouched until
   then, or saved step by step so an interrupted setup resumes where it
   stopped, as first-run setup does?]
5. **Given** a value in the setup that is fixed by the environment, **When**
   the step is shown, **Then** it shows the fixed value and its variable,
   offers no field, and the flow still completes around it.
6. **Given** an operator who prefers raw fields, **When** they open a
   section, **Then** the individual settings remain editable there without
   going through the guided setup.

---

### User Story 5 - Choices show their effect before they are made (Priority: P2)

Settings whose meaning is hard to picture show what they will do. Limits
are shown as what people will experience ("each person can make 40 pictures a
day; the whole instance, 300"). The realm name, welcome message and theme
choices show a preview of where they appear. Prose for legal pages shows how
the page will read. Enumerated choices are described in words, not codes. The
access policy shows who will be able to register under each option.

**Why this priority**: The "WYSIWYG" half of the request. Each preview is
independent and adds value on its own, so it follows the structure.

**Independent Test**: Change the per-person daily picture limit and confirm the
sentence describing it updates before saving; change the welcome message and
confirm the preview matches what a member then sees.

**Acceptance Scenarios**:

1. **Given** a numeric limit, **When** the operator changes it, **Then** a
   sentence describing its effect on people updates as they type, including
   the special meaning of 0 where one exists.
2. **Given** a setting that changes what members or visitors see (realm name,
   welcome message, legal prose, sign-in buttons), **When** the operator edits
   it, **Then** a preview shows the result as it will appear, at the size of
   the screen being used.
3. **Given** a choice between options, **When** it is shown, **Then** each
   option is described by its consequence for people on the instance, and the
   default is marked.

---

### User Story 6 - Everything else keeps working while it moves (Priority: P3)

Moderation, play pauses, legal enquiries, security, access, telemetry
disclosure and GitHub applications move into the new structure without losing
any behaviour, address or proof they have today.

**Why this priority**: Not new value, but the reorganisation is not done
until nothing was lost on the way.

**Independent Test**: Run the existing admin, moderation, play-pause, access,
mail, telemetry and feature-flag e2e specs against the reorganised area; each
passes with only locator updates.

**Acceptance Scenarios**:

1. **Given** any action available in the admin area before this change,
   **When** the reorganised area is used, **Then** the same action is
   available, with the same server rules and records.
2. **Given** telemetry, **When** the operator opens its card or section,
   **Then** it still discloses what is sent, where, and the two environment
   switches, read-only.

### Edge Cases

- **An instance with nothing configured yet.** The admin area is reachable
  only after first-run setup; the overview then shows the gaps setup allowed
  the operator to skip (storage, mail) as "needs attention".
- **A feature switched off by one operator while another is in its guided
  setup.** The second operator's save is refused with a sentence saying the
  feature was switched off, and nothing is half-saved.
- **Two operators editing the same section.** The later save does not silently
  overwrite: as today, a clean field follows the server's value, and a changed
  field keeps the operator's draft and says the stored value changed.
- **A health check that is slow.** The overview shows the rest of itself at
  once and marks that part as "checking"; it never waits for the slowest part.
- **A setting whose group has no home section yet** (a new group added later).
  It appears in an "Other settings" section so it is never unreachable.
- **A feature with no configuration** (downloading in parts, the demo). Its
  card is the whole of it; switching it adds or removes no section.
- **Switching off a feature members are using right now** (an assistant mid-
  session, a picture being generated). In-flight work follows the feature's own
  spec (a generation in progress is given up); the card's "what changes" text
  says so before the operator confirms.
- **Telemetry.** It is switched only by the environment (Constitution VII); its
  card is always read-only and names `TELEMETRY` and the OTLP endpoint.
- **Mail switched off while invitations by mail are in use.** The card says
  invitations will need to be shared as links, before the operator confirms.
- **Narrow phones (320 px) and large text.** Cards, steps and previews reflow
  to one column; no step needs sideways scrolling.

## Requirements *(mandatory)*

### Functional Requirements

**Structure and navigation**

- **FR-001**: The admin area MUST remain one scrolling page of sections, each
  with its own address, each loaded only as it comes near the screen, listed in
  a collapsible rail on wide screens and a pinned chip strip on phones (the
  owner's 2026-12-10 direction).
- **FR-002**: The admin area MUST be organised into focused sections, each
  named for an operator's job rather than for a registry group or a key prefix.
  The section map is in Appendix A; a section MUST NOT mix settings for
  unrelated jobs.
- **FR-003**: Every setting the server declares MUST have exactly one home
  section, decided by its group, and MUST appear there without changes to the
  admin area when it is declared. A group with no assigned home MUST appear in
  an "Other settings" section.
- **FR-004**: Every existing admin address (`/admin`, `/admin/<section>` for the
  eleven current sections, and `/admin/instance?group=<group>`) MUST continue to
  land on the section that now holds that content, and links inside the product
  that point at a setting (readiness gaps, mail, the overview) MUST land on that
  setting's home.
- **FR-005**: An **All settings** view MUST list every declared setting with its
  value (secrets as set or not set only), source, and last change, filterable
  by section, by source (default, this instance, environment) and by "not set",
  each row linking to its home section. It replaces today's Instance list as
  the place to audit, not as the place to configure.

**Overview**

- **FR-006**: The overview MUST show, in this order: what needs attention,
  the health of the instance's parts, the features and whether each is on, and
  the instance's counts.
- **FR-007**: "Needs attention" MUST include every capability gap readiness
  reports and every non-empty queue of work waiting for a person (moderation
  cases, with those on a deadline first and their deadline shown; legal
  enquiries; feedback not yet sent on; undelivered mail), each with a count and
  a link to where it is resolved. When it is empty it MUST say everything is in
  order.
- **FR-008**: Health MUST report, for each part the instance relies on (the
  database, file storage, mail when on, the telemetry destination as
  configured), whether it is working, when it was last checked, and in one
  sentence what people notice when it is not. Reading the overview MUST NOT
  wait for a slow part.
- **FR-009**: Every item on the overview MUST be readable without colour
  alone, and MUST link to the section that acts on it.

**Features**

- **FR-010**: A **Features** section MUST show one card per feature. A feature
  is every runtime on/off switch the server declares (today the six spec 068
  flags and mail's enabled switch) and every feature switched only by the
  environment (telemetry).
- **FR-011**: Each card MUST show: the feature's name; a plain description of
  what it does for people; its state and whether that state is the operator's
  choice, the default, or fixed by the environment (naming the variable);
  what it depends on and whether each dependency is met; and, before a switch
  is confirmed, what switching it will change for members, visitors and work in
  progress.
- **FR-012**: Switching a feature MUST go through the same server-enforced
  setting, environment precedence and change record as today; a card fixed by
  the environment MUST offer no switch.
- **FR-013**: A feature's name, description, dependencies, effect text and the
  sections and sub-pages it owns MUST be declared once, on the server, beside
  its flag, so that the Features section, the overview and the admin navigation
  cannot disagree. A feature declared without them MUST fail the server's
  tests, as a flag declared without a setting does today.
- **FR-014**: While a feature is off, the admin sections and sub-pages it owns
  MUST NOT appear in the admin navigation or the page, and their addresses MUST
  land on the feature's card with a sentence saying it is off. Records an
  operator needs for a legal or moderation duty (such as generation records
  answering a notice) MUST stay reachable while the feature is off.
- **FR-015**: Switching a feature on MUST make its sections appear without a
  reload for the operator who switched it, and, when the feature has a guided
  setup never completed on this instance, MUST offer to start it.
- **FR-016**: Switching a feature off MUST NOT delete or change its settings
  or the data it produced; switching it back on MUST restore the configuration
  it had. [NEEDS CLARIFICATION: is keeping settings and data on switch-off the
  owner's intent, or should switching off offer to clear the feature's
  settings and data as well?]
- **FR-017**: A feature whose dependency is unmet MUST say which and link to
  its setup; the server MUST refuse to switch on a feature whose required
  dependency is unmet, with the same sentence. (Feature-on-feature dependency
  behaviour: see User Story 2, scenario 5.)

**Guided setup**

- **FR-018**: Guided setups MUST exist for at least mail, file storage, a
  sign-in provider, and image generation, and MUST be reachable from the
  relevant section and from the "needs attention" item for its gap.
- **FR-019**: A guided setup MUST ask one thing per step, explain each in a
  sentence, start from the declared default or a named preset, validate each
  value as it is entered by the same rules the server applies, and skip any
  value fixed by the environment while showing it.
- **FR-020**: A guided setup that can be tested (mail, file storage, a
  sign-in provider's endpoints) MUST let the operator test the entered values
  before saving and MUST report a failure as a readable reason.
- **FR-021**: Saving a guided setup MUST record every value it changed with
  who changed it, as one change set, and MUST end on a summary of what the
  instance now does.
- **FR-022**: Guided setups MUST be built from the same field renderings and
  validation as the first-run wizard (spec 064), so a setting renders and
  validates the same in setup, in its section and in a guided flow.
- **FR-023**: Every setting reachable through a guided setup MUST also remain
  editable on its own in its home section.

**Showing the effect**

- **FR-024**: Numeric limits MUST be accompanied by a sentence of their effect
  on people that updates as the value changes, including what 0 means.
- **FR-025**: Settings that change what members or visitors see (realm name,
  welcome message, legal prose, sign-in buttons and their labels) MUST offer a
  preview of the result before saving.
- **FR-026**: Choices between options MUST describe each option by its
  consequence, and mark the default.

**Every surface**

- **FR-027**: Every section, card, guided step and preview MUST work at every
  width from 320 px phones to wide desktops, in both themes, without sideways
  scrolling, with touch targets of a usable size, and MUST be proved by the
  layout suite at its widths.
- **FR-028**: Every control MUST be reachable and operable by keyboard and
  screen reader, with state announced in words.
- **FR-029**: Only administrators MUST be able to reach any of this; every
  change remains authorised and recorded by the server, never by hiding a
  control.
- **FR-030**: No behaviour, record or server rule available in the admin area
  before this change may be lost; existing admin, moderation, access, mail,
  telemetry and feature-flag proofs MUST pass with only locator changes.

### Key Entities

- **Feature**: a capability of the instance that can be on or off. Has a name,
  description for operators, a switch (a declared setting, or an environment
  variable only), dependencies, the effect of switching it, and the admin
  sections it owns.
- **Admin section**: a focused part of the admin area with an address, a
  name, the setting groups it is home to, and, optionally, the feature that
  owns it.
- **Guided setup**: an ordered set of steps over settings that only make sense
  together, with optional presets, an optional test, and a summary.
- **Attention item**: something the overview reports as needing a person: a
  capability gap, a queue with a count and earliest deadline, or a failing
  part of the instance.
- **Health check**: the state of one part the instance relies on, when it was
  last checked, and what people notice when it fails.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An operator can tell from the overview, within 10 seconds of
  opening the admin area, whether anything needs their attention, on a desktop
  and on a phone.
- **SC-002**: An operator can find any named setting (for example "daily
  picture limit") in at most two navigation actions from the admin area's
  first screen.
- **SC-003**: An operator who has never configured mail can set it up, test it
  and save it through the guided flow in under 3 minutes with a working SMTP
  account at hand.
- **SC-004**: 100% of declared settings are reachable from exactly one home
  section and from All settings; a test fails if one is not.
- **SC-005**: 100% of runtime feature switches have a card with a description,
  dependencies and effect text; a test fails if one is declared without them.
- **SC-006**: Switching a feature off removes 100% of the admin sections it
  owns from the navigation and the page, and switching it back on restores
  them with their previous values.
- **SC-007**: Every pre-existing admin address lands on content (none
  produces a blank page or a not-found).
- **SC-008**: The layout suite reports no overflow, clipping or obscured
  control on any admin section at its six widths in both themes.
- **SC-009**: The admin area's first screen shows its overview no slower than
  today's admin page shows its counts, measured on the same instance.

## Assumptions

- The operator is an administrator; there is one admin role and this spec
  does not add finer-grained admin permissions.
- The settings registry remains the single source of what settings exist,
  their rules and their records. This spec adds what features are and which
  section a group lives in; it does not move settings out of the registry or
  change their environment precedence.
- Guided setups apply to live configuration on an instance already past
  first-run setup. First-run setup (`/setup`) keeps its own flow and order;
  the pieces are shared, not the page.
- Telemetry stays switched only by the environment (Constitution VII).
- Sign-in provider setup keeps spec 007's rule that environment configuration
  wins, and GitHub applications keep being configured whole (spec 040 FR-021).
- "Health" means the parts the instance already knows how to check (database,
  storage round-trip, mail last-send result, telemetry configuration). Uptime
  history and alerting are out of scope.
- Feature dependencies today are on capabilities (file storage, mail) rather
  than on other features; the question in User Story 2 matters once a feature
  depends on another feature.

## Appendix A: Section map

The map an operator reads, top to bottom. "Owned by" means the section
disappears while that feature is off (FR-014).

| Section | What it holds today | Owned by |
|---|---|---|
| Overview | Needs attention, health, features at a glance, counts | — |
| Features | One card per feature (FR-010) | — |
| Instance identity | Realm (name, welcome, appearance, default system), Operator, Support | — |
| Sign-in & access | Sign-in providers, access policy and invitations, two-factor rule, bootstrap record | — |
| Mail | Mail settings, guided setup, test message, outbox | Mail |
| File storage | Storage settings, guided setup, connection test, disk usage | — |
| Image generation | Limits, refused terms, connected local AI suites, generation records | Image generation (records stay reachable, FR-014) |
| AI assistants | Assistants' usage per account | AI assistants |
| Legal & notices | Copyright notices, legal prose, publishing beyond a world, legal enquiries, feedback waiting to be sent on | — |
| Moderation | Takedown cases, repeat-infringer flags | — |
| Play pauses | Pausing a world's live play | — |
| Integrations | GitHub applications, system manifest | — |
| Telemetry | Read-only disclosure | — |
| All settings | Every setting, for audit (FR-005) | — |
