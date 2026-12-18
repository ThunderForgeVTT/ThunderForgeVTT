# Tasks: Connections Page

**Input**: Design documents from `specs/114-connections-page/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md,
contracts/ui.md, quickstart.md

**Tests**: The constitution requires each feature to be proven by its own
slice (Principle VI). So this list includes a Vitest for the kinds list, the
`connections` e2e slice, and updates to the specs that open the old pages.

**Paths**:

- `W/` = `apps/web/src/`
- `E/` = `apps/web/e2e/`
- `S/` = `crates/thunderforge-server/src/`

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on unfinished
  tasks).
- **[Story]**: the user story the task belongs to (US1–US4).

---

## Phase 1: Setup

- [X] T001 Add the `connections` slice to `scripts/e2e/slices.json`:
  - own prefix `connections-`;
  - neighbours `assistants-connect.spec.ts`,
    `image-generation-local-ai.spec.ts`, `image-generation-flag.spec.ts`,
    `image-generation-portrait.spec.ts` (the hint's words),
    `anonymous-shell.spec.ts` and `demo-offered.spec.ts`;
  - a summary naming spec 114;
  - root scripts `e2e:connections` and `e2e:connections:integration`
    (`node ./scripts/e2e-parallel.mjs --shards=1 --slice=connections`) in
    `package.json`.
- [X] T002 [P] Add `"/settings/connections"` to `W/telemetry/routes.ts`
  beside the spec 107 and 112 entries. Keep `/settings/assistants` and
  `/settings/local-ai`, since they still render as redirects.

---

## Phase 2: Foundational (blocks every story)

- [X] T003 Create `W/pages/user/connections/kinds.ts` per data-model.md:
  - the `ConnectionKind` type;
  - `CONNECTION_KINDS`, ordered Assistants (`anchor: "assistants"`,
    `flag: FEATURE_AI_ASSISTANTS`, `legacyPath: "/settings/assistants"`)
    then Local AI suites (`anchor: "local-ai"`,
    `flag: FEATURE_IMAGE_GENERATION`, `legacyPath: "/settings/local-ai"`),
    each with its `Section` as `React.lazy` and its title and description
    from contracts/ui.md;
  - `kindForAnchor(hash)`.

  Add `FEATURE_AI_ASSISTANTS = "feature.ai_assistants"` to
  `W/api/featureFlags.ts` if it is not there.
- [X] T004 [P] Vitest `W/pages/user/connections/kinds.test.ts`:
  - anchors and legacy paths are unique;
  - `kindForAnchor("#assistants")` and `("local-ai")` resolve;
  - `"#nope"` and `""` give `null`;
  - no title or description mentions running a game (FR-015).
- [X] T005 Move the body of `W/pages/user/AssistantsSettingsPage.tsx` into
  `W/pages/user/connections/AssistantsSection.tsx` (default export):
  - keep its hooks, api calls, confirmations and every test id;
  - its `<h1>` becomes an `<h2 id="assistants-heading" tabIndex={-1}>`;
  - drop its `<main>`, `<Container>` and SEO;
  - wrap it in `<section id="assistants" aria-labelledby="assistants-heading"
    data-testid="connections-section-assistants">`;
  - a load failure shows its error with a Retry button inside the section
    (FR-012);
  - each Disconnect button is named for what it disconnects:
    `aria-label="Disconnect {assistant name}"`, e.g. "Disconnect Claude"
    (FR-011);
  - the empty state links to `docs/guides/ai-assistants.md` on GitHub, as
    the local AI page links its guide.
- [X] T006 [P] Move the body of `W/pages/user/LocalAiSuiteSettingsPage.tsx`
  into `W/pages/user/connections/LocalAiSuitesSection.tsx` the same way:
  - anchor `local-ai`, test id `connections-section-local-ai`;
  - keep every `local-ai-key*` and `local-ai-none` test id, the create form,
    the secret shown once and the confirmation;
  - a load failure shows its error with a Retry button inside this section
    only, without touching the assistants section (FR-012);
  - each revoke button is named for the key it disconnects:
    `aria-label="Disconnect {key label}"` (FR-011);
  - remove its own flag check and the `local-ai-off` branch, since the page
    decides now (research R5).

*As built (2026-12-17):* the page draws each section's frame (the
`<section id>` with its test id, the `<h2 tabIndex=-1>` and the kind's
description) from `CONNECTION_KINDS`, and the lazy `Section` is its body.
The heading is then there to focus before the body's code arrives, and
every kind is framed the same way (FR-014). The assistants list moved into a
hook, `W/hooks/useAssistantConnections.ts` (with `refetch` for Retry), so
the section never imports the GraphQL client. `useFeatureFlags()` in
`W/hooks/useFeatureFlag.ts` reports whether the server has answered, so a
deep link to a section is not called "switched off" while flags load.

**Checkpoint**: the sections exist and nothing routes to them yet.

---

## Phase 3: User Story 1 - One place for everything connected (P1) 🎯 MVP

**Goal**: the header menu's Connections entry opens one page listing every
connection, with Disconnect and create working as before.

**Independent Test**: sign in, give the person a minted assistant and a
local AI key, and choose Menu → Connections. Both sections list them, and
Disconnect removes each.

- [X] T007 [US1] Create `W/pages/user/ConnectionsPage.tsx` (default export,
  plus a `connectionsPageSeo` with `canonicalPath: "/settings/connections"`):
  - `<Container><main data-testid="connections-page">` with an `<h1>
    Connections</h1>` and the lead from contracts/ui.md;
  - `<nav aria-label="Connections" data-testid="connections-nav">` linking
    each shown kind's anchor;
  - each shown kind's `<Suspense>`-wrapped `Section` in
    `CONNECTION_KINDS` order, filtered with `useFeatureFlag(kind.flag)` per
    kind. Call the hooks for every kind in fixed order: no conditional
    hooks;
  - `connections-none-offered` when none is shown (FR-013).
- [X] T008 [US1] Route it in `W/routes/pageLoaders.ts` and
  `W/routes/AppRoutes.tsx`: `/settings/connections` as a lazy page inside
  `RequireAuthenticated`, loading text "Loading your connections".
- [X] T009 [US1] Add the **Connections** entry to the header menu in
  `W/components/navigation/AppHeader.tsx`:
  - directly above "Your account" (owner, 2026-12-17; spec Clarifications),
    navigating to `/settings/connections`;
  - the `connections` icon from T028;
  - signed-in only, so absent in the demo build like Sign out.
- [X] T010 [US1] Scroll and focus in `W/pages/user/ConnectionsPage.tsx`:
  - on mount, once the target section has rendered, and on `hashchange`,
    `kindForAnchor(location.hash)` decides;
  - a shown kind: scroll its section into view and focus its heading;
  - a hidden kind: show `connections-kind-off` with "{Title} is switched off
    on this instance." (FR-006, FR-013).
- [X] T011 [US1] E2E `E/connections-page.spec.ts`, desktop:
  - the menu has Connections and it opens the page;
  - a person with a minted assistant (`fixtures/assistants.ts`
    `mintAssistant`) and a local AI key (`fixtures/localAi.ts` `createKey`)
    sees both;
  - the assistant shows its worlds and scopes; Disconnect with Cancel keeps
    it, and with OK removes it;
  - creating a key shows its secret once;
  - revoking a key removes it;
  - each Disconnect is found by its accessible name
    (`getByRole("button", { name: "Disconnect <name>" })`), proving FR-011.

  Turn both flags on with `flagOnForSpec` and `switchAssistantsOn`.

**Checkpoint**: US1 works alone. The old pages still exist until US2.

---

## Phase 4: User Story 2 - Old addresses and links still work (P1)

**Goal**: every old address, card and message leads to the right section and
names Profile → Connections.

**Independent Test**: visit `/settings/assistants` and `/settings/local-ai`
signed in and signed out; follow the welcome card; read the Generate hint
and an assistant's refusal.

- [X] T012 [US2] In `W/routes/AppRoutes.tsx`:
  - replace the `/settings/assistants` and `/settings/local-ai` routes with
    `<Navigate to="/settings/connections#assistants" replace />` and
    `#local-ai`, inside `RequireAuthenticated`;
  - delete `W/pages/user/AssistantsSettingsPage.tsx` and
    `W/pages/user/LocalAiSuiteSettingsPage.tsx` and their `pageLoaders`
    entries;
  - check that signing in returns to the redirect target (research R4).
