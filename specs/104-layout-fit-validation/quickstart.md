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
