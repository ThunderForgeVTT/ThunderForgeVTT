# Data Model: An Admin Area You Can Read at a Glance

## Stored

### `instance_setting_changes` (changed)

| Column | Type | Note |
|---|---|---|
| `change_set_id` | `UUID NULL` | NEW. Shared by every record one `applyInstanceSettings` wrote, including features switched on as a dependency. `NULL` for a one-key write. Indexed (partial, `WHERE change_set_id IS NOT NULL`). |

No other table changes. `telemetry.enabled` is a new row-backed declaration,
so it lives in `instance_settings` like every other setting.

## Declared in code (server)

### FeatureCard (`settings/feature_cards.rs`)

| Field | Meaning |
|---|---|
| `id` | Stable id (`image-generation`, `ai-assistants`, `book-import`, `sheet-import`, `demo`, `download-in-parts`, `mail`, `telemetry`) |
| `switch_key` | A declared non-secret `Kind::Bool` setting |
| `name`, `description` | For an operator |
| `needs` | Other card ids switched on with this one (R4) |
| `needs_capabilities` | `Capability` values that must be available to switch on |
| `when_on`, `when_off` | What switching changes for members, visitors and work in progress |
| `sections` | Admin section ids hidden while off |
| `guided_setup` | Optional guided setup id offered on first switch-on |
| `locked_off_by` | Environment variables that, when they say off, lock the card off |

Validation (tests): unique ids; switch declared, Bool, non-secret, has a
default; every `FEATURES` flag has a card; `sections` ⊂ known section ids;
`needs` acyclic and refers to known ids.

### Section map (`settings/sections.rs`)

`section_for_group(group) -> &'static str`. Known ids: `overview`,
`features`, `identity`, `sign-in`, `mail`, `storage`, `image-generation`,
`assistants`, `legal`, `moderation`, `play-pauses`, `integrations`,
`telemetry`, `all-settings`, `other`.

## Resolved (read models, not stored)

### FeatureState

`card` fields + `on: bool`, `source: DEFAULT|INSTANCE|ENVIRONMENT`,
`fixedBy: String?`, `lockedOffBy: String?`, `needsUnmet: [{capability,
sentence}]`, `setupCompleted: bool` (every key of its guided setup has a
value).

State transitions: `off → on` (admin, or as a dependency of another card);
`on → off` (admin). Neither changes any other setting or any content
(FR-016). `ENVIRONMENT` or `lockedOffBy` → no transition offered.

### AttentionItem

`kind: CAPABILITY_GAP|MODERATION_DEADLINE|LEGAL_ENQUIRY|FEEDBACK_UNSENT|
MAIL_UNDELIVERED`, `count`, `earliestDeadline?`, `sentence`, `section`,
`anchor?`.

### HealthPart

`part: DATABASE|STORAGE|MAIL|TELEMETRY`, `state: OK|FAILING|OFF|TIMED_OUT`,
`checkedAt`, `sentence` (what people notice when it is not OK).

### ApplyResult

`settings: [ResolvedSetting]`, `alsoTurnedOn: [cardId]`, `changeSetId`, or
`refusals: [{key, reason}]` with nothing written.

## Web (presentation only)

- **AdminSection**: `id`, `label`, `description`, `to`, `icon`, `testId`,
  `ownedBy?: cardId`. The list is `ADMIN_SECTIONS`; owners come from the
  server's cards so the two cannot disagree (FR-013).
- **GuidedSetupDefinition**: `id`, `title`, `steps[{keys, why, presets?}]`,
  `test?: "mail"|"storage"`, `summary(values) -> string`.