- [X] T013 [P] [US2] In `W/pages/user/WelcomePage.tsx`, replace the
  Connected assistants and Local AI suite cards with one Connections card:
  - "Assistants and image generators you have connected, and a way to
    disconnect them.";
  - link test id `welcome-connections`;
  - always shown to a signed-in person.

  Remove the image-generation flag read that 112 added for the old card.
- [X] T014 [P] [US2] Words in `W/components/images/GenerateImageButton.tsx`:
  the hint says "Profile → Connections" and links
  `/settings/connections#local-ai`.
  *Superseded 2026-12-17 by T032 (FR-018): the hint is gone, since Generate
  shows only when a suite is connected.*
- [X] T015 [P] [US2] Words in `S/image_generation/admission.rs`
  (`NOT_CONNECTED_MESSAGE`) and `S/image_generation/worker_routes.rs` (the
  revoked-key message): "Profile → Connections". Update the assertions in
  `S/image_generation/tests.rs` and `S/image_generation/tests_mcp.rs`.
- [X] T016 [P] [US2] Words in `apps/thunderforge-local-ai/src/main.rs`
  (the help text and two messages) and `compose.local-ai.yml` (two
  comments): "Profile → Connections".
- [X] T017 [P] [US2] Guides:
  - `docs/guides/ai-assistants.md` (the `/settings/assistants` paragraph and
    "Profile → Local AI suite");
  - `docs/guides/local-ai-suite.md` (both mentions);
  - `W/api/featureFlags.ts`'s doc comment.

  All say Profile → Connections and `/settings/connections`.
