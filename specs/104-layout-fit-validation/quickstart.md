# Quickstart: Layout Fit Validation (spec 104)

## Prerequisites

`pnpm install`; Chromium for Playwright (`pnpm exec playwright install
chromium`). No server, database or bucket: nothing in this slice uses the
stack.

## Run

```sh
pnpm e2e:layout            # the quick tier (what `make ci` runs on UI changes)
pnpm e2e:layout:full       # the full grid, sharded, stress content included
pnpm -F @thunderforge/ui test:layout          # components alone
pnpm layout:fixtures       # mocks against the schema, no browser
```

Narrow a run for local work:

```sh
pnpm e2e:layout:full -- --route=/admin --width=390 --theme=dark --content=stress
pnpm -F @thunderforge/ui test:layout -- --component=data-table
```

## Validation scenarios (each must hold)

1. **A planted overflow fails, named.** Give one page a `min-w-[2000px]`
   element; `pnpm e2e:layout` fails for that route at every width below
   2000 px, naming the element's selector and box, with a screenshot.
   Remove it: green.
2. **The three defects of 2026-12-10 are caught** (SC-003). Reintroduce each
   and run the full tier: the `auto` grid track (phone page 1,252 px wide),
   `whitespace-nowrap` on the rail labels, and the admin badges' contrast.
3. **A scroll container is not an overflow.** A wide table inside
   `overflow-x-auto` passes.
4. **A new route without coverage fails.** Add a `<Route path="/x">` to
   `AppRoutes.tsx`: the suite fails naming `/x` until `routes.ts` covers or
   excludes it.
5. **A drifting mock fails before any browser.** Rename a field in a fixture
   (or in the schema): `pnpm layout:fixtures` fails naming the operation.
6. **Known problems only shrink.** A recorded problem passes as known; fix it
   without removing the record and the run fails as stale; a record without a
   reason fails.
7. **A component proves itself alone.** Give a primitive a fixed width wider
   than a phone: `pnpm -F @thunderforge/ui test:layout` fails naming the
   component, width and input, with no app built.
8. **CI runs it only when UI changed.** A change touching only `crates/`:
   `make ci` runs no browser. A change touching `apps/web/`: it runs the quick
   tier and blocks on a failure.
9. **Deterministic.** Ten consecutive quick-tier runs on unchanged code give
   identical findings (SC-004).
10. **Fast.** Quick tier under 3 minutes (SC-001a); full grid under 10
    minutes on one machine (SC-001); component suite under 2 minutes (SC-008).

    Measured 2026-12-10 (4 shards × 4 workers, apps prebuilt): the full grid
    is 1608 tests, 1584 screens, in **7m52s** (shards 7.0–7.8 min each).
    Playwright's own `--shard` took 14 min, because it hands each shard a
    contiguous run and every stress world page landed in one; screens are
    now dealt round-robin (`LAYOUT_SHARD=i/n`). Unsharded at 8 workers:
    14m37s.

    Component suite (SC-008), 2026-12-10: 171 tests (every fixture, input
    and theme, each measured at all six widths by resizing one page) in
    **47s** at the default workers.

    With the box shared (another session's 6 GB job running), the full grid
    and the component suite at `LAYOUT_SHARDS=2 LAYOUT_WORKERS=2` took
    27m46s, peaking near 5 GB; 4 shards × 3 workers peaked near 9 GB. Under
    10 minutes needs the box to itself.

## Proven (2026-12-11)

Each scenario planted, run and reverted; the diff was empty afterwards.

- **2** (T050). Full tier on `/admin` (and `/world/:id` for the labels):
  - `grid-cols-[auto]` for the stream's `minmax(0,1fr)` tracks: 18 of 42
    fail, `past-edge` and `sideways-scroll` at 320, 390 and 768 px.
  - `bg-emerald-600` for the success badge: 24 of 42 fail on contrast.
  - Rail labels without `lg:whitespace-normal`: at first **not caught**
    (42 and 78 passed). The rail scrolls down (`lg:overflow-y-auto`), so CSS
    makes it scroll sideways too, and its content was exempt as being inside
    a scroll container. `sideways-scroll` now also names a box that scrolls
    sideways only because it scrolls down (probed by setting its
    `overflow-y` back to `visible`: an authored `overflow-x: auto` stays
    `auto`, an incidental one returns to `visible`). With it, `/world/:id`
    at 1440 px fails in both themes: `[data-testid="world-sidebar-nav"] @
    32,193 224×516 scrolls sideways by 24px, only because it scrolls down`.
    Clean code: quick tier 59/59, components 171/171.
- **5** (T051). An override naming `World.nam`: `pnpm layout:fixtures`
  fails, `World.nam: the schema has no type World`; reverted, 5/5.
- **6** (T044). A recorded problem passes as known: the full grid is green
  with 18 entries. Fixed but still recorded fails as stale: the primitive
  fixes left three entries matching nothing on 1584 screens, and the run
  failed naming each (`c40c223e` removed them). A record without a reason
  fails: `no reason: /admin | clipped-text | #telemetry`.
- **7** (T040). Button given `min-w-[400px]`: the component suite fails
  `past-edge · button.tsx#Button · 320px · light · ordinary` (the page 416px
  in a 320px viewport), and the components built on Button with it; no app
  is built.
- **8** (T051). In a clone whose `origin/main` is HEAD, with `paws` stubbed
  to print its steps: a `crates/`-only change gives "no UI path changed;
  the layout quick tier is skipped" and no browser step; an `apps/web/`
  change adds the browser install, the demo maps and `pnpm e2e:layout`.
  It blocks: `make ci` exited 2 on a layout failure on 2026-12-10.
- **US5's independent test** (T029). Sections' `scroll-mt` set to `1rem`:
  `/admin` fails 5 of 11, each naming the section and how much of its
  heading lands under the pinned chrome.
- **9** (T051). Ten consecutive quick-tier runs on unchanged code (3
  workers, the box shared): each 59/59 passed with identical findings (the
  findings and summary lines, timings stripped, hash the same ten times).
  Correction, 2026-12-12: all ten also failed the end-of-run judgement,
  identically, calling the `#telemetry` entry stale (it named no width;
  `46239548` narrowed it). The comparison read test lines only.

## Timing (T052), 2026-12-12

Measured after `16f57f31` (the landing wait adds up to ~300ms per stream
section), at 4 workers on a shared box (~8 GB free), times as Playwright
reports them:

- **SC-001, one page**: `/settings/account` across the full grid (42
  screens) in **42.6s** (target: under 1 minute).
- **SC-001a, quick tier**: 59 tests in **2.4 min** locally; 2.5–2.6 min in
  the CI container at `LAYOUT_WORKERS=4` (target: under 3 minutes).
- **SC-008, component suite**: 173 tests (171 layout, 2 stream behaviour)
  in **1.8 min** (target: under 2 minutes); 47s at the default workers on
  2026-12-10.
- **SC-001, full grid**: 7m52s on 2026-12-10 (4 shards × 4 workers, the box
  to itself). Not re-measured since the landing wait: it needs the box free,
  and another session's router job held 12 GB of it.
