# Quickstart: proving spec 120

## Unit

```sh
pnpm -F @thunderforge/web exec vitest run \
  src/components/markdown \
  src/pages/world/actor/__tests__/characterPage.test.ts \
  src/pages/world/actor/__tests__/dnd5eEmptyRegions.test.ts \
  src/pages/world/actor/import/__tests__/importSummary.test.ts
```

Expect: script and event-handler markup escaped, `javascript:` links dropped,
images as links; the page offers the mode control only above Viewer; summary
counts match a plan with added, changed, removed, staged and kept pieces.

## E2E (one file at a time)

```sh
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=actor-modes-gm
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=actor-modes-player
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=actor-modes-widths
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=actor-modes-replace
```

Or the slice: `pnpm e2e:character-modes`.

- **GM**: a 5e character's Markdown notes render (heading, bold), an injected
  script does not run, the sheet holds no inputs in view; Edit shows the
  Sheet panel and Upload sheet opens the import.
- **Player**: the holder switches to Edit, uploads `fighter3-wizard2.pdf`,
  sees the summary, accepts, lands on view with the notice; staged pieces are
  marked and offer nothing to adopt; a player without the character sees no
  mode control.
- **Widths**: 390, 768, 1280, 1920, 2560 px, both modes, a 5e and a Roll for
  Shoes character: no sideways scroll, header, rail and sheet visible.
  With `SPEC120_SHOTS=<dir>` set, screenshots are written there.
- **Replace**: a sheet naming someone else asks first; Cancel writes
  nothing; Replace overwrites name, play state and description and plays the
  passage; the Game Master's rollback restores the old character; reduced
  motion gets the short passage.

Then the neighbours listed in plan.md's slice.