- [X] T018 [US2] Update the specs that open the old pages so they go through
  the new address:
  - `E/assistants-connect.spec.ts`;
  - `E/image-generation-local-ai.spec.ts`;
  - `E/image-generation-flag.spec.ts`: `local-ai-off` becomes
    `connections-kind-off`, `welcome-local-ai` becomes the Connections card
    being visible, and the Local AI section is absent when the flag is off;
  - `E/image-generation-portrait.spec.ts`: the hint's words.
- [X] T019 [US2] Extend `E/connections-page.spec.ts`:
  - `/settings/assistants` and `/settings/local-ai` land on their sections
    with the new URL, and `page.goBack()` does not return to the old one;
  - signed out, `/settings/local-ai` → login → back at
    `/settings/connections#local-ai`;
  - the welcome card leads to the page.

---

## Phase 5: User Story 3 - Works on a phone (P2)

**Goal**: the menu entry and every section are usable at 375 px.

**Independent Test**: at 375 × 812, open the menu, reach Connections, read
and disconnect with long names, many worlds and scopes.

- [X] T020 [US3] Make sure the sections wrap in
  `W/pages/user/connections/AssistantsSection.tsx` and
  `LocalAiSuitesSection.tsx`:
  - names, client names and secrets take `[overflow-wrap:anywhere]` and
    `min-w-0`;
  - button rows wrap;
  - Disconnect and Copy keep at least 44 px targets.

  Fix only what the phone pass finds.
- [X] T021 [US3] Add to `E/connections-page.spec.ts` a 375 × 812 test:
  - the menu shows Connections;
  - with a 60-character key name and a client name of 60 characters,
    `document.scrollingElement.scrollWidth <= innerWidth`;
  - Disconnect is in view after scrolling to it and its bounding box is at
    least 44 × 44.

---

## Phase 6: User Story 4 - Room for the next kind (P3)

**Goal**: adding a kind is one list entry and one section.

**Independent Test**: the kinds test and the flag test prove the page reads
only `CONNECTION_KINDS` and that sections are independent.

