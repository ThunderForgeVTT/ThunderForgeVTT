---
description: "Tasks for spec 104: layout fit validation"
---

# Tasks: Layout Fit Validation

**Input**: `specs/104-layout-fit-validation/` (plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md)

**Tests**: The feature *is* a test suite. Its own correctness is proven by node tests of the pure rule geometry and by the planted-defect scenarios in quickstart.md, which are tasks below.

**Organization**: By user story. US1–US3 (P1) make the MVP: the fit check, the web-hosted page suite, stress content and self-explaining failures.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Create `packages/layout-fit/` (`package.json` named `@thunderforge/layout-fit`, `"type": "module"`, exports `./src/index.ts`, scripts `test` = `node --test src/*.test.ts`, `typecheck`; deps `@axe-core/playwright`, peer `@playwright/test`; `tsconfig.json` strict, matching `packages/hero-builder/tsconfig.json`)
- [x] T002 [P] Create `apps/web/e2e-layout/playwright.config.ts`: `testDir` `.`, two `webServer`s (the web app's `vite preview` and the demo's `vite preview`, free ports from env with defaults), `reducedMotion: "reduce"`, `locale: "en-US"`, `timezoneId: "UTC"`, the demo's GPU launch flags and `DBUS_SYSTEM_BUS_ADDRESS`, `fullyParallel: true`, screenshots off (the fit check attaches its own)
- [x] T003 [P] Add root `package.json` scripts: `layout:fixtures`, `e2e:layout` (= `e2e:layout:standalone`), `e2e:layout:standalone` (quick tier), `e2e:layout:full` (full grid, sharded via `scripts/layout-full.mjs`); add the `layout` slice to `scripts/e2e/slices.json` (paths `apps/web/e2e-layout/**`, `packages/layout-fit/**`, `packages/ui/**`, standalone only)
  - Done (2026-12-12): all four scripts run (`layout:fixtures` 5/5, `e2e:layout` in `make ci`, `e2e:layout:full` 1596 tests). The slice owns `packages/ui`'s test files only (`layout.spec.ts`, `section-stream.spec.ts`, harness, fixtures), not `packages/ui/**`: that glob is cross-cutting in `slices.json`, so a primitive change already runs everything.

---

## Phase 2: Foundational (blocks every story)

- [x] T004 [P] Pure rule geometry in `packages/layout-fit/src/rules/{sidewaysScroll,pastEdge,clippedText,overlap,tapSize,pinnedChrome,pageCap}.ts`: each takes measured boxes/flags (plain data, no DOM) and returns `Finding[]`, per research R5's table (24 px WCAG 2.5.8 spacing exception; scroll-container ancestors excuse past-edge; fixed/sticky chrome and `ignore` selectors excluded from overlap)
- [x] T005 [P] Node tests for every rule in `packages/layout-fit/src/rules/*.test.ts`, one passing and one failing case each, including the spacing exception, a clipped element with a `title`, and overlap inside sticky chrome
- [x] T006 In-page measurement in `packages/layout-fit/src/measure.ts`: one `page.evaluate` collecting document scroll width, visible element boxes with computed `overflow`/`position`/`text-overflow`, interactive boxes, pinned top chrome bottom, `--page-max`, and a unique selector per element (prefer `data-testid`, then a short CSS path); feeds the rules from T004
- [x] T007 [P] Move `apps/web/e2e/fixtures/axe.ts`'s scan into `packages/layout-fit/src/a11y.ts` (WCAG 2.2 AA tags incl. contrast, returns `Finding[]` with rule `a11y`); leave `apps/web/e2e/fixtures/axe.ts` re-exporting it so existing callers keep working
- [x] T008 `packages/layout-fit/src/index.ts`: `measureFit`, `expectFits` (waits `document.fonts.ready` + two frames, runs measure + a11y, throws one error listing every unknown finding), per contracts/layout-fit.md
- [x] T009 Add `packages/layout-fit` to `pnpm-workspace.yaml` coverage if needed and as a devDependency of `apps/web` and `apps/demo`; `pnpm install`; `pnpm -F @thunderforge/layout-fit typecheck test` green

