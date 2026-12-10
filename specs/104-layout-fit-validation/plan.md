# Implementation Plan: Layout Fit Validation

**Branch**: `104-layout-fit-validation` (work lands on `main`, as this repo does) | **Date**: 2026-12-10 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/104-layout-fit-validation/spec.md`

## Summary

A layout suite that proves, by measurement, that every screen fits: no
sideways scroll, nothing past the edge, no clipped text, no overlapping
controls, tap targets of at least 24 px, WCAG 2.2 AA, and nothing hidden under
pinned chrome. It runs on mocked data only. World pages render in the demo app
over saved stress and empty worlds (R1); every other page renders in the web
app with GraphQL answered by executing the page's real query against the real
schema over fixtures (R2), so a drifting mock fails before any browser starts.

The checks live in one package (`@thunderforge/layout-fit`) used by the page
suite, by a new component suite, and by the existing e2e specs that measured
layout themselves. The shared UI primitives and layout pieces move into
`@thunderforge/ui`, where each is rendered alone with stress input (R3, R4).
A quick tier runs in `make ci` when UI files change; the full grid, stress
content included, runs on demand in parallel shards (R7).

## Technical Context

**Language/Version**: TypeScript 6 (strict), Node 26, React 19

**Primary Dependencies**: Playwright (already the e2e runner), `@axe-core/playwright` (already used), `graphql` 16 (already in `apps/web`), Vite (harness and previews), Tailwind v4, Radix (`radix-ui`), `lucide-react`, `class-variance-authority`

**Storage**: N/A. Saved demo worlds in the browser's `localStorage` during a run; JSON world files generated per run, git-ignored

**Testing**: Playwright for both suites; `node --test` for the pure parts of `layout-fit` (rule geometry, known-problem judging, route parsing); vitest stays for the web app's unit tests

**Target Platform**: Chromium only (constitution). Quick tier inside the `paws` CI container (headless, no GPU); full tier on the host with the demo's GPU flags

**Project Type**: Web front end: two new packages, test suites in two apps, a CI hook

**Performance Goals**: quick tier < 3 min (SC-001a); full grid < 10 min on one machine, sharded (SC-001); component suite < 2 min (SC-008); one screen < 1 s of measuring

**Constraints**: no network, server, database or bucket in any tier (FR-002); deterministic (FR-020); no app imports another app (constitution, layout); no change to how any page looks except fixes to shared pieces (FR-016a)

**Scale/Scope**: about 60 routes × 6 widths × 2 themes × 3 content sets × up to 4 roles (≈ 2,000+ page screens in the full grid); about 40 components × 6 × 2 × 3 (≈ 1,400 component screens); 239 files whose imports move to `@thunderforge/ui`

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation, React owns chrome**: untouched. The board canvas
  is excluded from overlap and past-edge rules; its surrounding chrome is
  checked. PASS
- **II. Plugin-modular engine**: no engine change. PASS
- **III. Ownership & authorization at the data boundary**: no server change.
  Mocks answer as each role; they assert nothing about permissions. PASS
- **IV. Specs before divergent implementation**: spec 104 is clarified.
  Moving the design system out of `apps/web/src/components/ui/` changes a
  path the constitution names (Technology & Architecture Constraints,
  "Frontend shell"). The amendment updating that line to `packages/ui` lands
  in the same change as the move. PASS, with the amendment
- **V. Verify before claiming done**: `tsc` for `apps/web`, `apps/demo`,
  `packages/ui` and `packages/layout-fit`; the web build; the existing e2e
  slices that touch moved components (see VI) on a running stack. PASS
- **VII. Telemetry**: no change; the demo's telemetry stays off in layout
  runs (its config is not served). PASS
- **Repository layout (spec 065)**: `packages/ui` and `packages/layout-fit`
  are web libraries more than one app needs (web, demo, and the suites). No
  app imports another: the demo writes its stress and empty worlds to JSON
  files that the page suite reads by path (R1). PASS

This item is required in every plan, whatever else the gates above yield:

- **VI. Every feature is proven by its own slice**: slice **`layout`**,
  run as `pnpm e2e:layout`. It is standalone only
  (`e2e:layout:standalone`, which is the quick tier, plus
  `e2e:layout:full` on demand); nothing in it needs the stack, so it has no
  integration half. Its own specs: `apps/web/e2e-layout/**` and
  `packages/ui` layout tests. **This change is cross-cutting**: it moves the
  shared UI primitives every page imports. Its proof is therefore the
  layout slice *and* the full e2e suite once, after the import move, before
  release (constitution VI: "shared UI primitives"). The neighbour slices to
  run while iterating on the move are the ones `pnpm e2e:which --diff`
  names for `apps/web/src/components/**`.

## Project Structure

### Documentation (this feature)

```text
specs/104-layout-fit-validation/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── layout-fit.md
│   └── mock-graphql.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
packages/
├── layout-fit/                    # NEW @thunderforge/layout-fit (R5)
│   ├── src/
│   │   ├── index.ts               # expectFits, measureFit, mountStream, judgeKnown
│   │   ├── measure.ts             # the one in-page evaluate: every DOM rule
│   │   ├── rules/*.ts             # pure geometry per rule, node-tested
│   │   ├── a11y.ts                # axe, moved from apps/web/e2e/fixtures/axe.ts
│   │   ├── known.ts               # known-problems judging (R10)
│   │   ├── report.ts              # finding text + outlined screenshot
│   │   └── *.test.ts              # node --test
│   └── package.json
└── ui/                            # NEW @thunderforge/ui (R4)
    ├── src/
    │   ├── <component>/…          # moved from apps/web/src/components/ui
    │   ├── layout/section-stream/ # moved from apps/web/src/components/layout
    │   ├── utils.ts               # cn
    │   └── **/*.fixtures.tsx      # ordinary / stress / empty per export
    ├── harness/                   # Vite page: one fixture per URL (R3)
    ├── layout.spec.ts             # every fixture × width × theme
    ├── playwright.config.ts
    └── package.json

