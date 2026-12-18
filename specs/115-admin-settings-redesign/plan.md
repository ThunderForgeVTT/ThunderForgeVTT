# Implementation Plan: An Admin Area You Can Read at a Glance

**Branch**: `115-admin-settings-redesign` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/115-admin-settings-redesign/spec.md`

**Note**: Written after the owner's seven answers (spec Clarifications,
Session 2026-12-17) and Constitution 1.8.0 (VII gains the admin telemetry
switch). No question is open.

## Summary

The admin page keeps its shape (one `SectionStream`, lazy sections, rail on
desktop, chip strip on phones) and changes what is in it. Four server
additions carry the rest: **feature cards** declared beside the flags
(`settings/feature_cards.rs`), each naming its switch, what it needs, what
switching changes and which admin sections it owns; a **home section** for
every settings group, sent with each resolved setting; an **apply** mutation
that writes a guided setup's values all-or-none as one change set (with
dependency auto-enable for feature switches); and two read-only overview
queries, **attention** and **health**. Telemetry gains a runtime switch
(`telemetry.enabled`) that gates every exporter and the served
`/telemetry.json`, while `TELEMETRY=false` still wins. The web app replaces
the eleven sections with fourteen, plus Other settings when needed (spec Appendix A), hides the sections of
features that are off, redirects every old address, and adds a guided-setup
component (one question a step, review, one Apply) reused for mail, storage,
image generation and a sign-in provider, plus effect sentences and previews.
See [research.md](research.md) R1-R12.

## Technical Context

**Language/Version**: Rust 2024 (server, `crates/thunderforge-server`,
`apps/thunderforge`), TypeScript 5 / React 19 (web, `apps/web`,
`packages/ui`)

**Primary Dependencies**: Axum + async-graphql + sqlx (server);
opentelemetry-sdk (exporter gate); React Router, `@thunderforge/ui`
`SectionStream`, Radix (web); Playwright (e2e and the layout suite)

**Storage**: PostgreSQL. One migration: a nullable `change_set_id` on
`instance_setting_changes` (R5). No new table. sqlx offline metadata in
`.sqlx/` regenerated for the changed and new queries.

**Testing**: `cargo test -p thunderforge-server` for the settings, feature
card, attention, health and apply units; `cargo test -p thunderforge` for
the telemetry gate and startup line; Vitest for the web units; e2e slice
`instance` (`pnpm e2e:instance`) with the new `instance-admin-*` specs and
neighbours; layout suite filtered to the admin routes (`LAYOUT_ROUTE`).

**Target Platform**: Self-hosted Linux server image; Chromium (desktop and
phone widths, 320 px up).

**Project Type**: Web service + web app (existing monorepo).

**Performance Goals**: Overview's first content no slower than today's
counts (SC-009); each health part answers or is marked "did not answer" in
at most 3 s; attention is one round trip.

**Constraints**: Server stays authoritative for every switch (Principle
III); `TELEMETRY=false` stays authoritative for off (VII); no new client
store; every new page lazy-loaded; every route in
`apps/web/e2e-layout/routes.ts` and `apps/web/src/telemetry/routes.ts`.

**Scale/Scope**: ~60 declared settings, 8 feature cards, 14 sections, 4
guided setups.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

- **I. ECS owns simulation** — Not touched; admin chrome only. PASS.
- **II. Plugin-modular engine** — Not touched. PASS.
- **III. Authorization at the data boundary** — Every new query and mutation
  is admin-only through `admin_user(ctx)`; feature switching, apply and
  candidate tests are refused to anyone else whatever the UI shows. Hiding a
  section is presentation; the flag is still enforced where it was. The
  change records keep `changed_by`. PASS.
- **IV. ADRs and specs first** — ADR-124 records the runtime telemetry
  switch, which reverses ADR-114's "a change needs a restart" for the off
  direction. It lands in this change set. PASS.
- **V. Verify before claiming done** — Native `cargo check`/`test` for the
  server and app, `tsc` and Vitest for the web, the layout suite at the admin
  routes, and the slice. PASS.
- **VI. Every feature is proven by its own slice** — The slice is
  **`instance`** (`pnpm e2e:instance`), which already owns `instance-*` and
  `admin-instance-panels.spec.ts`. The new specs are named
  `instance-admin-*.spec.ts` so they join by prefix with no edit to its
  `own`. Neighbours added to the slice for the seams this changes:
  `image-generation-flag.spec.ts` (its switch moves beside its limits),
  `telemetry-admin-panel.spec.ts` (existing, extended for the telemetry card and served config), and
  `legal-enquiries.spec.ts` (the overview's attention links into it). The
  `paths` list gains `crates/thunderforge-server/src/settings/**` (already
  partly there), the new admin components and
  `apps/thunderforge/src/telemetry/**` for the gate. No standalone half: the
  layout suite is the stack-free proof of the shape (it runs against
  `mock/server.ts`). Admin is not a shared UI primitive, so the slice, not the
  full suite, gates it.
- **VII. Telemetry** — The admin switch is the 1.8.0 rule exactly: default
  on, environment off locks it, runtime off sends nothing and the next page
  loads no telemetry code, every disclosure names it, tests keep
  `TELEMETRY=false`. PASS.

Post-design re-check: unchanged; the design adds no client store, no engine
code and no unauthenticated surface.

## Project Structure

### Documentation (this feature)

```text
specs/115-admin-settings-redesign/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── graphql.md          # new and changed admin queries and mutations
│   └── admin-routes.md     # section map, addresses, redirects, hiding
└── tasks.md                # /speckit-tasks
```

### Source Code (repository root)

```text
crates/thunderforge-server/
├── migrations/<ts>_setting_change_sets.{up,down}.sql   # change_set_id
├── src/settings/
│   ├── feature_cards.rs        # NEW: cards, needs, effects, owned sections
│   ├── apply.rs                # NEW: all-or-none apply + auto-enable
│   ├── sections.rs             # NEW: group -> home section
│   ├── changes.rs              # change_set_id on records
│   ├── graphql.rs              # section on ResolvedSetting; new fields
│   ├── features.rs             # unchanged rule; flag list stays
│   └── registry/declarations.rs  # telemetry.enabled
├── src/admin_overview/         # NEW: attention.rs, health.rs, graphql.rs
├── src/mail/                   # testMailSettings(candidate)
├── src/graphql/mutations_admin.rs  # testStorageConnection(candidate)
└── src/telemetry/{gate.rs NEW, served_config.rs, status.rs}

apps/thunderforge/src/telemetry/
├── install.rs                  # exporters wrapped in the gate
└── startup_line.rs             # names the admin switch

apps/web/src/
├── api/{adminFeatures,adminOverview,instanceSettings,mail,admin}.ts
├── pages/admin/
│   ├── SettingsPage.tsx                 # 14 sections, hides owned sections
│   ├── components/adminSections.ts      # the map, owners, redirects
│   ├── overview/{OverviewSection,AttentionList,HealthList,UsageGrid}.tsx
│   ├── features/{FeaturesSection,FeatureCard,FeatureSwitch}.tsx
│   ├── sections/{IdentitySection,SignInSection,…,AllSettingsSection}.tsx
│   ├── guided/{GuidedSetup,ReviewStep,guidedSetups}.tsx
│   └── effects/{settingEffects.ts,Previews.tsx}
├── routes/AppRoutes.tsx                 # new children + redirects
└── telemetry/routes.ts                  # new templates

apps/web/e2e/instance-admin-{overview,features,sections,guided}.spec.ts
apps/web/e2e/telemetry-admin-panel.spec.ts
apps/web/e2e-layout/{routes.ts,mock/server.ts}
scripts/e2e/slices.json                  # instance slice neighbours, paths
docs/adrs/20261217-124-telemetry_admin_switch.md
README.md, docs/guides/telemetry.md, apps/landing/src/sections/WhatWeMeasure.tsx
```

**Structure Decision**: Existing monorepo homes. Server logic in
`crates/thunderforge-server` (library), the exporter wiring in
`apps/thunderforge` where the exporters are built, web UI in
`apps/web/src/pages/admin`. Nothing new needs a package: the guided-setup
component reads app API modules, so it stays in the app.

**Slice**: `scripts/e2e/slices.json` → `instance` gains the neighbours and
paths above; root `package.json` keeps `e2e:instance` and
`e2e:instance:integration` unchanged.

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| `change_set_id` column | FR-021 "one change set" | Grouping records by equal timestamps is a guess the history view could get wrong |
| Bulk `applyInstanceSettings` beside the one-key mutation | FR-021 all-or-none | Calling the one-key mutation N times can leave mail half-configured, which the owner ruled out |
| Telemetry exporter gate | VII 1.8.0 runtime off | Uninstalling providers at runtime is not supported by the SDK; a restart contradicts the owner's switch |