**Checkpoint**: `expectFits` usable from any Playwright spec.

---

## Phase 3: US1 – A regression is caught before anyone looks (P1) 🎯 MVP

**Goal**: Every covered page runs through `expectFits` at its widths and fails on a planted overflow.
**Independent test**: quickstart scenarios 1 and 3.

- [x] T010 [US1] Schema-executed GraphQL mock in `apps/web/e2e-layout/mock/server.ts` per contracts/mock-graphql.md: `page.route("**/graphql")` executes the request against `apps/thunderforge/schema.graphql` (graphql-js `buildSchema` + `execute`) over the fixture root; `page.route("**/authentication/**")` answers the role's session (401 for `signed-out`); every other non-asset request aborts and fails the test
- [x] T011 [P] [US1] Ordinary fixtures in `apps/web/e2e-layout/fixtures/ordinary.ts`: roots for the operations the admin portal, account settings, worlds list, sign-in, sign-up, invite, error and not-found pages ask (collect them by loading each page once with the mock in record mode and listing unanswered fields)
- [x] T012 [US1] `scripts/layout-fixtures.mjs` (`pnpm layout:fixtures`): reuses `scripts/check-graphql-contract.mjs`'s operation collection, executes each operation used by a web-hosted covered route against every fixture root, exits non-zero naming operation and path on any GraphQL error (FR-003) — built as `apps/web/e2e-layout/mock/fixtures.test.ts`: the contract check emits its validated operations (`--emit-operations`), and the test executes all of them against the mock in three content sets and roles
- [x] T013 [US1] Saved-world generator `apps/demo/scripts/layout-worlds.ts`: builds the ordinary world from `buildSeed` (`apps/demo/src/backend/seed*`) and writes it as a `version: 4` saved state JSON to `apps/demo/.layout-worlds/ordinary.json` (git-ignored); run by the suite's global setup
- [x] T014 [US1] Page grid `apps/web/e2e-layout/pages.spec.ts`: for each route in `routes.ts` × width × theme × content × role, set viewport (data-model widths/heights), `colorScheme`, `page.clock.install` at a fixed instant, the mock (web host) or `addInitScript` writing the saved world to `localStorage` (demo host), navigate, wait for the page's ready marker, `mountStream` if `stream`, then `expectFits`; tier filters from env (`LAYOUT_TIER=quick|full`, `LAYOUT_ROUTE`, `LAYOUT_WIDTH`, `LAYOUT_THEME`, `LAYOUT_CONTENT`)
- [x] T015 [US1] Initial `apps/web/e2e-layout/routes.ts` with `/admin`, `/settings`, `/worlds`, `/login`, `/register` (web host) and `/world/:id` (demo host, `stream: true`) covered for ordinary content
- [x] T016 [US1] Prove quickstart scenario 1 (planted `min-w-[2000px]` fails naming the element at widths < 2000, then passes when removed) and scenario 3 (wide table in `overflow-x-auto` passes); record the run in the spec's notes, revert the plants

**Checkpoint**: MVP: six pages proven at six widths.

---

## Phase 4: US2 – Awkward content is tested (P1)

**Goal**: Stress and empty content sets for both hosts.
**Independent test**: a world page with an 80-character unbroken NPC name fails if a card does not wrap it.

