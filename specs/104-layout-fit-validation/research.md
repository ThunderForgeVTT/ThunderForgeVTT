# Research: Layout Fit Validation (spec 104)

Each decision below was taken against what the repository holds on
2026-12-10, read before writing it.

## R1. Where world pages get their data: the demo, seeded through storage

**Decision**: World pages render in the demo app (`apps/demo`), which runs the
web app's own tree against its in-browser backend. Ordinary content is the
demo's own seed. Stress and empty content are written to `localStorage` before
the page loads (`page.addInitScript`), as a saved world.

**Rationale**: `apps/demo/src/backend/state.ts` `loadState` reads a saved
world (`version: 4`) from `localStorage` before falling back to the seed. A
test that writes a world there gets exactly that world, with no change to the
demo and no network. The seed builder (`buildSeed`) is reused to make the
stress and empty worlds, so they keep the demo's shape as it evolves.

**Alternatives considered**: a second seed compiled into the demo (ships test
data to the public site); mocking GraphQL for world pages too (re-implements
what the demo backend already answers, and the demo backend is kept honest by
its own tests).

## R2. Pages the demo does not serve: the web app, answered by the real schema

**Decision**: The admin portal, account settings, sign-in, sign-up, invites,
error and not-found pages render in the web app's production preview. Every
GraphQL request is answered by `page.route`, which executes the request's own
query against `apps/thunderforge/schema.graphql` (graphql-js `buildSchema` +
`execute`) with fixture objects as the root value. The REST authentication
endpoints (`/authentication/session` and siblings, `apps/web/src/api/auth.ts`)
are answered from fixtures per role.

**Rationale**: There is no GraphQL type generation (`apps/web/src/types/*` are
hand-written), so "typed against the generated schema" cannot be a TypeScript
check without adding codegen. Executing the app's real query against the real
schema is stricter: a fixture with a missing non-null field, a wrong scalar or
a renamed field produces a GraphQL error, and the mock answers exactly the
fields the page asked for. `graphql` is already a dependency of `apps/web`,
and `scripts/check-graphql-contract.mjs` already loads the schema the same way.

**FR-003 as built**: "fails before the suite runs" is a fixture check
(`pnpm layout:fixtures`), run first in every tier and in `scripts/verify.mjs`:
it executes each of the app's operations (the 387 the contract check already
collects) against the fixtures and fails on any error. A schema change that a
fixture no longer satisfies fails the pre-push gate, before any browser starts.

**Alternatives considered**: adding GraphQL codegen to type the fixtures (a
new toolchain for the whole app, out of scope here); hand-written JSON replies
per operation (drift is silent, which is the problem FR-003 exists for).

## R3. Rendering one component alone: a harness app inside the package

**Decision**: `packages/ui` carries a small Vite harness (`harness/`) that
renders one fixture of one component per URL
(`/?component=button&input=stress`), and its own Playwright config that
visits every fixture at every width and theme and runs the shared fit check.

**Rationale**: Playwright component testing (`@playwright/experimental-ct-*`)
is still experimental and builds its own bundle per test file; a harness page
is ordinary Vite, reuses the app's Tailwind setup, and a failure can be opened
in a browser at its URL. Storybook would bring a large dependency for what is
one page and a registry.

**Alternatives considered**: Playwright CT (experimental, slower per file);
Storybook or Ladle (heavy, a second way to render components); jsdom unit
tests (no layout engine: widths are all zero).

## R4. What moves into `packages/ui` (`@thunderforge/ui`)

**Decision**: The primitives in `apps/web/src/components/ui/` and the layout
pieces (`components/layout/section-stream`, `ui/container`, `ui/panel`,
`ui/card`, `ui/grid`) move, with `cn` (`@/lib/utils`). Imports are rewritten by
a codemod from `@/components/ui/<x>` to `@thunderforge/ui/<x>` (239 files in
`apps/web`, `apps/demo` and packages import them).

Pieces bound to the app stay in the app: `avatar` (reads `@/hooks/useAvatar`)
and `token-avatar` stay; `lazy-boundary` moves with its dependency
`@thunderforge/retry`, which is already a package. `SectionStream` takes the
router as a peer dependency (it renders `Link` and reads the location).

**Rationale**: The primitives depend on `radix-ui`, `lucide-react`,
`class-variance-authority` and `cn`, all of which can be package dependencies.
Tailwind v4 needs to see the package's classes: `apps/web/src/styles/globals.css`
and `apps/demo/src/demo.css` gain `@source` lines for `packages/ui/src`.

**Alternatives considered**: re-export shims at the old paths (two names for
every component; the codemod is mechanical and the typecheck proves it).

## R5. One fit check for pages and components: `packages/layout-fit`

**Decision**: The rules live in `@thunderforge/layout-fit`, used by the page
suite, the component suite and the existing e2e specs (FR-019).
`expectFits(page, options)` runs one in-page measurement script (every rule
but accessibility in a single `page.evaluate`), then the axe scan, then
compares the findings with the known-problems record.

