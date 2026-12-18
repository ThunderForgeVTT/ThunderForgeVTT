# Research: An Admin Area You Can Read at a Glance

What exists, and what each decision builds on. File references are as of
`main` at 8d4eb831.

## R1. The page shape is already the owner's direction

- **Found**: Commit f22d0252 (2026-12-10), "Admin and world pages become one
  scrolling page each": `/admin` is one `SectionStream`
  (`packages/ui/src/section-stream/SectionStream.tsx`), every section has an
  address, sections load near the screen, the nav is a collapsible rail on
  desktop and a chip strip pinned under the app header on phones. Spec 104's
  layout suite walks it (`apps/web/e2e-layout/routes.ts`, `stream: true`).
- **Decision**: Keep it. Replace `ADMIN_SECTIONS`' eleven entries with the
  fourteen of spec Appendix A, plus a conditional fifteenth, **Other
  settings**, rendered only when a group has no home (FR-003).
- **Rejected**: Separate routes per section (undoes the owner's direction);
  tabs inside one section (the "Instance" group rail is exactly what
  confused the owner).

## R2. Where a setting lives: home section on the server

- **Found**: Every declaration has a `group`
  (`settings/registry/declarations.rs`); the web groups by it
  (`InstanceSettingsPanel.tsx`, `services/instanceSetup.ts`).
- **Decision**: `settings/sections.rs` maps group → section id
  (`Operator`, `Realm`, `Support` → `identity`; `Access` → `sign-in`;
  `Copyright notices`, `Legal prose` → `legal`; `Mail` → `mail`; `Storage` →
  `storage`; `Image generation` → `image-generation`; `Features` →
  `features`; `GitHub applications` → `integrations`; `Telemetry` →
  `telemetry`; anything else → `other`). `ResolvedSetting.section` carries it.
  A server test asserts every declared group except deliberate `other` is
  mapped, so a new group cannot silently vanish (SC-004).
- **Rejected**: A client-side map. The client never sees the declaration
  list in a test, so it could not prove completeness.

## R3. Feature cards beside the flags

- **Found**: `settings/features.rs` lists six flags (`FEATURES`), each a
  `Kind::Bool` in group `Features`; its tests refuse a flag that is declared
  and not listed. Mail's switch is `mail.enabled` (group `Mail`). Telemetry
  has no setting; it is `TELEMETRY` read once at start
  (`apps/thunderforge/src/telemetry/settings.rs`).
- **Decision**: `settings/feature_cards.rs` declares `FEATURE_CARDS`, one per
  feature: `id`, `switch_key` (a declared Bool), `name`, `description`,
  `needs` (other card ids), `needs_capabilities` (`Capability` values),
  `when_on`, `when_off` (effect text), `sections` (owned admin section ids),
  `guided_setup` (optional id), `locked_off_by` (env variables that, when
  off, lock the card off; telemetry's is `TELEMETRY`). Eight cards: image
  generation, AI assistants, book import, sheet import, demo, download in
  parts, mail, telemetry. Tests: every `FEATURES` flag has a card; every
  card's switch is a declared non-secret Bool with a default; every owned
  section id exists in the section list the server knows; `needs` has no
  cycle.
- **Why a second list and not fields on `Feature`**: `FEATURES` is also what
  members and visitors are told (`featureFlags`). Mail and telemetry are not
  flags for members; folding them in would widen that public read.
- **Owned sections**: image generation owns `image-generation`; AI
  assistants own `assistants`; mail owns `mail`. Generation records stay
  reachable while off (FR-014) from the image generation card's "Records"
  link, which opens the records list in the Features section rather than the
  hidden section.

## R4. Dependencies switch on with the feature (owner answer 1)

- **Found**: Today no feature needs another *feature*: image generation,
  book import and sheet import need file storage, which is a capability
  (`StoreAssets`), not a switch.
- **Decision**: `apply.rs` expands a request to switch a card on into the
  closure of its `needs`, in one transaction, and returns
  `alsoTurnedOn: [cardId]`. A needed card whose switch is fixed off by the
  environment refuses the whole request with its variable named. Unmet
  capabilities are reported on the card (`needsUnmet`) and refuse the
  switch-on with the capability's `what_to_set` sentence. The closure logic
  is unit-tested with a test-only card table, because the shipped table has no
  feature-to-feature edge yet.

## R5. Apply: all-or-none, one change set (owner answer 4)

- **Found**: `update_instance_setting` writes one key; its comment says there
  is deliberately no bulk form. `write_row_and_record` already wraps one
  row and its record in a transaction. Manifest-backed keys write a file then
  a row, not one transaction.
- **Decision**: `applyInstanceSettings(changes, label)` validates every change
  first (declaration exists, not fixed by the environment, validators pass);
  any refusal returns every refusal keyed by setting and writes nothing. Then
  all `Row` changes and their records go in one transaction sharing a new
  `change_set_id` (nullable column, migration). Manifest-backed and
  access-policy keys are refused by apply with "change this one on its own",
  because they cannot join the transaction; no guided setup uses them. The
  one-key mutation stays (FR-023) and records `change_set_id = NULL`. The
  comment on the one-key mutation is updated: the bulk form now exists, for
  exactly the all-or-none case.
- **Rejected**: Client-side sequencing with rollback (a crash mid-way leaves a
  half-configured mail setup, which the owner ruled out).

## R6. Testing values before they are saved

- **Found**: `sendTestMail(to)` (`mail/graphql.rs`) and
  `testStorageConnection` (`graphql/mutations_admin.rs`) test the *saved*
  configuration.
- **Decision**: Both gain an optional `candidate` input
  (`[{key, value}]`) overlaid on the resolved settings for that one test,
  never stored. Secrets in a candidate are used and dropped. A blank secret
  in a candidate means "use what is stored". Admin-only, like today. A sign-in provider gets `testOAuthProvider(candidate)`,
  which fetches its discovery document (OIDC) or its authorization endpoint
  and reports a readable reason; nothing is stored.

## R7. Telemetry's runtime switch (Constitution 1.8.0)

- **Found**: Exporters are built once in `apps/thunderforge/src/telemetry/
  install.rs` (traces, logs, metrics via OTLP). `/telemetry.json` is built
  once (`served_config.rs`: "a change needs a restart (ADR-114)").
  `TelemetryStatus` is immutable.
- **Decision**: New declaration `telemetry.enabled` (Bool, default `true`,
  group `Telemetry`, env var `THUNDERFORGE_TELEMETRY_SWITCH`).
  `telemetry/gate.rs` holds a process-wide `AtomicBool`. `install.rs` wraps
  each exporter in `Gated<E>`, which drops a batch while the gate is closed.
  The gate is set at start once settings can be read, immediately after an
  admin write of `telemetry.enabled`, and every 60 s (other replicas). The
  served `/telemetry.json` body is chosen per request: off when the gate is
  closed, so the browser's next page load loads no telemetry code. With
  `TELEMETRY=false` nothing is installed and the card is locked off by
  `locked_off_by`. ADR-124 records this.
- **Rejected**: Using `TELEMETRY` as the declaration's env var. Then
  `TELEMETRY=true` would lock the switch on, which VII 1.8.0 forbids (only off
  is the environment's to lock).

## R8. Attention (owner answer 3)

- **Found**: Readiness (`instanceReadiness`), `openLegalEnquiryCounts`,
  `undeliveredFeedback`, `mailOutbox(state)`, and moderation actions with
  `counter_notice_received` / `counter_notice_forwarded` and
  `restoration_due_at` (`moderation/mod.rs`).
- **Decision**: `adminAttention` returns a list of items `{kind, count,
  earliestDeadline, sentence, section}`: one per readiness gap, moderation
  cases awaiting a decision (deadline first), open legal enquiries, feedback
  not sent on, mail stuck in the outbox. Ordered by deadline, then kind.
  Empty list → the web shows "Everything is in order".

## R9. Health (owner answer 3)

- **Decision**: `adminHealth` runs its parts concurrently, each under a 3 s
  timeout: database (`SELECT 1`), file storage (the storage round trip
  `testStorageConnection` uses, cached 60 s), mail (when on: the last outbox
  delivery's result), telemetry (gate and destination from
  `TelemetryStatus`). Each part: `{part, state: OK|FAILING|OFF|TIMED_OUT,
  checkedAt, sentence}`. The web renders the overview's Attention and Usage
  without waiting for it (FR-008).

## R10. Guided setups

- **Found**: First-run setup renders fields from declarations with
  `SettingField` and validates with `validateStep`
  (`apps/web/src/pages/setup/steps/`, `services/instanceSetup.ts`). The
  admin list reuses `SettingField` (`InstanceSettingsPanel.tsx`).
- **Decision**: `GuidedSetup` (web) takes a definition `{id, title, steps:
  [{keys, why, presets?}], test?, summary}` and renders one step at a time
  with `SettingField`, validates on change with the same `validateStep`
  rules, shows fixed keys read-only, ends with a review (old → new; secrets
  "will be replaced") and one Apply calling `applyInstanceSettings`.
  Definitions: mail (preset choice: common SMTP providers fill host, port,
  security), storage (endpoint, region, bucket, keys; test), image
  generation (switch, limits, refused terms; effect sentences), sign-in
  provider (wraps `OAuthProviderForm`'s fields into steps; saved by the
  existing whole-provider mutation, which is already all-or-none).
- **Rejected**: Reusing `SetupPage` itself: it saves step by step by design
  (spec 040 FR-006), the opposite of the owner's answer for live changes.

## R11. Effects and previews

- **Decision**: `settingEffects.ts` maps a key to a sentence function for
  the value being typed (image limits, timeouts, mail port and security), and
  `Previews.tsx` renders realm name and welcome message as the member sees
  them, legal prose through the existing `LegalProse` renderer, and provider
  buttons through the sign-in button component. A key without an effect
  shows its declaration's `whatToSet`. Enum options are described by a label
  map with the default marked.

## R12. Addresses and redirects

- **Decision**: See [contracts/admin-routes.md](contracts/admin-routes.md).
  Child routes are generated from `ADMIN_SECTIONS` as now. Literal redirect
  routes are added for the old addresses whose section is gone
  (`/admin/configuration`, `/admin/instance`, `/admin/readiness`,
  `/admin/security`, `/admin/access`), and their templates are added to
  `apps/web/src/telemetry/routes.ts` and `apps/web/e2e-layout/routes.ts`
  (excluded: redirects). `/admin/instance?group=<slug>` resolves to the
  group's home section through `instanceGroupPath`, which every in-product
  link already uses. A hidden section's address redirects to
  `/admin/features?off=<cardId>`.
