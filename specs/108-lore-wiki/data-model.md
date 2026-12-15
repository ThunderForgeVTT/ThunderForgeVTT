# Data Model: Lore as a Wiki

New and changed tables. One migration per story, under
`crates/thunderforge-server/migrations/2026-12-15-1000NN-0000_<name>/`.

## US1 — `lore_imagery`

`world_lore_entries` gains:

| Column | Type | Notes |
|---|---|---|
| `cover_asset_id` | UUID NULL | FK `world_lore_image_assets(id)` ON DELETE SET NULL |
| `cover_focal_x` | REAL NOT NULL DEFAULT 0.5 | 0.0–1.0, CHECK |
| `cover_focal_y` | REAL NOT NULL DEFAULT 0.5 | 0.0–1.0, CHECK |
| `lead_asset_id` | UUID NULL | FK `world_lore_image_assets(id)` ON DELETE SET NULL |
| `lead_caption` | TEXT NULL | ≤ 280 chars |
| `drop_cap` | BOOLEAN NOT NULL DEFAULT FALSE | |

Rule: a cover or lead asset must belong to the same entry
(`world_lore_image_assets.lore_entry_id = id`), checked by the mutation.

Document and secret blocks live in `content` (research R2); no table.

## US2 — `lore_wiki`

`world_lore_aliases`

| Column | Type | Notes |
|---|---|---|
| `id` | UUID PK | |
| `world_id` | UUID NOT NULL | FK worlds ON DELETE CASCADE |
| `lore_entry_id` | UUID NOT NULL | FK ON DELETE CASCADE |
| `alias` | TEXT NOT NULL | 1–120 chars |
| `created_by` | UUID NULL | |
| `created_at` | TIMESTAMP NOT NULL | |

Unique index on `(world_id, lower(alias))`. The mutation also refuses an
alias equal (case-insensitively) to another entry's title.

## US3 — `lore_kinds`

`world_lore_kinds`

| Column | Type | Notes |
|---|---|---|
| `id` | UUID PK | |
| `world_id` | UUID NOT NULL | FK worlds ON DELETE CASCADE |
| `name` | TEXT NOT NULL | unique per world, case-insensitive |
| `fields` | JSONB NOT NULL | `[{key, label, gmOnly}]`, ordered, keys unique |
| `created_by`, `created_at`, `updated_at` | | |

`world_lore_entries` gains `kind TEXT NULL` (a built-in key or a custom
kind's id) and `field_values JSONB NOT NULL DEFAULT '{}'`.

## US4 — `lore_secrets`

- `world_reveals` gains `target_secret_key TEXT NULL`; `target_kind`
  accepts `lore_secret` (with `target_lore_entry_id` and the key set).
- `world_reveal_log`: id, world_id, target_kind, target_lore_entry_id,
  target_secret_key, to_actor_id NULL, action (`reveal` | `withdraw`),
  by_user_id, at.
- `world_lore_links` gains `secret_key TEXT NULL`.
- `world_lore_player_notes`: lore_entry_id, user_id (PK both), body TEXT
  (≤ 20 000 chars), updated_at.

## US5 — `lore_time_and_place`

- `world_calendars`: world_id PK (FK worlds ON DELETE CASCADE), months
  JSONB `[{name, days}]` (1–24 months, 1–100 days), eras JSONB
  `[{name, startYear}]`, updated_by, updated_at.
- `world_lore_entries` gains `date_start_year INT`, `date_start_month
  INT`, `date_start_day INT`, `date_end_year INT`, `date_end_month INT`,
  `date_end_day INT` (all NULL; month/day need year; end ≥ start, checked
  by the mutation).
- `world_lore_map_pins`: lore_entry_id PK (FK ON DELETE CASCADE), world_id,
  x REAL, y REAL (0.0–1.0), updated_by, updated_at.
- `world_session_recaps`: id, world_id, number INT, title TEXT, played_on
  DATE NULL, body TEXT, created_by, created_at, updated_at; unique
  `(world_id, number)`.
- `world_lore_links` gains `source_session_recap_id UUID NULL` (FK ON
  DELETE CASCADE), and its one-source check includes it.

## Derived, not stored

- **Wanted titles**: `world_lore_links` rows with `target_kind =
  'unresolved'`, re-resolved when asked (aliases and new entries).
- **Orphans**: entries with no visible link in or out.
- **Stale drafts**: hidden entries with `updated_at` older than 30 days.
- **Duplicate titles**: entries sharing `lower(title)` in a world.
- **Last came up**: the newest recap with a link row to the entry.