**Rationale**: One evaluate per screen keeps a screen under a second; the
measurements are DOM geometry (`getBoundingClientRect`, `scrollWidth`,
computed `overflow`), which only a real browser has. Axe already runs through
`apps/web/e2e/fixtures/axe.ts` (`@axe-core/playwright`); it moves into the
package.

Rule details:

| Rule | Measured as |
|------|-------------|
| sideways scroll | `scrollingElement.scrollWidth > innerWidth` |
| past the edge | visible element box outside `[0, innerWidth]`, no ancestor with computed `overflow-x` auto/scroll/hidden that clips it |
| clipped text | element with text, `overflow` hidden or `text-overflow: ellipsis`, `scrollWidth > clientWidth + 1`, and no `title` / `aria-label` carrying the full text |
| overlap | pairwise intersection (> 1 px²) of visible interactive boxes (`a[href]`, `button`, `input`, `select`, `textarea`, `[role=button\|link\|tab\|menuitem]`), excluding pairs where one is inside `position: fixed\|sticky` chrome, and the board canvas |
| tap size | interactive box < 24×24, unless a 24 px circle around its centre meets no other target (WCAG 2.5.8 spacing exception) or it is an inline link in a sentence |
| under pinned chrome | at each landing position, the section heading's top ≥ the bottom of every `fixed`/`sticky` element at the top of the viewport |
| page cap | at 2560 px, no content box wider than the page's maximum width (`--page-max`) |

**Alternatives considered**: `toHaveScreenshot` (flaky across fonts and GPUs;
out of scope by the spec); several evaluates per rule (slower, no gain).

## R6. Coverage of the route table

**Decision**: The page suite parses the route paths out of
`apps/web/src/routes/AppRoutes.tsx` with the TypeScript compiler API (every
`<Route path=…>` with its nesting resolved) and compares them with its own
coverage table (`routes.ts`): each path is covered (with the host, roles and
example parameters) or excluded with a reason. A path in neither fails.

**Rationale**: The routes are JSX, not a data table; parsing the source keeps
the app unchanged and makes a new route fail the suite the day it is added.

**Alternatives considered**: refactoring routes into a data table (a broad
change to the app for a test's convenience); a regex (breaks on nesting).

## R7. Tiers, shards and CI

**Decision**:

- `pnpm e2e:layout:quick` — fixtures check, component suite (ordinary and
  empty input, 390 and 1440, both themes), and the page quick tier (FR-017a).
- `pnpm e2e:layout:full` — fixtures check, then the full grid for components
  and pages, every content set, as Playwright shards (`--shard=i/n`, with
  `n` defaulting to the machine's cores / 2) run in parallel.
- `pnpm e2e:layout` = the quick tier (the slice's standalone half, principle
  VI); there is no integration half, since nothing here needs the stack.
- `scripts/ci.sh` decides on the host, where `.git` exists, whether the change
  touches web UI (`git diff --name-only origin/main...HEAD` plus the working
  tree, against `apps/web/**`, `apps/demo/**`, `packages/ui/**`,
  `packages/layout-fit/**`), and passes `LAYOUT=1` into `paws run`, which then
  installs Chromium (`playwright install --with-deps chromium`) and runs the
  quick tier after the existing checks. Without UI changes nothing extra runs.

**Rationale**: `make ci` runs in a `rust:bookworm` container with no `.git`
and no browser (`scripts/ci.sh`); the decision has to be made outside it and
the browser installed inside it only when needed. The full grid stays on
demand, as the owner chose.

**Container rendering**: the quick tier excludes `/world/:id/play` and other
routes that boot the engine: the container has no GPU, and the engine under
SwiftShader runs at 1–2 fps (memory: headless GPU flags). The full tier runs
on the host with the GPU flags the demo config already uses.

## R8. Determinism (FR-020)

**Decision**: Every screen waits for `document.fonts.ready`, runs with
`reducedMotion: "reduce"`, a fixed clock (`page.clock.install` at a fixed
instant), a fixed locale and time zone, theme by `colorScheme` emulation with
no stored theme (`apps/web/src/hooks/useTheme.tsx` falls back to
`prefers-color-scheme`), and section streams fully mounted (R9) before
measuring.

## R9. Section streams

**Decision**: Before measuring a stream page, the suite scrolls to each
section through its nav entry (`[data-section-link]`), which mounts it, and
waits until no `aria-busy` placeholder remains. The pinned-chrome rule is
checked at each of those landing positions, at the top, and at the arrival
position of each section address.

## R10. Known problems record

**Decision**: `packages/layout-fit` reads a record per suite
(`known-problems.json`): entries of route or component, rule, selector, and
optionally width, theme, content set and role, each with a required `reason`.
A finding matching an entry is reported as known; an entry matching nothing in
a run that covered its screens is stale and fails; an entry without a reason
fails. Problems in `packages/ui` may not be recorded (FR-016a): the component
suite has no record.
