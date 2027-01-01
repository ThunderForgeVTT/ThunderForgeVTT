# Contributing

First of all, thank you for your interest in contributing! It is greatly appreciated whether its a small typo, patch with fixes, or new feature.
However, before you check your code in be sure to adhere to the following rules!

## Branch Naming

Please use `[github username]/[issue id]-[short description]` for your branch naming schema. If there is no issue for the branch you are creating,
than prefix it with whether it is a `fix, feature, doc, security`. Here are a few examples:

```sh
# Simple
octocat/1-patch-readme

# With Issue
mbround18/2-add-new-authorizor

# No Issue
mbround18/fix-http-get-route

mbround18/feature-new-auth-platform

mbround18/doc-minor-readme-typo
```

## Build commands

`make help` lists every target. The ones you will use most:

```sh
make dev            # postgres + rustfs, migrations, demo seed, then the app
make lint           # clippy for the host and for wasm32, plus the file-length check
make test-rust      # cargo test (ARGS="-p thunderforge-server --lib settings")
pnpm verify         # formatting and lint, both languages
```

### Standalone harnesses

Two pages run without the stack: no `make dev`, no database, no server, no
login. Reach for them before the full app when the work is in their part.

- [`apps/engine-sandbox`](../apps/engine-sandbox/README.md): the wasm engine
  on a canvas with example maps (`pnpm -F @thunderforge/engine-sandbox dev`).
- [`apps/hero-builder`](../apps/hero-builder/README.md): the hero builder on a
  page of its own, for tuning looks and race-aware dice in `packages/heroes`
  (`pnpm -F @thunderforge/hero-builder-app dev`). It needs no stack at all.

### Large downloads

Anything large the web app fetches — the engine, a scene's images, the
world cache's assets — goes through `packages/downloads`
(`@thunderforge/downloads`), reached from the app as
`apps/web/src/services/downloads.ts`. A file at or above the threshold
(16 MiB), uncompressed, offering byte ranges and a strong `ETag` or a
`Last-Modified`, is fetched in parts (8 MiB, four at a time) that resume
after a cut; anything else is one plain request. The server's ranged
answers come from `crates/thunderforge-server/src/assets_serve/ranged.rs`,
and built files from `ServeDir`, which offers ranges on the precompressed
copies too.

Fixtures are rarely 16 MiB. In a dev build a test can shrink the numbers
before the page loads; a production build never reads this:

```ts
await page.addInitScript(() => {
  globalThis.__thunderforgeDownloadSettings = {
    threshold: 4096,
    partSize: 16384,
  };
});
```

`pnpm e2e:resumable-downloads` proves it: the package against a real socket,
then the app against the stack.

### Rolls

Every roll is a row in `world_rolls` and a world event: `ROLL_MADE` (36)
when it is made, `ROLL_REVEALED` (37) when the GM reveals it. The payload is
`{rollId, visibility}` and nothing more; a client fetches the roll itself
with `worldRoll`. A board animates a roll from its event, never from the
panel that asked for it, so a roll from the sheet in another tab plays on the
same board.

Who may see what is decided in one place, `crates/thunderforge-server/src/rolls/visibility.rs`:
`may_roll` (who may pick a visibility), `view_of` (a whole roll, a
`MaskedRoll` or nothing) and `event_reaches` (whether a `ROLL_MADE` event is
delivered at all). The fetch, the feed, the live subscription and the
catch-up all go through it. A new path to a roll must use it too, rather
than check visibility itself. A `MaskedRoll` cannot be built from a roll's
row, so a masked roll cannot carry its numbers by mistake.

Clearing the feed (spec 088) is the rule asked before that one.
`clearWorldRolls` stamps `worlds.rolls_cleared_at` and records
`ROLLS_CLEARED` (39). `visibility::cleared` then answers, for every path
above, whether a roll was made at or before the last clear; a cleared roll
reaches no one, the GM included, and cannot be revealed or rerolled. Rows are
never deleted, so the world's record keeps them. The stream and the catch-up
judge a `ROLL_MADE` event by the clear recorded before it, not by the
world's current stamp, so a client replaying history sees each roll vanish
where the GM cleared it. A client drops what it holds when the 39 arrives.

The demo answers GraphQL in the browser, so it mirrors the rule in
`apps/demo/src/backend/handlers/dice.ts` and `events.ts`. Its tabs share one
world through `apps/demo/src/backend/tabs.ts`. The tab holding the
`thunderforge-demo-world` Web Lock runs every tab's operations, one at a time
and each as the asking tab's viewer. The other tabs ask over the
`thunderforge-demo` BroadcastChannel. Every tab filters the events it hears
for its own viewer. When the holder closes, a waiting tab reads the saved
world and takes over.

`pnpm e2e:rolls` proves all of it: the demo's tests and its two-tab e2e,
then the app against the stack.

#### Roll facets and rerolls

Spec 084. A game system shapes its rolls through the `roll_facets` slot of
its server contribution (`RollFacets` in
`crates/thunderforge-canvas-core/src/roll_facets.rs`). The slot has:

