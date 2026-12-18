---
description: "Task list for spec 115, an admin area you can read at a glance"
---

# Tasks: An Admin Area You Can Read at a Glance

**Input**: Design documents from `/specs/115-admin-settings-redesign/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/

**Tests**: Included. Constitution VI makes the slice the proof, and the
server's completeness rules (every group has a home, every flag a card) are
tests by design (SC-004, SC-005).

**Organization**: Grouped by user story. Paths are from the repository root.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story the task belongs to (US1-US6)

## Phase 1: Setup

- [x] T001 Add the neighbours `image-generation-flag.spec.ts` (its switch moves beside its limits), `telemetry-admin-panel.spec.ts` (the telemetry card) and `legal-enquiries.spec.ts` (attention links into it) to the `instance` slice, and the paths `crates/thunderforge-server/src/settings/**`, `crates/thunderforge-server/src/admin_overview/**`, `apps/web/src/pages/admin/**`, `apps/web/src/api/{adminFeatures,adminOverview}.ts`, in scripts/e2e/slices.json (each path once a file under it is tracked, since the check refuses a path that matches nothing); confirm `node scripts/check-e2e-slices.mjs` passes
- [x] T002 [P] Write ADR-124, the runtime telemetry switch (VII 1.8.0, reverses ADR-114's restart rule for off only), in docs/adrs/20261217-124-telemetry_admin_switch.md and list it in docs/adrs/README.md

---

## Phase 2: Foundational (blocking)

**Purpose**: The section map, on the server and in the web, and the new
addresses. Every story renders into it.

- [x] T003 Create `section_for_group` and `SECTION_IDS` (research R2) in crates/thunderforge-server/src/settings/sections.rs, with a test that every group used in `declarations()` maps to a known id other than `other`, and register the module in crates/thunderforge-server/src/settings/mod.rs
- [x] T004 Add `section: String` to `GraphQLResolvedSetting` from `section_for_group(declaration.group)` in crates/thunderforge-server/src/settings/graphql.rs, and `section` to `ResolvedSetting` and its query in apps/web/src/api/instanceSettings.ts
- [x] T005 Replace the eleven entries of `ADMIN_SECTIONS` with the fifteen of contracts/admin-routes.md (`other` flagged as conditional; no owner field on the client: which sections a feature owns comes only from the server's cards, FR-013) in apps/web/src/pages/admin/components/adminSections.ts, and update apps/web/src/pages/admin/components/__tests__/adminSections.test.ts
- [x] T006 Add literal redirect routes for `/admin/configuration`, `/admin/instance` (reading `?group=` through a small `InstanceGroupRedirect`), `/admin/readiness`, `/admin/security`, `/admin/access`, and repoint `/admin/oauth`, `/admin/system`, `/admin/analytics` per contracts/admin-routes.md in apps/web/src/routes/AppRoutes.tsx; make `instanceGroupPath` in apps/web/src/pages/admin/components/InstanceSettingsPanel.tsx return the group's home section address
- [x] T007 [P] Add every new template to apps/web/src/telemetry/routes.ts and every new literal path to apps/web/e2e-layout/routes.ts (redirects `excluded` with a reason); run `node --test apps/web/e2e-layout/routes.test.ts` and `pnpm -F @thunderforge/web exec vitest run src/telemetry`
- [x] T008 Restructure apps/web/src/pages/admin/SettingsPage.tsx onto the new map: one lazily loaded body per section under apps/web/src/pages/admin/sections/, moving existing panels unchanged into their new homes (OAuth + Access + Security → `SignInSection.tsx`; GitHub apps + manifest → `IntegrationsSection.tsx`; Legal enquiries + undelivered feedback + legal groups → `LegalSection.tsx`; disk usage → `StorageSection.tsx`; assistants usage → `AssistantsSection.tsx`; generation records → `ImageGenerationSection.tsx`; Telemetry panel → `TelemetrySection.tsx`; Mail panel → `MailSection.tsx`), keeping `React.lazy` per section

**Checkpoint**: `/admin` renders fourteen sections with today's content in its new places; every old address lands on content.

---

## Phase 3: User Story 3 - Settings live in small sections, one per job (Priority: P1)

**Goal**: Each setting appears in its home section with value, source, history and environment lock; All settings is the audit view.

**Independent Test**: Every declared setting reachable from exactly one home section and from All settings; old `?group=` links land on its home.

- [x] T009 [P] [US3] Create `SectionSettings` (renders `SettingRow` for every resolved setting whose `section` matches, grouped by registry group with its title) in apps/web/src/pages/admin/sections/SectionSettings.tsx, reading the one cached settings fetch shared by all sections (apps/web/src/pages/admin/useInstanceSettings.ts)
- [x] T010 [US3] Use `SectionSettings` in IdentitySection, SignInSection (Access group), MailSection, StorageSection, ImageGenerationSection, LegalSection and TelemetrySection under apps/web/src/pages/admin/sections/, and an `OtherSection.tsx` rendered only when a setting's section is `other`
- [x] T011 [US3] Create `AllSettingsSection.tsx` (every setting; filters by section, source and "not set"; each row links to its home; secrets as set/not set) in apps/web/src/pages/admin/sections/AllSettingsSection.tsx, replacing InstanceSettingsPanel's group rail; keep `SettingRow`, `SettingChangeRow` and `asRequiredSetting` exported from InstanceSettingsPanel.tsx for reuse
- [x] T012 [P] [US3] Vitest for the section filter and All settings filters in apps/web/src/pages/admin/sections/__tests__/sections.test.ts
- [x] T013 [US3] E2E apps/web/e2e/instance-admin-sections.spec.ts: each old address lands on content (SC-007); `/admin/instance?group=image-generation` lands on Image generation; a daily limit is found and saved in Image generation; All settings filters by source; at 390 px no horizontal scroll
- [x] T014 [US3] Update locators in the existing admin specs the move touches (apps/web/e2e/admin-instance-panels.spec.ts, apps/web/e2e/instance-feature-flags.spec.ts, apps/web/e2e/image-generation-flag.spec.ts, apps/web/e2e/mail-delivery.spec.ts, apps/web/e2e/instance-settings.spec.ts, apps/web/e2e/instance-readiness.spec.ts, apps/web/e2e/instance-mail-form.spec.ts) without changing what they assert

**Checkpoint**: The owner's "find the daily picture limit" takes one click.

---

## Phase 4: User Story 2 - Features switched as features, the admin follows (Priority: P1)

**Goal**: A Features section of cards; switching a card hides or shows the sections it owns; needed features switch on with it; switches also sit with their settings.

**Independent Test**: quickstart.md scenario 2.

### Server

- [x] T015 [US2] Declare `telemetry.enabled` (Bool, default "true", group "Telemetry", env `THUNDERFORGE_TELEMETRY_SWITCH`, `Offered`) in crates/thunderforge-server/src/settings/registry/declarations.rs and map group "Telemetry" in sections.rs
- [x] T016 [US2] Create `FEATURE_CARDS` (eight cards, research R3, data-model FeatureCard) and its tests (every flag has a card; switch is a declared non-secret Bool with default; sections known; needs acyclic) in crates/thunderforge-server/src/settings/feature_cards.rs
- [x] T017 [US2] Add `adminFeatures` (FeatureState: on, source, fixedBy, lockedOffBy, needsUnmet from readiness capabilities, setupCompleted) to crates/thunderforge-server/src/settings/graphql.rs, admin-only, with a test that a non-administrator is refused (FR-029)
- [x] T018 [US2] Migration crates/thunderforge-server/migrations/<ts>_setting_change_sets.{up,down}.sql adding nullable `change_set_id UUID` and a partial index to `instance_setting_changes`; thread `change_set_id` through `NewInstanceSettingChange` and `insert_change` in crates/thunderforge-server/src/settings/changes.rs, and expose `changeSetId` on `InstanceSettingChange`
- [x] T019 [US2] Create `apply_settings` (validate all, refuse manifest/access-policy keys, expand feature switch-ons to the `needs` closure, refuse a needed card locked off or an unmet capability, write all rows + records in one transaction with one change_set_id) with unit tests using a test-only card table in crates/thunderforge-server/src/settings/apply.rs, and the `applyInstanceSettings` mutation in crates/thunderforge-server/src/settings/graphql.rs (contracts/graphql.md), refused to a non-administrator (tested)
- [x] T020 [US2] Regenerate sqlx offline metadata for the changed/new queries (`cargo sqlx prepare --workspace` against the test database) into .sqlx/
- [x] T021 [US2] Telemetry gate: `telemetry/gate.rs` (AtomicBool, `set`, `is_open`, a 60 s refresher reading `telemetry.enabled`) in crates/thunderforge-server/src/telemetry/; close/open it right after a write of `telemetry.enabled` in changes.rs and apply.rs; serve `/telemetry.json` and `/demo/telemetry.json` per request from the gate in crates/thunderforge-server/src/telemetry/served_config.rs
- [x] T022 [US2] Wrap the span, log and metric exporters in a `Gated<E>` that drops a batch while the gate is closed in apps/thunderforge/src/telemetry/install.rs, with a pipeline test that a closed gate exports nothing, in apps/thunderforge/src/telemetry/pipeline_tests.rs
- [x] T023 [P] [US2] Name the admin switch in the startup line (apps/thunderforge/src/telemetry/startup_line.rs and its disclosure tests), README.md, docs/guides/telemetry.md and apps/landing/src/sections/WhatWeMeasure.tsx (FR-010a)

### Web

- [x] T024 [P] [US2] `fetchAdminFeatures`, `applyInstanceSettings` and a small subscribe/refresh store so every section sees switches at once in apps/web/src/api/adminFeatures.ts
- [x] T025 [US2] `FeatureCard` and `FeatureSwitch` (state, source, lock reason, needs and unmet needs, effect text shown in the confirm before switching, "Also turned on: …" after, records link for image generation) in apps/web/src/pages/admin/features/; `FeaturesSection.tsx` lists the cards and scrolls to `?off=<id>` with "This feature is off."
- [x] T026 [US2] Put `FeatureSwitch` at the top of each owned section and of TelemetrySection (FR-017a); refresh feature flags (`refreshFeatureFlags`) after any switch
- [x] T027 [US2] Hide owned sections of cards that are off from the stream and nav, and replace a hidden section's address with `/admin/features?off=<id>`, in apps/web/src/pages/admin/SettingsPage.tsx; offer the guided setup on switch-on when `setupCompleted` is false
- [x] T028 [US2] Keep generation records reachable while image generation is off (records list opened from its card) in apps/web/src/pages/admin/features/FeatureRecords.tsx
- [x] T029 [P] [US2] Answer `adminFeatures`, `adminAttention`, `adminHealth` and `applyInstanceSettings` in the layout mock apps/web/e2e-layout/mock/server.ts
- [x] T030 [US2] E2E apps/web/e2e/instance-admin-features.spec.ts per quickstart scenario 2 (off hides nav entry and section, old address lands on card, member refused, records reachable; on restores old limits; switch also in the Image generation section; the switch and its confirm operated by keyboard alone, FR-028)
- [x] T031 [P] [US2] E2E (extend the existing) apps/web/e2e/telemetry-admin-panel.spec.ts: under `TELEMETRY=false` the telemetry card reads off, locked, naming the variable; `/telemetry.json` is `{"enabled":false}`

**Checkpoint**: The owner's report is fixed: the image generation switch is in Features and beside its limits.

---

## Phase 5: User Story 1 - The overview says whether the instance is all right (Priority: P1)

**Goal**: Needs attention, Health, Usage, in that order.

**Independent Test**: quickstart.md scenario 1.

- [x] T032 [US1] `admin_overview/attention.rs` (readiness gaps, moderation cases awaiting decision with earliest `restoration_due_at`, open legal enquiries, undelivered feedback, undelivered outbox mail; ordered) with tests, in crates/thunderforge-server/src/admin_overview/
- [x] T033 [US1] `admin_overview/health.rs` (database, storage round trip cached 60 s, mail last delivery when on, telemetry gate/destination; each under 3 s, TIMED_OUT otherwise) with tests, and `adminAttention`/`adminHealth` in admin_overview/graphql.rs, registered in the admin schema; both refused to a non-administrator (tested)
- [x] T034 [P] [US1] `fetchAdminAttention`, `fetchAdminHealth` in apps/web/src/api/adminOverview.ts
- [x] T035 [US1] `OverviewSection` with `AttentionList` ("Everything is in order" when empty; deadlines first; links), `HealthList` (renders independently with "checking"), `UsageGrid` (today's MetricsCard counts, after the other two) in apps/web/src/pages/admin/overview/; text never relies on colour alone; phone order puts attention first
- [x] T036 [US1] E2E apps/web/e2e/instance-admin-overview.spec.ts per quickstart scenario 1, desktop and 390 px

**Checkpoint**: MVP complete (US3 + US2 + US1).

---

## Phase 6: User Story 4 - Guided setups (Priority: P2)

**Goal**: One question a step, inline validation, a test, review, one Apply.

**Independent Test**: quickstart.md scenario 4.

- [x] T037 [US4] Optional `candidate` overlay for `sendTestMail` in crates/thunderforge-server/src/mail/graphql.rs and `testStorageConnection` in crates/thunderforge-server/src/graphql/mutations_admin.rs (never stored; blank secret = stored), and a new `testOAuthProvider(candidate)` that fetches the provider's discovery or authorization endpoint and reports a readable reason (FR-020), with tests
- [x] T038 [US4] `GuidedSetup` (steps with `SettingField`, inline `validateStep` rules, fixed keys read-only, test step, review old → new with secrets as "will be replaced", one Apply via `applyInstanceSettings`, refusals shown at their step, nothing written before Apply) in apps/web/src/pages/admin/guided/GuidedSetup.tsx
- [x] T039 [US4] Definitions for mail (provider presets), storage, image generation in apps/web/src/pages/admin/guided/guidedSetups.ts, opened from their sections and from their attention items
- [x] T040 [US4] Sign-in provider guided flow wrapping the OAuthProviderForm fields into steps, with a test step calling `testOAuthProvider`, a review, and one Apply through the existing whole-provider mutation, in apps/web/src/pages/admin/guided/ProviderSetup.tsx
- [x] T041 [P] [US4] Vitest for GuidedSetup's review and refusal mapping in apps/web/src/pages/admin/guided/__tests__/GuidedSetup.test.tsx
- [x] T042 [US4] E2E apps/web/e2e/instance-admin-guided.spec.ts per quickstart scenario 4 (preset, test, review, Apply → one change set; wrong password → reason, nothing written)

---

## Phase 7: User Story 5 - Choices show their effect (Priority: P2)

- [x] T043 [P] [US5] `settingEffects.ts` (image limits incl. 0, timeouts, mail port/security) and enum option labels with the default marked in apps/web/src/pages/admin/effects/settingEffects.ts, used by `SettingRow` and GuidedSetup
- [x] T044 [US5] Previews for realm name, welcome message, legal prose (through `LegalProse`) and sign-in buttons in apps/web/src/pages/admin/effects/Previews.tsx, shown beside those fields
- [x] T045 [P] [US5] Vitest for effect sentences in apps/web/src/pages/admin/effects/__tests__/settingEffects.test.ts

---

## Phase 8: User Story 6 - Everything else keeps working (Priority: P3)

- [x] T046 [US6] Run the `instance` slice (`THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 pnpm e2e:instance`) plus `moderation` and `play-pause` spec files that open admin sections; fix locators only; record the result here

---

## Phase 9: Polish

- [x] T047 Layout: `LAYOUT_ROUTE=/admin pnpm -F @thunderforge/web run e2e:layout`; fix overflow, obscured controls and the suite's accessibility-rule findings at six widths, both themes (FR-027, FR-028, SC-008)
- [x] T048 [P] Remove what the move left unused (InstanceSettingsPanel group rail, ReadinessPanel if fully absorbed) and keep files under 1000 lines
- [x] T049 Record the proof: slice result, layout result, unit runs, and the overview's first-content time against `main` on the same stack (SC-009), in this file's Proof section

## Proof

Recorded 2026-12-17, on `115-admin-settings-redesign` rebased onto `main`
at `ed3fc71f` (spec 114), against this checkout's own e2e stack.

- **Server unit tests**: `cargo test -p thunderforge-server --lib --
  graphql:: settings:: admin:: mail::`: 932 passed, 0 failed (4 ignored).
  Covers the candidate overlay, `testOauthProvider`'s probe and verdicts,
  the claimed outbox insert, the admin and play-pause surface tables, and
  the MCP tables. Earlier run, with `telemetry::` also: 159 of 160 passed;
  the one failure was the admin-surface SDL reader missing a field whose
  arguments span lines. That is fixed.
- **Compile**: `cargo check -p thunderforge-server --lib --tests` and
  `cargo check -p thunderforge --bins --tests` are clean. sqlx metadata
  has 1 new query. The schema is regenerated from the server, and 502 web
  operations are valid against it.
- **Web unit tests**: vitest on `src/pages/admin`, `src/routes`,
  `src/telemetry` and `src/pages/setup`: 14 files, 80 tests pass. tsc is
  clean, and eslint `--max-warnings=0` is clean on the touched folders.
- **E2E, the `instance` slice** (T046): 66 passed, 0 failed, 0 flaky, 0
  skipped, across the parallel, first-run and GitHub-apps lanes. That
  includes `instance-admin-guided` (T042) and `two-factor-admin`.
- **E2E, other specs that open admin sections** (T046): auth-providers,
  dmca-counter-notice, feedback-status, legal-enquiries, play-pause,
  play-pause-lift, play-pause-request, sharing-attestation,
  system-settings, telemetry-admin-panel, two-factor-admin, two-factor,
  world-administration, image-generation-flag and connections-page. 58 of
  59 passed. The failure was two-factor's policy switch, still looked up
  under `#section-security`. Its locator was fixed (named, inside
  `#section-sign-in`), and a rerun of two-factor passed 7 of 7.
- **Two-factor-admin flake**: there was no wiped input. A late lazy panel
  suspended the shared Sign-in section. T008 now imports that section's
  panels statically, and two-factor-admin has passed in every run since.
- **Layout** (T047): `LAYOUT_ROUTE=/admin LAYOUT_TIER=full`, with every
  feature card on (the route names every Features switch through spec
  114's per-route `flags`): 43 passed at six widths, both themes, empty,
  ordinary and stress content. The telemetry scroll region is now
  focusable (axe scrollable-region-focusable at 320 px). Its two
  known-problem entries went stale with the wrapping fix and were
  removed. The quick tier then passed 12 of 12 with a clean teardown.
- **SC-009** (how fast the overview first appears): a timed run on
  vtt-dev needs an admin session the coordinator does not hold, so the
  measure is the code the admin page must load before it can draw. Both
  builds were made with `vite build` on 2026-12-18. Counting the static
  imports from the admin route's page chunk, main `60e8704a` loads 19
  files, 548 KiB raw or 180 KiB gzip. This branch loads the same 19
  files, 548 KiB raw or 181 KiB gzip. The sections load lazily, so the
  first screen carries no more code than before. The owner may confirm
  by eye on vtt-dev.

## Dependencies

- Phase 1 → Phase 2 → stories. US3 (Phase 3) first because US2 and US1
  render into its sections; US2 before US1 because attention links to cards
  and health reads the telemetry gate. US4 needs US2's apply (T019). US5 is
  independent after Phase 2. US6 and Polish last.
- T018 → T019 → T020 (metadata after the queries exist). T021 → T022.

## Parallel examples

- Phase 2: T007 beside T003-T004.
- US2: T023, T024, T029 beside the server tasks; T031 beside T030.
- US1: T034 beside T032-T033.
- US5: T043 and T045 together.

## Implementation strategy

MVP is Phases 1-5: the sections (US3), the Features section with switches
beside their settings (US2, which fixes the owner's report), and the
overview (US1). Then guided setups (US4), effects (US5), and the regression
pass (US6). Each phase ends on its own e2e spec in the `instance` slice.
