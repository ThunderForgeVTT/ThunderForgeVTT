# Data Model: A Person's Connections Are Theirs Alone

This spec adds one table and changes no existing column. Everything else is
behaviour on existing rows.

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

## Changed behaviour on existing rows

| Row | Change |
|---|---|
| Assistant grant cache (in memory) | Forgotten on every connection ending, in this process and, by a notification on the existing listener, in every other (R1) |
| `local_ai_keys` | Revoked with reason `account_disabled` when the owner is disabled (R7); the claim query requires `revoked_at IS NULL` and the owner in good standing (R2) |
| `image_generation_jobs` | Prompts readable by an administrator only through an open moderation case on the job's picture; each reading recorded (R3) |
| Moderation case views | A new kind of recorded event, "prompt viewed", tied to the case and told to the person (R3) |

## Notification channel

`assistant_connection_ended` on the existing world-events `PgListener`
connection (no second listener): payload is the ended connection's id.
