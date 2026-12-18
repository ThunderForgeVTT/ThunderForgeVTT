# Quickstart: proving spec 115

Run on a shared 31 GB box: one heavy command at a time, under the watchdog,
`CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=8`.

## Units

```sh
cargo test -p thunderforge-server settings::        # sections, cards, apply
cargo test -p thunderforge-server admin_overview::  # attention, health
cargo test -p thunderforge telemetry::              # gate, startup line
pnpm -F @thunderforge/web exec vitest run src/pages/admin src/telemetry
```

Expect: every declared group has a home; every flag has a card; apply writes
all or nothing and names `alsoTurnedOn`; the gate drops batches while
closed; `/telemetry.json` reads `{"enabled":false}` while the switch is off.

## Slice

```sh
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 pnpm e2e:instance
```

The `instance-admin-*` specs prove:

1. **Overview** (`instance-admin-overview`): with mail unconfigured, a
   moderation case on a clock and the storage stub down, `/admin` shows
   Needs attention first (mail gap, the case with its deadline), Health with
   storage failing, then Usage; each item links to its section; at 390 px
   wide nothing scrolls sideways.
2. **Features** (`instance-admin-features`): switch image generation off on
   its card → its nav entry and section leave, `/admin/image-generation`
   lands on the card saying it is off, records stay reachable, a member is
   refused; switch it on → the section returns with its old limits. The
   switch is also at the top of the Image generation section.
3. **Sections** (`instance-admin-sections`): every old address lands on
   content; `/admin/instance?group=image-generation` lands on Image
   generation; All settings filters by source and "not set".
4. **Guided mail** (`instance-admin-guided`): pick a preset, enter the stub
   SMTP's credentials, run the test, review, Apply → the mail gap leaves the
   overview and the history shows one change set; with a closed port the
   test fails with a reason and leaving writes nothing. (A closed port, not a
   wrong password: the stack's Mailpit accepts any credentials.)
5. **Telemetry** (`telemetry-admin-panel`): with `TELEMETRY=false` (every test
   stack) the card reads off, locked, naming the variable.

## Layout

```sh
node --test apps/web/e2e-layout/routes.test.ts
LAYOUT_ROUTE=/admin pnpm -F @thunderforge/web run e2e:layout
```

Expect: no overflow, clipping or obscured control on any admin section at
its six widths, both themes.