apps/web/
├── e2e-layout/                    # NEW page suite
│   ├── routes.ts                  # coverage table (R6)
│   ├── routes.test.ts             # AppRoutes.tsx parsed ⇄ table
│   ├── mock/server.ts             # schema-executed GraphQL + auth (R2)
│   ├── fixtures/{ordinary,stress,empty}.ts
│   ├── known-problems.json        # R10
│   ├── pages.spec.ts              # the grid, generated from routes.ts
│   └── playwright.config.ts       # two webServers: web preview, demo preview
├── e2e/fixtures/axe.ts            # re-exports layout-fit's a11y (kept for callers)
├── src/components/ui/             # REMOVED (moved), avatar + token-avatar stay
└── src/styles/globals.css         # @source "../../../packages/ui/src"

apps/demo/
├── scripts/layout-worlds.ts       # NEW: writes ordinary/stress/empty world JSON
└── src/demo.css                   # @source for packages/ui

scripts/
├── ci.sh                          # host-side UI diff → LAYOUT=1 → quick tier in paws
├── layout-fixtures.mjs            # NEW: pnpm layout:fixtures (FR-003)
├── verify.mjs                     # gains the fixtures check
└── e2e/slices.json                # gains the `layout` slice

package.json                       # e2e:layout, e2e:layout:standalone, e2e:layout:full, layout:fixtures
.specify/memory/constitution.md    # "Frontend shell" path amended
```

**Structure Decision**: two packages (`packages/layout-fit`, `packages/ui`)
because both are needed by more than one app; the page suite sits in
`apps/web/e2e-layout` beside the app it covers, with its own Playwright
config so it never mixes with the stack-backed `apps/web/e2e`. The component
suite sits in the package it proves.

**Slice**: `scripts/e2e/slices.json` gains `layout` (own paths:
`apps/web/e2e-layout/**`, `packages/layout-fit/**`, `packages/ui/**`; it has
no integration specs). Root `package.json` gains `e2e:layout`,
`e2e:layout:standalone`, `e2e:layout:full` and `layout:fixtures`.

## Phasing

1. **Fit check** (`packages/layout-fit`): rules, measure, known-problems,
   report; node tests for the geometry; the existing axe fixture re-exported.
2. **Page suite on the web host**: mock server and fixtures, the fixtures
   check, route parsing and coverage, the admin and account pages; quick tier
   green with a known-problems record.
3. **Demo host**: world JSON generation (ordinary, stress, empty), world pages
   and the stream mounting; the full grid sharded.
4. **Components package**: create `packages/ui`, move primitives and layout
   pieces, codemod imports, Tailwind `@source`, constitution amendment;
   typecheck, build, and the neighbour slices green.
5. **Component suite**: harness, fixtures for every export, fit runs; fix what
   it finds in shared pieces (FR-016a: the admin badges' contrast among them).
6. **Fold-in and gate**: replace the ad-hoc width checks in existing specs
   (FR-019), `ci.sh` gating, `verify.mjs` fixtures check, slice entry; the
   SC-003 regressions reintroduced and caught; the full e2e suite once.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| Moving ~40 primitives and re-pointing 239 files' imports | The owner chose a components package with isolated tests (clarification Q3); components tested where they are defined | Re-export shims at the old paths would leave two names for every component and keep the design system in an app |
| A browser in the CI container, only on UI changes | The quick tier must block merges that break layouts (clarification Q2) | Running it on the host outside `paws` would make laptop and Actions differ, which `ci.sh` exists to prevent |
