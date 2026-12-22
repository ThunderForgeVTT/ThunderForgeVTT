# Data Model: Sharing a Connection With a World

One migration, `202612251000000000_connection_sharing` (research D18): two
new tables, one world column, new columns and states on
`image_generation_jobs`, two notice kinds, one plpgsql function and two
triggers.

## New: `connection_shares` (the Share)

One row per share of one connection with one world. Never deleted while
its world exists; ending sets `ended_at` (research D5).

| Column | Type | Notes |
|---|---|---|
| `id` | uuid (v7) | primary key |
| `kind` | text | the shareable kind (`local_ai`); checked against the registry in code, not a CHECK, so a later kind needs no migration (D4) |
| `connection_id` | uuid | the shared connection (for `local_ai`, a `local_ai_keys.id`); no foreign key (generic); its end is handled by the kind's trigger |
| `world_id` | uuid | `REFERENCES worlds ON DELETE CASCADE` |
| `sharer_id` | uuid, null | `REFERENCES users ON DELETE SET NULL`; null only once ended (CHECK below) |
| `sharer_name` | text | snapshot for provenance and lists |
| `run_mode` | text | `at_once` \| `waits_for_approval` (CHECK) |
| `daily_cap` | integer, null | per member, rolling 24 h; null = none; 1–200 (CHECK) |
| `targets` | text | `own_characters` \| `what_they_may_change` (CHECK) |
| `sharer_first` | boolean | default true |
| `paused_at` | timestamptz, null | null = not paused |
| `created_at`, `updated_at` | timestamptz | |
| `ended_at` | timestamptz, null | null while live |
| `ended_reason` | text, null | `stopped`, `stopped_by_gm`, `sharing_turned_off`, `connection_revoked`, `sharer_left` (CHECK) |
| `created_by`, `updated_by` | uuid, null | Constitution III provenance; `ON DELETE SET NULL` |

Constraints and indexes:

- `CHECK (ended_at IS NOT NULL OR sharer_id IS NOT NULL)` — a live share
  always has its sharer (D5).
- `CHECK ((ended_at IS NULL) = (ended_reason IS NULL))`.
- Unique partial index `(kind, connection_id, world_id) WHERE ended_at IS
  NULL` — one live share of a connection per world.
- Index `(world_id) WHERE ended_at IS NULL`; index `(connection_id) WHERE
  ended_at IS NULL` (the claim's join).

**State**: live (`ended_at` null; paused or not) → ended (terminal). A new
share of the same connection with the same world is a new row.

## New: `shared_requests` (the Shared request)

One row per request admitted through a share (research D4, D6). The
facility's record, whatever the kind.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid (v7) | primary key; the `sharedRequestId` the sharer approves |
| `share_id` | uuid | `REFERENCES connection_shares ON DELETE CASCADE` (shares go only with their world) |
| `world_id` | uuid | denormalised for the world's lists; `REFERENCES worlds ON DELETE CASCADE` |
| `asker_id` | uuid, null | `REFERENCES users ON DELETE SET NULL` |
| `asker_name` | text | snapshot |
| `kind` | text | the share's kind |
| `subject_id` | uuid | the kind's own record (for `local_ai`, the `image_generation_jobs.id`) |
| `approval` | text | `not_needed`, `awaiting`, `approved`, `declined`, `lapsed`, `stopped` (CHECK) |
| `decided_at` | timestamptz, null | |
| `decline_reason` | text, null | ≤ 300 characters |
| `counts` | boolean | default true; false once declined, lapsed, stopped, failed or interrupted (the cap reads it, D9) |
| `created_at` | timestamptz | default now() |
| `created_by`, `updated_by` | uuid, null | Constitution III provenance: the asker, then whoever last decided or ended it; `ON DELETE SET NULL` |

Indexes: `(share_id, asker_id, created_at)` (the cap);
`(share_id) WHERE approval = 'awaiting'` (the sharer's list; the lapse
sweep); unique `(kind, subject_id)`.

**Approval transitions**: a share in `at_once` mode admits as
`not_needed`; in `waits_for_approval` mode as `awaiting` → `approved` |
`declined` | `lapsed` (24 h) | `stopped` (share ended). Mode changes do not
move `awaiting` (US2-4). The sharer's own requests on their generator have
no row at all (D9).

## Changed: `image_generation_jobs`

| Column | Change |
|---|---|
| `shared_request_id` | new, uuid, null, `REFERENCES shared_requests ON DELETE NO ACTION` (so a world's cascade deletes both in one statement, and nothing else can orphan a shared job into an "own" job, D1) |
| `shared_by_name` | new, text, null: the sharer's name for provenance (D12) |
| `queued_at` | new, timestamptz, not null default now(): set at admission and again at approval; orders the queue and the not-claimed sweep (D7, D8) |
| `state` | CHECK gains `declined` and `lapsed` (both terminal) |
| `reason_code` | CHECK gains `declined`, `lapsed`, `sharing_stopped` |

Index `(state, queued_at) WHERE state = 'waiting'` replaces nothing; the
claim's two clauses use it with the share join.

Rust: `JobRow` gains `shared_request_id`, `shared_by_name`, `queued_at`;
`jobs::TERMINAL` gains `DECLINED`, `LAPSED`.

## Changed: `worlds`

| Column | Change |
|---|---|
| `connection_sharing_allowed` | new, boolean not null default true (FR-030) |

## Changed: `account_notices`

`account_notices_kind_check` is rebuilt with every existing kind plus:

- `shared_request_waiting` — to the sharer. `subject_ref`:
  `{ "sharedRequestId", "worldId" }`; `payload`: `{ "worldName",
  "askerName" }`.
- `share_stopped` — to the sharer, when the Game Master stops their share
  or turns sharing off. `subject_ref`: `{ "shareId", "worldId" }`;
  `payload`: `{ "worldName", "reason" }`.

## Function and triggers (research D5)

- `end_connection_share(share uuid, reason text)`: if live, sets
  `ended_at`, `ended_reason`; sets `approval = 'stopped', counts = false`
  on its `awaiting` requests; ends its jobs still `waiting` as
  `interrupted`, `reason_code = 'sharing_stopped'`, `counts_against_limit
  = false`, and their requests' `counts = false`. Running jobs untouched.
- `local_ai_keys_end_shares`: `AFTER UPDATE OF revoked_at` (when it turns
  non-null) `OR DELETE ON local_ai_keys` → `end_connection_share(s.id,
  'connection_revoked')` for each live share with `kind = 'local_ai' AND
  connection_id = key.id`.
- `world_members_end_shares`: `AFTER DELETE ON world_members` → each live
  share with that `world_id` and `sharer_id = OLD.user_id`, reason
  `sharer_left`.

## Validation rules (from the requirements)

| Rule | Where |
|---|---|
| Sharer owns the connection and it is live | `ShareableKind::owns`/`is_live` at share time (FR-001) |
| Sharer is a member of the world; sharing allowed; feature on | `sharing::share` (FR-001, FR-030, D14) |
| Kind declared shareable | registry lookup before anything (FR-040) |
| Daily cap 1–200 or none; decline reason ≤ 300 | CHECKs and `sharing::rules` |
| Asker is a member of the share's world, target in that world | admission (D9) |
| Only the sharer approves, declines, changes, pauses; the sharer or the world's GM stops | resolvers; reach (D13) |

## Down migration

Drops the triggers, function, `shared_requests`, `connection_shares`, the
new job columns and the world column; restores the previous CHECK lists
(jobs in `declined`/`lapsed` are first moved to `cancelled`, reason
`other`).