- [X] T022 [US4] Add to `E/connections-page.spec.ts`:
  - with `feature.image_generation` off, the Local AI section and its nav
    link are absent and Assistants is unchanged;
  - `/settings/local-ai` shows `connections-kind-off`;
  - with both off, `connections-none-offered` shows and the menu entry and
    welcome card remain.

  Restore the flags in `afterAll`.
- [X] T023 [P] [US4] Add a short "Adding a kind of connection" note to
  `CONTRIBUTING.md` (the web section) pointing at `kinds.ts`: one entry, one
  section, nothing else.

---

## Phase 7: Polish & Cross-Cutting

- [X] T024 Run the web checks on the touched files: `tsc --noEmit`, eslint,
  prettier and the Vitest of T004. Run `cargo test -p thunderforge-server
  --lib -- image_generation` for the words, and `cargo check -p
  thunderforge-local-ai`.
  *As run (2026-12-17):* `tsc --noEmit` shows only the missing built
  packages (`@thunderforge/engine`, `pdf`, `sheet-*`) of an unbuilt worktree,
  nothing in a touched file; eslint on every touched web file and e2e spec,
  clean; prettier clean (pre-commit web and ui format); rustfmt clean;
  Vitest `src/telemetry src/components/navigation src/pages/user/connections`
  5 files, 27 tests passed; `node --test e2e-layout/routes.test.ts` 4 passed.
  `cargo test -p thunderforge-server --lib -- image_generation` against
  this checkout's stack (`node scripts/e2e/stack.mjs env`): 31 passed.
  `cargo check -p thunderforge-local-ai`: clean. After T032–T035, Vitest
  `src/components/images src/components/navigation
  src/pages/user/connections`: 3 files, 16 tests passed.
- [ ] T025 By hand per quickstart.md "By hand", at desktop and 375 px in a
  dev instance (Constitution V).
- [X] T026 Proof: run `pnpm e2e:connections` alone with
  `--record-durations`, grep the log for ✘, and record the result and wall
  time here.
  *As run (2026-12-17):* `pnpm e2e:connections -- --record-durations`, one
  shard: 19 passed, 0 failed, 0 flaky, 0 skipped, 253 s (7 specs: the new
  `connections-page.spec.ts` with `assistants-connect`,
  `image-generation-local-ai`, `image-generation-flag`,
  `image-generation-portrait`, `anonymous-shell` and `demo-offered`), with
  T032–T035 in. The first run had one failure: the phone test compared two
  menu items' heights exactly and they differed by half a pixel of layout
  rounding; it now allows a pixel. The other Generate specs, by file
  (`--only=image-generation-provenance.spec.ts,image-generation-targets.spec.ts`):
  2 passed.
  Layout: the mock now takes a per-route `flags` list (`e2e-layout/routes.ts`
  `CoveredRoute.flags`, answered by an `AppQueryRoot.featureFlags` override;
  every other route still sees no flag on), and the three connection routes
  name both flags, so the sections are measured. `LAYOUT_TIER=full
  LAYOUT_ROUTE=/settings/connections,/settings/assistants,/settings/local-ai
  npx playwright test -c e2e-layout/playwright.config.ts`: 115 passed.
- [X] T027 Search the repository for "Profile → Local AI suite",
  "Connected assistants" (as a place name), `/settings/assistants` and
  `/settings/local-ai` outside the redirects, `telemetry/routes.ts` and
  `specs/`. None should remain (SC-004).

---

## Phase 8: Owner addition 2026-12-17 - the menu entry and its icon (US1)

**Goal**: the user menu (top right) has **Connections** directly above
**Your account**, with a clear connections icon, usable by keyboard, screen
reader and touch (spec Clarifications, FR-001).

**Independent Test**: open the menu with the keyboard, arrow to
Connections (the item just above Your account), press Enter, and land on
`/settings/connections`; the same by tap at 375 px.

- [X] T028 [P] [US1] Add a `connections` name to `FantasyIconName` in
  `packages/ui/src/fantasy-icon/FantasyIcon.tsx`, mapped to lucide's
  `Cable` (two plugs joined), and show it in `FantasyIcon.fixtures.tsx` if
  the fixtures list every icon.
