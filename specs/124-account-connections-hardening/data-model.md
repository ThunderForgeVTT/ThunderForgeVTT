# Data Model: A Person's Connections Are Theirs Alone

This spec adds three tables (`connection_refusals`; `picture_reports` and
`picture_report_events` for US5) and one account notice kind, and changes no
existing column. Everything else is behaviour on existing rows.

## New: `connection_refusals`

One row per refused request for a connection, or for something belonging to
one, that the caller does not own (FR-003, research R5).

| Column | Type | Notes |
|---|---|---|
| `id` | uuid (v7) | primary key |
| `user_id` | uuid, null | who asked; null when unauthenticated (a worker key that resolves to no one); `ON DELETE SET NULL` |
| `kind` | text | `assistant`, `local_ai`, `dndbeyond`, `discord` (check constraint) |
| `path` | text | a fixed path name (`graphql.imageGenerationJob`, `mcp.cancelImageGeneration`, `worker.claim`, …); never free text from the request |
| `at` | timestamptz | default now() |

- Never stores the target id: the table must not become a map of who has
  what connected.
- Index on `(user_id, at)` for the rate limit (30 in 10 minutes).
- Rows older than 90 days are deleted by the existing sweep.
- Readable by administrators as counts by kind, path and day only.

## New: `picture_reports` (US5, research R3)

One row per report case about one accepted generated picture.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid (v7) | primary key; the report's (case's) id |
| `job_id` | uuid | the accepted `image_generation_jobs` row that names the picture; no foreign key, so the report survives the world's deletion, as moderation history does |
| `world_id` | uuid | the picture's world, at the time of the report; no foreign key, same reason |
| `opened_at` | timestamptz | default now() |
| `closed_at` | timestamptz, null | null while open |
| `closed_by` | uuid, null | the administrator who closed it |

- At most one open report per picture: a partial unique index on `job_id`
  where `closed_at IS NULL`; a further report while open joins it.
- No requester column: who asked for the picture is read from the job (and
  its `copied_from` chain) when the prompt is opened.

## New: `picture_report_events`

The report's log, append-only, as `content_moderation_actions` is a case's.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid (v7) | primary key |
| `report_id` | uuid | references `picture_reports`, `ON DELETE CASCADE` |
| `action` | text | `reported`, `prompt_viewed`, `closed` (check constraint) |
| `actor_id` | uuid, null | who: the reporter, or the administrator; no foreign key (survives account deletion, as moderation rows do) |
| `reason` | text, null | the reporter's words for `reported` (1–1000 characters); null otherwise |
| `at` | timestamptz | default now() |

## New account notice kind: `prompt_viewed`

Added to `account_notices_kind_check`. To the person who asked for the
picture (the original's requester for a copy). `subject_ref`:
`{ "reportId", "pictureId", "worldId" }`; `payload`: `{ "worldName" }`.
Rendered by the client: "An administrator read the description you gave for
a picture in {world} while handling a report about it."

## Changed behaviour on existing rows

| Row | Change |
|---|---|
| Assistant grant cache (in memory) | Forgotten on every connection ending, in this process and, by a notification on the existing listener, in every other (R1) |
| `local_ai_keys` | Revoked when the owner is disabled, their running jobs interrupted with the message "The account was disabled" (R7; the table has no revoke-reason column, so none is stored on the key); the claim query requires `revoked_at IS NULL` and the owner in good standing (R2) |
| `image_generation_jobs` | Prompts readable by an administrator only through an open picture report on the job; each reading is a `prompt_viewed` event and a notice (R3). Administrators otherwise read counts by world, outcome and day |
| Image provenance (`generation`) | Answers the reader's own rights; the administrator flag adds nothing (R3) |

## Notification channel

`assistant_connection_ended` on the existing world-events `PgListener`
connection (no second listener): payload is the ended connection's id.