- `shape`: given a `ShapeInput` (the roll's kind, its formula, the actor's
  `trait_data`, the advantage chosen, and for damage whether the attack was
  melee and the item's properties), it returns the formula to roll and the
  facet ids it applied, or `None` to roll the formula as written. 5e's
  is `packs/systems/dnd5e/server/src/roll_facets.rs`: advantage, Halfling
  Luck and Great Weapon Fighting.
- `reroll`: whether the sheet can pay a spend (`inspiration`,
  `luck_point`) and the `trait_data` after paying.
- `labels` and `spends`: the names the table sees for each id.

The host calls `shape_roll` in `crates/thunderforge-server/src/rolls/facets.rs`
for every check, to-hit and damage roll, and records the result's facets on
the roll row. A system without the slot rolls everything as written and
refuses advantage.

A shape never edits formula text. It goes through
`thunderforge_dice::rewrite_dice_terms`, which hands it each dice term
(`TermView`) and applies the `TermEdit` it returns: a new count, or added
modifiers such as `kh1`, `r1` or `min3`. A reroll goes through
`thunderforge_dice::replay`, which replays a recorded resolution with one
die rerolled (`ReplayEdit::RerollDie`), so the other dice keep their values.
The rules for who may reroll, until when and with what are in
`crates/thunderforge-server/src/rolls/reroll.rs`. A rerolled to-hit
re-judges its attack in `combat/attack_reroll.rs`, against the defence
stored with the first attack.

Shared code carries facet, spend and item-property ids as opaque strings.
It stores them, checks them against what the pack declares, and passes them
to the pack, but it never branches on one. Only the pack knows what
`great_weapon_fighting` or `two_handed` does. Item properties are declared
in the pack's `system.json` under `itemProperties`.

The demo mirrors 5e's shaping in `apps/demo/src/backend/handlers/facets.ts`.

#### Dice on the board

A board throws a roll as dice (spec 083). The throw is built in two places:

- `crates/thunderforge-canvas-core/src/dice_throw/` decides everything a
  throw shows: which solid each die is (`shapes`), the orientation that puts
  the server's face toward the viewer (`landing`), the seeded path from the
  roll's id (`tumble`), how a `DieOutcome`'s chain expands into drawn dice
  (`expand`), the line of arithmetic (`readout`), the timings (`TIMINGS`)
  and the burst queue (`queue`).
- `crates/thunderforge-engine/src/plugins/dice/` only draws it: one
  `Mesh2d` per die, rewritten each frame, on a stage that follows the
  camera so the throw sits in screen space.

The logic lives in canvas core because the engine compiles for wasm32 only,
so a `#[test]` there never runs. Canvas core builds for the host, and
`cargo test -p thunderforge-canvas-core dice_throw` covers it.

The web hands the engine the whole roll: `buildDiceThrow` in
`apps/web/src/engine/bevy/diceThrow.ts` sends
`{type: "trigger_dice_roll", roll}`, where `roll` is the `WorldRoll`'s id,
roller, label, formula, `bindings` and resolution, with each die's `rolls`,
`steps` (`REROLL` or `EXPLODE`), `kept` and `finalValue`. The engine never
rolls, totals or guesses: the faces and the total are the server's. Reduced
motion is `{type: "set_reduced_motion", reduced}`, sent from the OS setting
by `watchReducedMotion`. The roll panel waits on the engine's own timings
(`dice_timings()`), so the two never drift.

A test reads what the engine drew from `__engineProbe.diceLanded()`: one
entry per throw, with each die's `sides`, `face`, `kept`, `rerolled`,
`clamped`, `explosionOf` and `restingPlace`, plus the `readout`, the `chip`
and whether it was `skipped`. `diceEntities()` is how many dice entities are
alive, 0 once every throw has faded. `apps/web/e2e/fixtures/rolls.ts` wraps
both. `dicePlayed()` is unchanged: what the board was handed.

To tune a throw, use the engine sandbox (`apps/engine-sandbox`). Its formula
field and **Roll** button roll with the dice crate and throw the result, and
its reduced-motion checkbox sends `set_reduced_motion`.

An exploded die's `final_value` is its chain's sum. The readout uses the
dice crate's addends, and when they do not reach the server's total it falls
back to `formula = total`, so the board never shows a sum the server did not
make.

The dice themselves are the shared crate `mbr-dice` (spec 128), read in its
ThunderForge dialect. `crates/thunderforge-dice` is only a wrapper that pins
that dialect: depend on it, never on `mbr-dice`. In the shared crate's
default dialect some of our formulas roll differently (`6d6xcs>=5`) or not
at all (`1d20 + dc`), so clippy refuses its default-dialect entry points
(`clippy.toml`) and a test refuses any other crate depending on it. The
wrapper also keeps ThunderForge's wording for the three limit refusals.
`crates/thunderforge-dice/fixtures/old-engine.json` holds the old engine's
rolls for a corpus of our formulas; `parity_tests.rs` holds the shared crate
to them. A label (`2d6[fire]`) is text a player typed: escape it wherever it
is shown.

### Drawings

A player draws by default (spec 082): `effective_authoring_tools` gives a
member Select and Shapes unless a row in `world_authoring_tool_revocations`
takes one away. A Game Master's grant or revocation is announced as
`AUTHORING_TOOLS_CHANGED` (38), `{userId}`, and the web rail asks again.

Every shape write asks one function,
`crates/thunderforge-server/src/auth/shape_authority.rs`: `Dm` may do
anything, `Creator` may change only the shapes they made and cannot hide them,
and `None` is told the shape or scene was not found. `createShape`,
`updateShape`, `deleteShape`, `clearShapes` and `shapeCreators` all go
through it, and a new path to a shape must too. The engine and the web gate
on `createdBy` as a courtesy; the server is the rule.

`clearShapes` records one ordinary `deleted` shape event per shape, so no
client needed a new event. Deleting an account removes the user's drawings in
other people's worlds (`users/shape_cleanup.rs`), announced by each world's
owner, because `shapes.created_by` and `updated_by` have no `ON DELETE`.

The demo mirrors all of it in `apps/demo/src/backend/handlers/shapes.ts`.

### Edge walls

Spec 088 US6. A map import, a base map and a level's new background wall the
rectangle the art covers, except where the file's own walls already lie on
it. The geometry is pure and lives in
`crates/thunderforge-server/src/map_import/perimeter.rs`:
`perimeter_walls` walls each gap wider than `TOLERANCE` (0.5 px) along the
four edges, and `lies_on_bounds` says whether a wall still sits on them.

An edge wall is an ordinary wall with `metadata.perimeter = true`. A
re-import, or a new background, deletes the marked walls that still lie on
the _old_ bounds and adds the new ones in the same transaction, so a scene
never collects a second set. A marked wall the GM has moved off the edge
fails `lies_on_bounds` and is kept. Nothing else reads the mark; walls are
drawn, blocked and synced the same with or without it. The demo mirrors the
rule in its map import.

### Settings forms and unsaved changes

Spec 088 US7. The mail page is one form over a pure model,
`apps/web/src/pages/admin/settingsForm.ts`: the loaded baseline, and a change
per key (`set` or `clear`). A plain key is dirty when its draft, trimmed,
differs from the baseline, because the server trims too; a secret is dirty
only when typed into or cleared while set; a key fixed by the environment is
never dirty. Save sends one `updateInstanceSetting` per dirty key, in form
order with `mail.enabled` last, then `applyResults` moves each saved key into
the baseline and keeps a refused one dirty beside its reason, and `rebase`
re-reads the settings and keeps only what still differs. Client checks
(`errors`) hold Save off; the server's refusals (`refused`) do not.

`useUnsavedChanges(dirty)` (`apps/web/src/hooks/`) asks before a dirty form
is lost: `beforeunload` for a reload or a closed tab, and a confirm on any
in-app link, caught on the document in the capture phase ahead of the
router. The app mounts a `BrowserRouter`, so there is no `useBlocker`; a
page that calls `navigate()` itself asks with `window.confirm` first. The
other settings panels keep their per-row Save, and `SettingRow` follows its
`setting` prop while it is clean, so a reload never leaves a stale draft.

### Adding a kind of connection

Spec 114. Profile → Connections (`/settings/connections`) shows one section
per kind of outside thing a person can connect to their account, from one
list: `CONNECTION_KINDS` in `apps/web/src/pages/user/connections/kinds.ts`.
A kind is an anchor, a title, a one-sentence description, the feature flag
that offers it, its old address if it had one, and a lazy `Section`
component beside `kinds.ts`. To add a kind, add one entry and one section:
the page frames it (heading, description, anchor, in-page link) and hides it
while its flag is off, and the header menu's Connections entry and the
welcome page's Connections card need no change. A section takes no props,
fetches its own data through a hook (never the GraphQL client directly),
shows its own empty state and a Retry on a failed load, and names each
Disconnect for what it disconnects (`aria-label="Disconnect <name>"`). Prove
it in the `connections` slice (`pnpm e2e:connections`).

### Proving a change

A change is proven by its feature's slice, not by the full e2e suite. A
slice is the feature's own specs plus the neighbouring specs that read what
it writes, and it runs in minutes. The rule is
[constitution Principle VI](../.specify/memory/constitution.md#vi-every-feature-is-proven-by-its-own-slice);
how slices are declared is
[ADR-107](adrs/20260922-107-a_feature_is_proven_by_a_declared_slice.md).

Ask which slices your change needs, then run them:

```sh
pnpm e2e:which --diff     # your branch against origin/main, plus uncommitted files
pnpm e2e:combat           # each slice it names
pnpm e2e:slices           # every slice, its specs and how long it takes
```

`pnpm e2e:<slice>` runs the slice's stack-free suite first where it has
one, then `pnpm e2e:<slice>:integration`, which runs its specs against the
real stack. A feature with no specs under `apps/web/e2e` has nothing
for the integration half to run, so its slice has an empty `own` and
`pnpm e2e:<slice>` runs only the standalone suite. The landing
(`pnpm e2e:landing`) is the example.

**The full suite is the gate when a cross-cutting path changes.** Those are
the paths any slice could depend on: the GraphQL schema, auth, migrations,
the e2e fixtures and harness, shared UI and styles, and the lockfiles. The
lookup says `FULL SUITE` beside them, and the full list is `crossCutting` in
`scripts/e2e/slices.json`. Run `node ./scripts/e2e-parallel.mjs` before
merging.

**Adding a spec.** Every spec under `apps/web/e2e` belongs to exactly one
slice. Add it to the `own` list of its feature's slice in
`scripts/e2e/slices.json`. An entry is either an exact file name
(`combat-panel.spec.ts`) or a prefix (`combat-`); an exact name beats a
prefix, and a longer prefix beats a shorter one. If the spec also asserts
something another feature writes, add it to that slice's `neighbours` with
a one-sentence `seam` saying what crosses. A new slice needs its scripts in
the root `package.json`, and `node scripts/check-e2e-slices.mjs --fix`
writes them.

**If you forget**, the `e2e-slices` step of `pnpm verify`, which also runs
on every commit, fails and names the file and the fix:

```text
apps/web/e2e/new-thing.spec.ts belongs to no slice — add it to "own" of a slice in scripts/e2e/slices.json
```

It fails the same way on a neighbour or an exact name that no longer
exists, a prefix or path glob that matches nothing, a spec two slices own
equally, and a slice script in `package.json` that is missing or has
drifted. Only the scripts are fixed for you. Which slice a spec belongs to
is a judgement about the feature, so the check never guesses it.

### Layout fit

Whether a screen fits is measured, not eyeballed (spec 104). The layout
suite renders every page the app routes, on mocked data with no server or
database, and fails when something does not fit:

- the page scrolls sideways, or an element reaches past the screen's edge
  (the failure names the element that makes the page wide, not the boxes it
  stretched);
- text is cut short with no title or accessible name holding the rest;
- two controls overlap, or one is under 24×24px without the spacing WCAG
  2.5.8 allows;
- a heading lands under the sticky header after a section jump;
- axe finds a WCAG 2.2 AA problem, contrast included.

```sh
pnpm e2e:layout          # quick tier: ordinary content at 390 and 1440px, both
                         #   themes, plus empty content at 390; under 2 minutes
pnpm e2e:layout:full     # every width (320 to 2560), theme, content set and role,
                         #   in shards (LAYOUT_SHARDS, default 4)
```

Narrow either with `LAYOUT_ROUTE=/admin`, `LAYOUT_WIDTH=320,390`,
`LAYOUT_THEME=dark`, `LAYOUT_CONTENT=stress` or `LAYOUT_ROLE=gm`, and skip the
builds with `LAYOUT_SKIP_BUILD=1` when the apps have not changed. A failure
lists every problem on the screen with its selector and box, and attaches a
full-page screenshot with each one outlined (`layout-fit.png` in the test's
output).

**Content sets.** `ordinary` is what a table usually holds. `stress` gives
every name 80+ characters (every third one a single unbroken word), prose a
200-character token, and lists 50 rows. `empty` has none. Pages outside a
world render on the web app with every GraphQL query answered from the
schema (`apps/web/e2e-layout/mock/`); a value the generator cannot guess
goes in `fixtures/overrides.ts`, keyed `Type.field`. World pages render on
the demo's in-browser backend from its own seed, which
`apps/demo/scripts/layout-worlds.mjs` writes per content set.

**Adding a page.** `routes.ts` lists every path in `AppRoutes.tsx`, covered
(with the host, roles and address it renders at) or excluded with a reason.
`node --test apps/web/e2e-layout/routes.test.ts` fails on a path it does not
list, naming the file and line. Redirects and a section page's children need
no entry; their parent does.

**Known problems.** A problem in one page's own markup may be recorded,
with a reason, in `apps/web/e2e-layout/known-problems.json` rather than
fixed at once; a problem in a shared piece (layouts, `components/ui`,
styles, the base interface pack) is fixed. An entry names the route, the
rule and the selector, and may narrow to a width, theme, content set or
role. `nth-of-type(n)` stands for any position in a list and `*` for a
generated id, so one entry covers every row. The record only shrinks: an
entry that matched nothing on screens it could have matched fails the run
as stale, and the fix is to delete it.

### CI

`make ci` is the CI pipeline, and GitHub Actions runs the same command
(`.github/workflows/ci.yaml`). It runs in a container through
[paws](https://github.com/mbround18/paws), so a red build on GitHub is red on
your machine too, and you can reproduce it before you push:

```sh
curl -fsSL https://raw.githubusercontent.com/mbround18/paws/main/scripts/install.sh | sh
paws init    # installs the dagger CLI
make ci
```

It runs every `pnpm verify` check, `make lint`'s clippy passes (in place of
`verify`'s own two), the web typecheck and unit tests, the homepage's
production build, and the Rust tests of the homepage server and the crate it
shares with the game server (`thunderforge-landing-server`,
`thunderforge-site`), against the tree as a fresh checkout would hold it: paws
uploads the working directory filtered by `.gitignore`, uncommitted edits
included.
`scripts/ci.sh` holds the steps and the toolchain versions, which follow the
Dockerfile's.

The rest of `cargo test` is not in it: the server's tests need Postgres and RustFS, and
`paws run` has no service containers. Run `make test-rust`. E2E is not in it
either; slices prove a change (above).

**Where a local run and GitHub differ.** The steps come from the same script.
What differs is around them:

|                                 | `make ci` on your machine                                                                  | GitHub Actions                                                                                                                                                            |
| ------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tree                            | Your working directory: uncommitted and untracked files too, minus what `.gitignore` names | A fresh checkout: for a pull request, its merge with main; for a push, the pushed commit                                                                                  |
| Layout tier (`pnpm e2e:layout`) | Runs when a UI path differs from your `origin/main`, so `git fetch` first                  | Pull request: always runs, because the shallow checkout has no `origin/main` to compare with. Push to main: never runs, because `origin/main` is the pushed commit itself |
| Build cache                     | Cache volumes kept between runs, on whichever Dagger engine paws uses                      | Starts cold                                                                                                                                                               |

Your checkouts share one build cache. A run rebuilds the crates that differ
from the last run's, whichever checkout that was, and two runs at once take
turns at it.

`LAYOUT_CI=1 make ci` forces the layout tier. `LAYOUT_CI=0` skips it, and a
run with it doesn't count as a pass for merging a UI change. Neither side
warns about breaking GraphQL schema changes: the container has no history to
compare with. `pnpm verify` on your machine does.

### E2E stacks: one per checkout, two runs at a time

Each checkout has its own e2e stack: the compose project
`tf-<checkout>-<hash>` from `compose.e2e.yml`, with its own Postgres and
RustFS, brought up by the run (`scripts/e2e/stack.mjs`). It stays up between
runs, so its templates are reused while the migrations and seeds are
unchanged. It writes nothing into the checkout beyond `.e2e-shards/`.
`THUNDERFORGE_E2E_TMPFS=1` adds `compose.e2e.tmpfs.yml`, which puts the
stack's Postgres on tmpfs: faster, and gone when the stack stops.

Nothing a run uses is shared with another checkout's run:

- **Ports.** The stack publishes `127.0.0.1::<port>` and Docker picks each
  one. Every shard's web, backend and stub ports come from the kernel
  (`scripts/e2e/ports.mjs`); if one is taken before a shard binds it, the
  shard is restarted once on fresh ports. Nothing listens beyond loopback.
- **Mail.** Each shard's Mailpit is `<project>-mailpit-<shard>`, labelled
  with the run's pid and checkout, on Docker-picked ports.
- **Databases.** Shard databases are clones inside the checkout's own
  Postgres, so dropping one cannot touch another checkout's.

So runs from different checkouts overlap. What is still machine-wide is the
CPU and memory, and a cap on concurrent runs guards that
(`scripts/e2e/run-lock.mjs`):

- **Slots.** A run takes one of `THUNDERFORGE_E2E_MAX_CONCURRENT` slots
  (default 2), files named `thunderforge-e2e.slot-<n>` in `/tmp`
  (`THUNDERFORGE_E2E_LOCK_DIR` moves them). A run past the cap waits, names
  the runs holding the slots, repeats that every five minutes, and starts
  when one exits. `--no-wait` makes it fail instead.
- **One run per checkout.** A checkout's run also takes `.e2e-running`
  inside it, first and for as long as it waits; two runs in one checkout
  would share `.e2e-shards/` and its Vite servers.
- **A stale lock never blocks.** A slot or checkout lock whose pid is dead,
  or now belongs to something that is not an e2e run (a run killed with
  `kill -9`), is replaced.
- **The hooks.** `pre-commit` refuses only during this checkout's run,
  because `pnpm verify` writes into the tree that run's Vite servers watch.
  `pre-push` refuses during this checkout's run too. A run in another
  checkout is a one-line note for both. `THUNDERFORGE_IGNORE_E2E_LOCK=1`
  turns a refusal into a warning; it never lifts the cap.

**Beside a branch from before spec 089.** An older branch's run takes the
machine-wide `/tmp/thunderforge-e2e.lock`, or `.e2e-running` in its own
checkout, and uses the fixed ports and the shared dev Postgres. A new run
treats a live machine lock as holding every slot and waits for it, and
`pre-push` refuses while any such run is live, since that run shares the
machine's databases, ports and mail containers. The old run does not know
about slots, so start it only when no new run is going.

```sh
node scripts/e2e/run-lock.mjs check --any-checkout   # is any e2e run live? (exit 1 if so)
```

**Cleaning up stacks.** A stack outlives its runs and, unless removed, its
checkout. `make e2e-stacks` lists every `tf-*` project with its status, the
checkout it belongs to (or that the checkout is gone) and the size of its
volumes. `make e2e-stacks-rm STACK=<project>` shows what it would remove,
asks, and takes the containers, the shard Mailpits and the volumes. `make gc`
says when a stack's checkout is gone, and never removes one itself.

### The test database

`cargo test` never touches the development database. Database-backed tests use
`thunderforge_test`, which the test harness (`crates/thunderforge-server/src/test_support.rs`)
creates and migrates the first time a test asks for it. `TEST_DATABASE_URL`
names a different one; without it, the name in `DATABASE_URL` is swapped for
`thunderforge_test`. The harness refuses the development database and the e2e
shards' databases outright.

That separation is what makes `cargo test` safe beside an e2e run — it used to
share the development database's global settings rows with it — and it is why
the development database no longer fills with test users.

```sh
make test-db-reset   # drop thunderforge_test and rebuild it, migrated and empty
node scripts/cleanup-dev-test-rows.mjs   # one-off: count (or --apply to delete) the
                                         # test rows left in the development database
```

`cargo test -p thunderforge` needs `RUST_MIN_STACK=16777216`; `make test-rust`
sets it.

`make test-rust STACK=checkout` runs the tests against this checkout's e2e
stack instead of the development one: `TEST_DATABASE_URL` names
`thunderforge_test` in the stack's Postgres, and `RUSTFS_ENDPOINT` its RustFS,
with the `thunderforge-canvas-assets` bucket made. The stack is started if it
is down. Two worktrees can then run `cargo test` at once without sharing a
database.

### Database access

The server talks to Postgres through sqlx (spec 109; ADR 20261215-122). The
migrations are the only description of the schema: there is no generated
`schema.rs` to keep in step.

**A schema change** is a new pair of files in
`crates/thunderforge-server/migrations/`, named
`<YYYYMMDDHHMMSS>0000_<what>.up.sql` and `.down.sql`. The server applies
pending migrations at start; `make migrate` (or `thunderforge migrate`) does
it alone, and `thunderforge migrate --check` exits 1 when one is pending.
Never edit a migration that has shipped: the server refuses to start when an
applied migration's checksum changed.

**A query** is a checked macro, `sqlx::query!`, `query_as!` or
`query_scalar!`, so a typo in a column or a wrong type fails the build, not a
request. Builds never touch a database: `.cargo/config.toml` sets
`SQLX_OFFLINE`, and the macros read `.sqlx/`. After adding or changing a
query, run `make sqlx-prepare` (it needs the checkout's stack, `make
e2e-stacks`) and commit `.sqlx/` with the change. `make check-sqlx`, part of
`make ci`, fails when `.sqlx/` is missing a query or holds a stale one. While writing
queries, let the macros check against a live schema instead:
`eval "$(node scripts/sqlx-dev-db.mjs)"` builds a migrated database for the
checkout and exports `SQLX_OFFLINE=false` and its `DATABASE_URL` (never the
test database's: the tests refuse that).

**A schema change, step by step:**

1. Add the migration pair under `crates/thunderforge-server/migrations/`:
   `<YYYYMMDDHHMMSS><NNNN>_<what>.up.sql` and `.down.sql`, the timestamp
   now and `NNNN` a sequence for several on the same second (`0000` for
   the first), e.g. `202612151000060000_session_recaps.up.sql`. The
   version must sort after every existing one.
2. Build a database with it applied: `make sqlx-dev-db`, or
   `eval "$(node scripts/sqlx-dev-db.mjs)"` to also export its
   `DATABASE_URL` and `SQLX_OFFLINE=false`, so the macros check against it
   while you write. It rebuilds whenever the migrations change.
3. Write or change the queries that use the new schema.
4. Run `make sqlx-prepare` to write their metadata into `.sqlx/`
   (it needs the checkout's stack, `make e2e-stacks`).
5. Commit the migration, the code and `.sqlx/` together.
6. `make ci` checks the same two things as `make check-sqlx`, no database
   needed: its lint step builds every query offline, then the stale-metadata
   check runs on its own.

The shapes, all in `settings/` for a worked example:

- **A function that touches the database** takes the connection, not the
  state: `async fn write_row(conn: &mut PgConnection, …) -> Result<_, sqlx::Error>`.
  The GraphQL resolver or handler gets the connection and turns the error
  into its message. There is no `spawn_blocking`: queries are async.
- **Getting a connection** is `db::acquire(&state.pg)`, which records the
  wait for the pool telemetry. A query that needs no connection of its own
  can run on the pool directly: `.execute(&state.pg)`.
- **A transaction** is `let mut tx = conn.begin().await?;` … `tx.commit().await`.
  Dropping it without commit rolls back, so `?` inside is safe. Pass
  `&mut tx` to helpers that take `&mut PgConnection`, and `&mut *tx` to
  `.execute`/`.fetch_*`. `SELECT … FOR UPDATE` works as written.
- **A query whose shape depends on input** (optional filters, a sort chosen
  by the caller) is a `sqlx::QueryBuilder`, binding every value with
  `push_bind`. Never `format!` a value into SQL; sqlx refuses a dynamic
  string unless it is wrapped in `AssertSqlSafe`, and that wrapper is for
  names we own (a scratch database in a test), never for input.
- **Errors**: `db::Failure::of(&err)` says what a failed query was:
  `NotFound`, `Unique(constraint)`, `ForeignKey(…)`, `Check(…)` or `Other`.
  Branch on the constraint's exact name, never a fragment of it.
  User-visible messages stay the ones the API already gives.
- **Postgres enums** derive `sqlx::Type` with the type name quoted
  (`#[sqlx(type_name = "\"StagedState\"", rename_all = "lowercase")]`):
  sqlx looks the name up with `to_regtype`, which folds an unquoted name to
  lower case. `db_parity_tests` round-trips every label.
- **A nullable column a macro cannot see through** (an expression, a
  `LEFT JOIN`, a view) gets an override in its alias: `AS "name!"` for
  never-null, `AS "name?"` for nullable, `AS "kind: StagedState"` for a type.
- **Tests**: async tests use the state's pool (`test_app_state().pg`).
  Synchronous test code (a `#[test]`, a `Drop`) uses
  `test_support::db_sync(|c| Box::pin(async move { … }))`, which opens a
  connection of its own: a pooled connection belongs to the runtime that
  opened it and is dead in any other.

### Cleaning up build output

Cargo never deletes what it built. Old incremental sessions, artifacts from
feature and flag combinations nobody builds any more, and finished agent
worktrees pile up — past a terabyte on one machine. `make clean` is not the
answer: it takes the warm cache with it.

```sh
make clean-builds                  # dry run: what would go, and the size
make clean-builds ARGS="--apply"   # delete it
```

It removes, from this checkout only:

- incremental sessions, keeping each crate's newest and anything from the last
  3 days (`--incremental-days=N`);
- cargo units (`deps/`, `build/`, `.fingerprint/`) not rebuilt in 7 days
  (`--deps-days=N`) — the same rule as `cargo-sweep --time`, without installing
  it;
- worktrees under `.claude/worktrees/` that are clean, merged into `main`, not
  locked and not any running process's working directory, with their merged
  branch (`git branch -d`). Each worktree it keeps is printed with the reasons.

Anything it deletes costs at most a rebuild. It refuses while an e2e run or a
cargo process is working in the checkout, and it never touches anything outside
`target/` and `.claude/worktrees/`. `make dev` and the e2e harness print a
one-line note when the build output has grown enough to be worth it.
`--root=<path>` points it at another checkout.

### Upgrading Bevy

Spec 087 took the engine from 0.19.1 to 0.20.0. Its `research.md` records
what moved; the steps it followed, in `quickstart.md`, are the ones to repeat.

- **Take a baseline first, on the old version.** Frame rate from
  `pnpm e2e:engine-limits` (three runs, on a quiet machine, with the load
  average next to each), the release `.wasm` raw and brotli, the render-probe
  lines, and the four captures. Once a version has moved, there is nothing to
  compare against.
- **bevy and glam move together.** `thunderforge-canvas-core` depends on
  `glam` directly and must name the major the new bevy pulls in, or
  `bevy::prelude::Vec2` and canvas-core's `Vec2` become two types. After the
  bump, `cargo tree -d --workspace --target all` must show one `glam` and one
  `wgpu`.
- **Shaders are WESL.** They are `.wesl` files with `import …;` lines, not
  naga_oil's `#import`. A shader that fails to compile does not fail the
  build; it shows up at runtime, so check the darkness slice.
- **The render halves.** `bevy_sprite`, `bevy_ui` and `bevy_gizmos` each need
  their `*_render` feature. Without it everything compiles, runs and logs
  nothing, and the canvas shows only the clear colour. The render probe
  (`set_render_probe`) tells the two apart.
- **Build in a worktree.** A worktree resolves `@thunderforge/engine` through
  its own `dist/engine`, so the new engine stays out of other work's e2e runs
  until it merges. After the merge, rebuild main's engine with
  `node scripts/build.mjs --only-wasm`.

### Deploying thunderforge.dev

Two images can serve the homepage and the demo: `landing` (nginx) and
`homepage` (our own server, `apps/landing-server`, spec 130). Both read the
same settings and secrets, and `check-serving.mjs` and
`check-homepage-window.mjs` hold them to one table of answers.

Each has its deploy command, `make push-landing` and `make push-homepage`.
They rewrite only the image in fluxified's
`overlays/applications/thunderforge/landing.yaml`, so each refuses a manifest
written for the other: nginx needs its exporter beside it, and our server
serves its own metrics on the same port, 9113.

**Before the switch**, run `make observability`. Flux doesn't apply the
dashboards and alerts, and the older ones only read a container named
`nginx`: without this, the error alert and the log panels go quiet when the
container's name changes. The current ones read both images.

**The switch** is one commit in fluxified that changes the image, names the
container `landing`, gives it the `metrics` port and removes the exporter.
Run `make push-homepage` first: it pushes the image, then stops, because the
manifest is not switched yet. Put the `homepage-sha-…` tag it pushed in that
commit.

**The way back** is a `git revert` of that commit, pushed. It restores the
last nginx image, and no setting or secret changes. If `make push-homepage`
has deployed since, its commit changed the same `image:` line: revert those
commits too, newest first, and push them together. Don't go back with
`make push-landing`; it refuses the switched manifest.

### Telemetry

Spec 086 reports through OpenTelemetry, on by default, and the operator
redirects or turns it off ([the guide](guides/telemetry.md)). Anything that
adds a span, a metric or a log record follows these rules:

- **Names.** Instruments are `thunderforge.<area>.<thing>`, with the unit in
  the instrument, not the name; Prometheus adds `_total` and the unit suffix
  after the collector. Browser events and spans use the names in
  `packages/telemetry/src/allowList.ts`.
- **Bounded labels only.** A label is one of a known, small set: a GraphQL
  root field taken from the schema (never the client's operation name, and
  `unknown` for one the schema lacks), an event code name, an outcome, a roll
  visibility, a pool state. A query with several root fields is labelled by
  its first, with `root_fields=multiple` on the span.
- **No ids as labels.** No user, world, actor, scene or token id, no email,
  and no session id is ever a Prometheus label or a Loki index label. A
  browser session id is Loki structured metadata, nothing more. Page views
  name the route template (`/world/:id/play`), never the path.
- **The anonymous allow-list is code.** What the anonymous tier may send is
  the constants in `crates/thunderforge-telemetry-policy` and the matching
  lists in `packages/telemetry/src/allowList.ts`; a Rust test holds the two
  together, and the server and the telemetry gateway read the same crate.
  Adding an entry to either list is a constitution-level change
  (Principle VII), reviewed as one: say what it sends, why it cannot
  identify anyone, and update Appendix A of `specs/086-full-telemetry/spec.md`
  and the places that quote it in the same change.
- **Tests send nothing.** Every Rust test and e2e stack runs with
  `TELEMETRY=false`. A test that needs telemetry installs an in-memory
  exporter or routes the browser's requests in Playwright.

#### The public gateway and the policy crate

`telemetry.thunderforge.dev` is not the collector. It is
`apps/telemetry-gateway` (`thunderforge-telemetry-gateway`), a small Axum
service in front of the collector's public receiver. It is the project's
alone: a self-hosted operator never runs it, and their server sends straight
to their own collector. The contract is
`specs/086-full-telemetry/contracts/telemetry-gateway.md`.

- **One list.** Everything the gateway decides comes from
  `crates/thunderforge-telemetry-policy`: the service names, the attribute
  allow-lists per place, the size caps, the metric names (`INSTRUMENTS`,
  exactly; R27), the labels it sets and the drop reasons. The server reads
  the same crate, so the gateway cannot drift from what a release sends.
  `scripts/check-observability.mjs` reads the instrument names from the same
  place (`print_instruments`), so a dashboard cannot read a series the
  gateway would refuse.
- **What it does.** It decodes OTLP protobuf or JSON, drops a resource whose
  service is not ours or whose instance id is malformed, drops a record with
  an attribute over its cap, strips (and counts) an attribute not on the
  list, drops a metric whose name is not listed, sets the labels below, and
  forwards a freshly built protobuf request with only `Content-Type`. What
  it dropped comes back in OTLP's `partial_success`, merged with the
  collector's own.
- **The labels.** `thunderforge.ingress`, `thunderforge.source`
  (`owner_site`, `self_hosted_browser`, `server`), `thunderforge.origin.host`,
  `thunderforge.instance.id`, `thunderforge.client.version`,
  `thunderforge.user_agent.family` and `.major`, and `thunderforge.country`
  when Cloudflare gave one. They overwrite a sender's attribute of the same
  name, and are resource attributes: none becomes a Prometheus or Loki index
  label. `Origin`, `User-Agent` and `CF-IPCountry` can be forged, so the
  labels are indicative.
- **The IP address.** It is read from `X-Forwarded-For` at
  `TELEMETRY_GATEWAY_TRUSTED_HOPS`, hashed with a per-process random key to
  find its rate-limit bucket, and dropped when the request ends. It is never
  logged, never a metric attribute and never forwarded. A test holds this:
  the address and the user agent appear in no byte the fake collector
  received, no log line and no metric.
- **The drop reasons.** `thunderforge.telemetry_gateway.dropped` counts once
  per request per `reason`: `rate_limited_ip` and `rate_limited_instance`
  (`429` with `Retry-After`), `body_too_large` (`413`), `undecodable`
  (`400`), `unknown_service`, `instance_id`, `attribute_too_large` and
  `metric_name` (`200` with `partial_success`), and `overloaded` and
  `upstream_error` (`503`). `DropReason::ALL` is the list; a new reason is
  added there, to the contract and to the Server dashboard's row together.
- **Shipping order (R27).** The gateway refuses a metric it does not list,
  so a release that adds an instrument ships its gateway with it or before
  it: `make push-telemetry-gateway`, then restart the Flux Deployment, then
  release the server. A server released first loses the new series until
  the gateway catches up; nothing else breaks.
- **Running it.** `cargo test -p thunderforge-telemetry-gateway` runs the
  router in process against a fake collector. The fixtures in
  `apps/telemetry-gateway/tests/fixtures/` are captured, not written: the
  browser's with `node apps/telemetry-gateway/tests/fixtures/capture-browser.mts`,
  the server's with
  `cargo test -p thunderforge-telemetry-gateway capture_server_fixtures -- --ignored`.
  Recapture them when either encoder changes.

## Rules that act

Spec 126 gave the engine rules it runs, and every one of them comes from a
system's `system.json`; no shared code names a game (ADR-029, ADR-062). The
user guide is [Rules that act](guides/rules-that-act.md).

### What a system declares

- **Condition effects** (`conditions[].effects`): `rolls` (advantage,
  disadvantage or automatic failure, by roll kind and side), `restrict`,
  `speed`, `implies` (conditions it brings), `damage` (`resistAll`,
  `immuneConditions`), and `ruling`: what the system leaves to people,
  shown as reminders. `crates/thunderforge-rules/src/conditions.rs` reads
  them; install-time validation refuses an effect it cannot read.
- **Saves** (`combat.saves`): the checks and where the DC comes from.
- **Damage traits** (`combat.damageTraits`): the sheet fields holding
  resistances, vulnerabilities, immunities and condition immunities, the
  rounding and the order adjustments apply in
  (`crates/thunderforge-rules/src/traits.rs`).
- **Phrases** (`rulesPhrases`): templates that read a book's sentences into
  a rules block, such as `{area} makes a {ability} saving throw`. Slots are
  `{area}`, `{ability}`, `{dice}`, `{damageType}`, `{condition}`, `{n}` and
  `{dc}`; `yields` is the rules the sentence means. A phrase is data: add
  one with a test quoting the sentence it reads
  (`packs/systems/dnd5e/server/src/rules_phrases_tests.rs`). Nothing in a
  phrase may refuse content: what no phrase reads is kept as text and the
  entry runs partly or needs a ruling.

### The coverage gate

`packs/systems/dnd5e/server/src/rules_coverage_tests.rs` measures the
status of every 5e condition and every SRD spell and creature the pack
ships, and fails if any entry's status, or any share, drops below the
committed baseline `packs/systems/dnd5e/rules-coverage.json`. A rise never
fails. To raise the baseline after improving the reader or the phrases:

```sh
node scripts/srd/generate.mjs        # needs the SRD 5.2.1 PDF in research/srd-5.2.1/
node scripts/rules-coverage-metrics.mjs --write
```

Commit the regenerated `srd-*.json` with the change that moved them, and
the baseline (with `marketing/rules-coverage.json`) in a commit of its own.
Never edit the generated files by hand: fix the reader or the phrases and
regenerate. `--sample 50` writes the review sample for SC-004.

## Bringing a character in

Spec 048 and [ADR-115](./adrs/20261008-115-character_sheets_are_read_twice_by_one_reader.md).
The user's side is in [the guide](./guides/bringing-a-character-in.md).

### The reader and the slot

- `crates/thunderforge-sheet-import` holds the neutral character
  (`ImportedCharacter`, every leaf a `Field { value, certainty, source }`),
  the `SheetReader` trait (`id`, `version`, `recognise`, `read` over a
  `thunderforge_pdf::Document`) and `plan`, which maps a reading onto an
  actor. It names no game.
- A pack's reader lives in its own `sheet/` crate
  (`packs/systems/dnd5e/sheet`, `packs/systems/roll_for_shoes/sheet`).
- The pack hands it to the host through canvas core's `SheetImport` slot:
  `sheet_import: Some(&sheet_import::SHEET_IMPORT)` in the pack's server
  `lib.rs`, with its readers and an optional `refine` hook. The slot speaks
  bytes in and JSON out, so a pack without a reader never compiles a PDF
  parser.
- Bump a reader's `version()` whenever the same bytes could read
  differently. It is recorded with every import.

### The `sheetImport` block

A pack opts in with `sheetImport` in `system.json`: the `readers` it
accepts, `fields` (reading path to actor path, such as
`"abilities.str": "ability_data.strength"`), `content` (which kinds land
where), and `notes`, where values with no field go. The button only shows
for a system that declares it. What the declaration cannot say, such as a
level that is a sum, goes in the pack's `refine` hook, which runs last.

### Read twice, by one reader

- The browser reads the PDF with the reader's wasm build
  (`dist/sheet-<system>`) and sends the reading and the corrections to
  `sheetImportPreview`. It writes nothing and uploads nothing.
- `applySheetImport` uploads the file. The server reads it again with the
  same crate, applies the same corrections and plans again. It writes only
  when `plan_hash` equals the hash the player reviewed; otherwise it
  refuses with `PLAN_CHANGED`.
- Never trust a reading the browser sent for a write. Never change what the
  plan hash covers without changing both sides.

### Staged content

- Content the world does not have goes into `world_staged_content`, one row
  per world, kind, normalised name and content hash. An actor's link points
  at world content or a staged row, never both.
- Play joins world content by id only, so it never sees a staged piece.
  Keep it that way: a new play path must not join `world_staged_content`.
  An attempt to use a staged piece is refused and reported
  (`world_unadopted_use_attempts`).
- Adopting inserts the world row with `origin = 'Uploaded'` and repoints
  every link in one transaction.

### Fixtures

- Every committed sheet is generated by
  `packs/systems/dnd5e/sheet/tests/fixtures/gen.rs` from invented characters
  in `tests/fixtures/characters.rs`. Generation is deterministic, and
  `tests/fixtures.rs` pins each file's sha256. Regenerate with
  `THUNDERFORGE_WRITE_FIXTURES=1 cargo test -p thunderforge-system-dnd5e-sheet --test fixtures`,
  then update the pins.
- Never commit a real export, nor a value from one. Nobody's sheet goes in
  the repository, in a test or in a log line.

### Measuring on real exports

`examples/measure_corpus.rs` reads a directory of real exports and prints,
per field, how many sheets read it plainly, uncertainly or not at all. It
prints no value, file name or reason. No test runs it.

```sh
THUNDERFORGE_SHEET_CORPUS=~/sheet-corpus \
  cargo run -p thunderforge-system-dnd5e-sheet --example measure_corpus
```

A field the corpus reads wrong becomes a reader fix plus an invented case
in the tests.

### Adding a system's reader

1. Add `packs/systems/<id>/sheet/` with a `SheetReader`, its fixture
   generator and pinned fixtures. `scripts/check-packs.mjs` accepts the
   directory, and `scripts/shared.mjs` builds it into `dist/sheet-<id>`.
2. Implement `SheetReaderHandle` in the pack's server crate and fill the
   `SheetImport` slot.
3. Declare `sheetImport` in `system.json`.
4. Add `sheet-import-` e2e coverage; the `sheet-import` slice runs it.

## Resilience

Spec 127 ([ADR-128](./adrs/20261222-128-server_resilience.md)): one bad
request costs that request, never the server. The code is
`crates/thunderforge-server/src/resilience/`; the rules for working beside
it:

- **GraphQL budgets.** Depth, complexity, fields, aliases, literal nesting
  and subscriptions per socket live in `config/graphql-budgets.json`, one
  set for signed-in callers and one for the anonymous endpoint
  (`specs/127-server-resilience/contracts/budgets.md`).
  `scripts/check-graphql-contract.mjs` measures every operation the web
  app sends against them, so an operation over budget fails `verify`. A
  real operation that needs more raises the budget, with its measurement;
  it is never refused.
- **Route classes.** A new route goes in one of the classes in
  `apps/thunderforge/src/main.rs` (`resilience::assemble`): ordinary
  (1 MiB, 30 s), upload (50 MiB, 300 s), long-lived (sockets and MCP) or
  probe. A route that takes files is an upload route; nothing else is.
- **Background loops.** A loop that runs for the life of the process is
  started through `resilience::supervisor` (`background::spawn_periodic`
  for a timer, `Supervisor::spawn_loop` for a woken loop, `spawn_finite`
  for a job that ends) with a new `LoopName` variant. A bare
  `tokio::spawn` loop dies silently on a panic and `/api/healthz` never
  hears of it.
- **No `expect` on I/O in a request path.** A database error, a full pool
  or an unreachable service is an answer (`db_unavailable`, 503), never a
  panic. `auth/` denies `expect` and `unwrap` outside tests for this
  reason. `expect` stays fine for an invariant the code itself
  guarantees.
- **CPU-heavy work** (image decodes, password hashing) goes through
  `resilience::blocking`, never inline on an async worker.
- **The proof.** The release profile unwinds (`panic = "unwind"`;
  `scripts/check-panic-profile.mjs` keeps it so). The `panic-probe` Cargo
  feature adds routes that panic on purpose and is never in a shipped
  build; `pnpm resilience:probe` builds the `release-probe` profile with
  it, attacks it on every surface, and checks the process lives.

## Feature flags

A feature can be merged before it is switched on. A flag is how: a boolean
instance setting in the `Features` group, resolved per request, so an
administrator changes it from the instance's settings and the next request
plays by it — no rebuild, no restart. The environment beats the instance's
stored value, which beats the declared default, exactly as for every other
setting ([Instance configuration](INSTANCE_CONFIGURATION.md)).

Flags are for the instance as a whole. There are no per-user or per-world
flags, percentages or experiments. A compile-time switch
(`#[cfg(debug_assertions)]`, `import.meta.env.DEV`) is for local development
only and never decides what a deployed instance offers.

### When a feature takes one

- It will be merged before it is finished, and must not be reachable until
  it is. Declare it with a default of `false`.
- It is finished, but an operator has a real reason to run without it: it
  costs something, it carries a legal or moderation burden, or it is new
  enough that switching it off must not need a deploy. Declare it with a
  default of `true`.

A bug fix, a refactor, or a change with one right answer does not take a
flag. Neither does anything a world's Game Master should decide; that is a
world setting.

### Declaring one

1. **Declare it** in
   `crates/thunderforge-server/src/settings/registry/declarations.rs`:
   `Kind::Bool`, `group: "Features"`, a key `feature.<name>`, an environment
   variable `THUNDERFORGE_FEATURE_<NAME>`, and a default. `what_to_set` and
   `what_is_limited` are what the administrator reads; write them for that
   reader.
2. **List it** in `FEATURES` in `settings/features.rs`, saying whether a
   visitor who is not signed in may know it. A test refuses a flag that is
   declared and not listed, or listed and not declared.
3. **Enforce it on the server**, at the mutation or query that does the
   thing: `settings::flag_on(state, features::YOUR_FLAG).await?`, and refuse
   with a sentence that says an administrator can switch it on. Hiding a
   control is a courtesy; this is the rule.
4. **Hide the control** in the web app with `useFeatureFlag(key)` from
   `@/hooks/useFeatureFlag`, with the key exported from
   `@/api/featureFlags`. It reads as off until the server has answered. No
   component reads the environment or a build constant to decide what to
   show.
5. **Document the variable** in `.env.example`, and regenerate the schema if
   you touched it (`node scripts/check-graphql-contract.mjs --schema --fix`).
6. **Prove both halves** end to end, as
   `apps/web/e2e/instance-feature-flags.spec.ts` does for the first flag:
   off, the control is gone and the server refuses; on, both come back.

### Removing one

A flag that defaults to `false` is a promise to finish. When the feature is
on by default and has been through a release that way, either delete the
flag — declaration, `FEATURES` entry, `flag_on` call, `useFeatureFlag` call
and the `.env.example` line, in one commit — or say in its declaration why
an operator keeps the switch. A stored value for a removed flag is an inert
row and needs no migration.

## Commits

When comitting, its fine to have short commits or using or own style but this repository uses squash and merge for pull requests.

## Pull Requests

Similar to branch naming, prefix your pull request with `fix, feature, doc, security` and give it a slightly more verbose title than the branch name.
Then in the pull request use the template provided to include details about whats changed. Example title:

```sh
[Fix] Minor data issue on token events
```

### When a pull request can merge

**The maintainer's own branches** can merge on a local pass, without waiting
for GitHub:

1. Bring the branch up to date with main (`git fetch`, then merge
   `origin/main`).
2. Commit everything. `git status` must be clean, since `make ci` checks the
   working directory rather than the commit.
3. Run `make ci` on that exact commit.
4. If it passes, the branch can be pushed, opened as a pull request and merged
   on the maintainer's yes. If the branch or main moves first, start again.

GitHub's CI still runs on main after the merge. If it goes red, fixing it
comes before any other merge. It doesn't run the layout tier there (see
[CI](#ci)), so for a UI change the local run is the one that checks it.

A deploy may rely on the same local pass, as long as main hasn't changed
since.

**Pull requests from anyone else** wait for green GitHub CI and a review.

A coding agent follows the same rule. A passing run never replaces the
maintainer's yes: each push, pull request and merge needs its own.