- [x] T017 [P] [US2] Stress and empty fixture roots in `apps/web/e2e-layout/fixtures/{stress,empty}.ts` per data-model "Content set" (names ≥ 80 chars, one unbroken word each, 200-char unbreakable free text, ≥ 50 rows; empty lists, absent optional text), derived from `ordinary.ts` by a helper so new fields follow
- [x] T018 [P] [US2] Stress and empty worlds in `apps/demo/scripts/layout-worlds.ts`: transform the seed (world, scenes, NPCs, items, lore, books, abilities, members) the same way; write `stress.json` and `empty.json`
- [x] T019 [US2] `pnpm layout:fixtures` covers all three roots; `pages.spec.ts` runs the `content` dimension
- [x] T020 [US2] Run the full tier for the covered routes with stress content; triage each finding: fix it if it is in a shared piece (deferred to US8's package if the piece moves), otherwise hold it for the known-problems record (US6)

---

## Phase 5: US3 – A failure explains itself (P1)

**Goal**: Each failure names route, width, theme, content, role, rule, selector, box, and carries an outlined screenshot.
**Independent test**: one planted overlap produces a report readable without opening the code.

- [x] T021 [US3] `packages/layout-fit/src/report.ts`: format findings as `rule · screen · selector · box · detail` (overlap lists both elements); outline each offending element (injected style, removed after) and `testInfo.attach` one screenshot per failing screen
- [x] T022 [US3] Wire `report.ts` into `expectFits`; check the output of quickstart scenario 1 and a planted overlap read as intended

---

## Phase 6: US4 – Every page, operator-only included (P2)

**Goal**: The route table is complete and stays complete.
**Independent test**: quickstart scenario 4.

- [x] T023 [US4] Route parser `packages/layout-fit/src/routes.ts` (TypeScript compiler API over `apps/web/src/routes/AppRoutes.tsx`: every `<Route path>` with parent paths joined, index routes as the parent) and `apps/web/e2e-layout/routes.test.ts` (node test: every parsed path is covered or excluded with a reason; no stale entries)
- [x] T024 [US4] Complete `apps/web/e2e-layout/routes.ts`: every parsed route, with host, roles (`signed-out`, `player`, `gm`, `operator` where layouts differ), example params, `stream`, `quick`; exclusions with reasons (e.g. OAuth callbacks that redirect immediately); engine routes (`/world/:id/play`) `quick: false`
- [x] T025 [US4] Fixtures for every operation the newly covered web-hosted routes ask, in all three roots; `pnpm layout:fixtures` green
- [x] T026 [US4] Prove quickstart scenario 4 (a new `<Route path="/x">` fails `routes.test.ts`), revert

---

## Phase 7: US5 – Both themes and sticky chrome (P2)

**Goal**: Dark and light both checked; nothing lands under pinned chrome.
**Independent test**: shrinking `--app-header-h` without moving the chip strip fails `under-pinned-chrome` on `/admin`.

- [x] T027 [US5] `mountStream` in `packages/layout-fit/src/index.ts` per contracts/layout-fit.md: click each `[data-section-link]`, wait for no `[aria-busy="true"]` inside `[data-section-id]`, after each landing run the `under-pinned-chrome` rule; also check at the top and at each section address's arrival
- [x] T028 [US5] Theme dimension in `pages.spec.ts` through `colorScheme` with no stored theme (`apps/web/src/hooks/useTheme.tsx` reads `prefers-color-scheme`); confirm dark is applied (`html.dark`) before measuring
- [x] T029 [US5] Prove the independent test above, revert

---

## Phase 8: US8 – Each building block proves itself alone (P2)

**Goal**: `@thunderforge/ui` holds the primitives and layout pieces, each rendered alone with stress input.
**Independent test**: quickstart scenario 7.

- [x] T030 [US8] Create `packages/ui/` (`@thunderforge/ui`, exports `./*` → `./src/*`, deps `radix-ui`, `lucide-react`, `class-variance-authority`, `clsx`, `tailwind-merge`, `sonner`, `@thunderforge/retry`; peers `react`, `react-dom`, `react-router-dom`) — exports `"./*": "./src/*"` with exact imports (`@thunderforge/ui/button/Button.tsx`): Vite takes only the first of a fallback array, so extensionless subpaths resolved for TypeScript and nothing else
- [x] T031 [US8] `git mv` `apps/web/src/components/ui/*` (except `avatar*`, `token-avatar`) and `apps/web/src/components/layout/section-stream` into `packages/ui/src/`; move `cn` to `packages/ui/src/utils.ts` and leave `apps/web/src/lib/utils.ts` re-exporting it; rewrite the package's internal `@/` imports to relative ones — `avatar.tsx` stays too, with its folder: it is the primitive the app's avatar components wrap
- [x] T032 [US8] Codemod `scripts/codemods/ui-imports.mjs`: rewrite `@/components/ui/<x>` and `@/components/layout/section-stream/<x>` to `@thunderforge/ui/<x>` across `apps/web/src`, `apps/demo/src`, `packages/*/src`; run it; add `@thunderforge/ui` to their dependencies
- [x] T033 [US8] Tailwind: `@source "../../../../packages/ui/src";` in `apps/web/src/styles/globals.css` and the equivalent in `apps/demo/src/demo.css`; verify a moved component's classes are emitted in the web build
- [x] T034 [US8] Amend `.specify/memory/constitution.md` "Frontend shell" to name `packages/ui/` (bump its version line per its own amendment rules)
- [x] T035 [US8] Prove the move: `tsc` for web, demo, ui; `pnpm -F @thunderforge/web build`; vitest for web; `make lint`; the neighbour e2e slices `pnpm e2e:which --diff` names, one at a time
  - Done (2026-12-12): `tsc` web, demo, ui; web build; Vitest web 1130; `make lint`. `e2e:which --diff=f11b9f09^` names 28 slices and the full suite (`packages/ui/**` is cross-cutting), so the e2e proof is the full run on `c40c223e`, after the move: 611 passed, 14 failed, every failure also failing at `f22d0252` before the spec began; 13 of those specs fixed in `808230b3`.
- [x] T036 [US8] Component harness `packages/ui/harness/` (Vite, `index.html`, `main.tsx` reading `?component=&input=&theme=`), with Tailwind and the web app's `globals.css` tokens; registry built by `import.meta.glob("../src/**/*.fixtures.tsx")`
- [x] T037 [P] [US8] Fixtures `packages/ui/src/<component>/<component>.fixtures.tsx` (`ordinary`, `stress`, `empty`, optional `container` width) for every export: one task per batch of ~8 components, split across agents
- [x] T038 [US8] `packages/ui/playwright.config.ts` and `packages/ui/layout.spec.ts`: every fixture × width × theme × input through `expectFits` (no known-problems record, FR-016a); a test that fails naming any export without a fixture file (FR-019b); script `test:layout`, filter `LAYOUT_COMPONENT`
- [x] T039 [US8] Run the component suite; fix every finding in `packages/ui` (the admin badges' emerald contrast among them, `packages/ui/src/status-badge` and `badge.tsx`); green
- [x] T040 [US8] Prove quickstart scenario 7 (a primitive given a fixed width > 320 fails naming it), revert

---

## Phase 9: US6 – Known problems do not block (P3)

**Goal**: Existing page-level problems recorded with reasons; the record only shrinks.
**Independent test**: quickstart scenario 6.

- [x] T041 [US6] `packages/layout-fit/src/known.ts` `judgeKnown` per contracts/layout-fit.md and data-model "Known problem" (exact selector match; optional narrowing fields; stale only if a run covered the entry's screens; `reason` required), with node tests in `known.test.ts`
- [x] T042 [US6] `apps/web/e2e-layout/known-problems.json` and its loading in `pages.spec.ts`; a teardown step reporting stale entries across the shard's screens (full tier merges shard results in `scripts/layout-full.mjs` before judging staleness)
- [x] T043 [US6] Run the full tier; record every remaining page-level finding with a reason; green
- [x] T044 [US6] Prove quickstart scenario 6, revert

---

## Phase 10: US7 – The scattered width checks become one (P3)

**Goal**: Existing e2e specs use `expectFits` instead of their own `scrollWidth` checks (FR-019).
**Independent test**: `grep -rn scrollWidth apps/web/e2e` finds only `packages/layout-fit` uses.

- [x] T045 [P] [US7] Replace the ad-hoc checks in `apps/web/e2e/{world-widths,world-layout-widths,actor-layout-widths,system-settings,dnd5e-sheet,genie-sheet-layout}.spec.ts` with `expectFits` (scoped with `scope`/`rules` where the spec checks one region); run each spec
- [x] T046 [P] [US7] Same for `apps/web/e2e/{players-hero-edit,play-pause,system-roll-for-shoes,system-roll-for-shoes-table,world-compendium,world-dashboard-statistics,worlds-list}.spec.ts` and `apps/web/e2e/journeys/every-way-back-in.journey.spec.ts`; run each spec — the two Roll for Shoes checks stay: they measure the dock's own overflow (`scrollWidth` of `rfs-sheet`), which no page rule covers

---

## Phase 11: Polish, CI and the gate

- [x] T047 `scripts/layout-full.mjs`: run page and component suites with `--shard=i/n` in parallel (`n` = cores/2, overridable `LAYOUT_SHARDS`), merge findings, judge known problems once, exit non-zero on any failure; time it against SC-001
- [x] T048 `scripts/ci.sh`: on the host, decide UI-touched from `git diff --name-only origin/main...HEAD` plus the working tree against `apps/web/**`, `apps/demo/**`, `packages/ui/**`, `packages/layout-fit/**`; pass `LAYOUT=1` into `paws run`, which installs Chromium with deps and runs `pnpm layout:fixtures && pnpm e2e:layout` after the existing checks; comment the header with why
- [x] T049 [P] `scripts/verify.mjs` gains `pnpm layout:fixtures` and the routes coverage node test (no browser)
- [x] T050 Prove quickstart scenario 2 (SC-003): reintroduce the `auto` grid track, `whitespace-nowrap` rail labels, and the emerald badge contrast, one at a time; each fails; revert
- [x] T051 Prove scenarios 5, 8 and 9 (drifting fixture fails `layout:fixtures`; `make ci` with a `crates/`-only change runs no browser and with an `apps/web/` change runs the quick tier; ten quick-tier runs give identical findings)
- [ ] T052 Measure and record SC-001, SC-001a, SC-008 times in `specs/104-layout-fit-validation/quickstart.md`
- [x] T053 `CONTRIBUTING.md` section on the layout slice (tiers, filters, known problems, adding a route or component fixture)
- [ ] T054 Full e2e suite once on the combined branch (cross-cutting: shared UI primitives moved), per plan's Constitution Check VI; `make ci` green

---

## Dependencies

- Setup (T001–T003) → Foundational (T004–T009) → every story.
- US1 (T010–T016) → US2, US3, US4, US5, US6 (all extend the page suite).
- US3 can run beside US2 (different files).
- US8 depends only on Foundational; it can run in parallel with US1–US5 in its own worktree, but T031–T033 touch 239 importer files, so land it before US7 and before any story edits app components.
- US6 after US2, US4, US8 (it records what remains once the content, routes and shared fixes are in).
- US7 after US8 (its specs import moved paths) and US3.
- Polish after all.

## Parallel examples

- Foundational: T004 rules, T005 their tests, T007 axe move.
- US2: T017 web fixtures beside T018 demo worlds.
- US8: T037 fixture batches split across agents by component.
- US7: T045 and T046 on disjoint spec files.

## Implementation strategy

1. MVP = Setup + Foundational + US1 + US3: six pages, six widths, self-explaining failures. Commit.
2. US2 stress and empty content. Commit.
3. US8 components package (move, prove, then component suite and shared fixes). Commit per step: move, harness, fixtures, fixes.
4. US4 full coverage, US5 themes/chrome. Commit each.
5. US6 known problems, then US7 consolidation. Commit each.
6. Polish: sharding, CI gate, regressions proven, timings, docs, full e2e once.