- [X] T029 [US1] Move the header menu's item list out of `AppHeader` into a
  pure `W/components/navigation/userMenu.ts` (`userMenuItems({...})`), so
  its order is testable, and use it from `AppHeader`. Behaviour unchanged
  apart from the new entry.
- [X] T030 [P] [US1] Vitest `W/components/navigation/userMenu.test.ts`:
  - signed in: labels in order, Connections directly above Your account,
    with the `connections` icon, and selecting it navigates to
    `/settings/connections`;
  - administrator: the same placement;
  - signed out: no Connections;
  - demo build: no Connections and no Sign out.
- [X] T031 [US1] Extend `E/connections-page.spec.ts`:
  - desktop: the menu's items, read as `menuitem` roles, have Connections
    immediately before Your account, and its icon is an `svg` inside the
    item;
  - keyboard: focus the Menu button, open it with Enter, arrow down to
    Connections, press Enter, and land on `/settings/connections`;
  - 375 × 812: the item is visible, at least as tall as Your account, and a
    tap opens the page.

---

## Phase 9: Owner addition 2026-12-17 - Generate only when ready (FR-018)

**Goal**: an image slot shows Generate only when image generation is on,
one of the person's own suites is connected and they may upload there;
otherwise nothing, and the Connections page teaches connecting.

**Independent Test**: with no suite connected, an actor's portrait slot has
no Generate and no hint; start the worker and Generate appears within
seconds without a reload; stop it and Generate goes away.

- [X] T032 [US2] In `W/components/images/GenerateImageButton.tsx`, render
  Generate only when the flag is on and `imageGenerationStatus.available`
  (callers already render it only where Upload is offered); remove the
  disabled state and the `-why` hint. Keep an open dialog mounted when the
  suite drops, so it shows the job's interrupted state. Put the decision in
  a pure function so it is unit-tested.
- [X] T033 [US2] Poll the status in `W/hooks/useImageGeneration.ts` (every
  5 s while the tab is visible), so Generate appears and disappears within
  seconds of a suite connecting or dropping.
- [X] T034 [P] [US2] Vitest for the decision: flag off, status unknown,
  unavailable, available, and unavailable with the dialog open.
- [X] T035 [US2] E2E: `E/image-generation-portrait.spec.ts` says "no
  Generate button while none is connected; it appears once the worker
  connects", without a reload; `E/image-generation-flag.spec.ts` no longer
  expects Generate with the flag on and no suite.
- [X] T036 [P] Spec 112's `quickstart.md` row "No worker running": no
  Generate button, rather than a disabled one with a hint.

---

## Dependencies & Execution Order

- **Setup (T001–T002)** first. T002 is independent.
- **Foundational (T003–T006)** blocks every story. T005 and T006 are
  parallel, and T004 is parallel once T003 exists.
- **US1 (T007–T011)** needs Phase 2.
- **US2 (T012–T019)** needs US1's page and route. T013–T017 are parallel.
- **US3 (T020–T021)** needs US1.
- **US4 (T022–T023)** needs US1 and T010.
- **Owner addition (T028–T031)**: T028 before T009; T029 with T009; T030
  after T029; T031 with T011.
- **Owner addition (T032–T036)**: T032 and T033 together, then T034 and
  T035; T036 any time.
- **Polish** last.

## Parallel Examples

- Phase 2: T005 (assistants section) ‖ T006 (local AI section) ‖ T004
  (Vitest, after T003).
- US2: T013 (welcome) ‖ T014 (hint) ‖ T015 (server words) ‖ T016 (worker
  words) ‖ T017 (guides).

## Implementation Strategy

1. **MVP**: Phases 1–3. The menu entry and the page with both sections; the
   old pages still exist side by side.
2. **US2**: the redirects and words. The old pages go away and every link
   lands on a section.
3. **US3**: the phone pass.
4. **US4**: the flag and empty-instance behaviour, and the contributor note.
5. Proof: the slice green (T026), recorded here.
