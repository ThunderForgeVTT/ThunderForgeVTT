# Data Model: The Discord Companion

All new tables; ids are uuid v7 unless noted; every table has `created_at`.
Discord ids (snowflakes) are stored as `text`.

## discord_links — a person's linked Discord account (US6)

| Column | Type | Notes |
|---|---|---|
| user_id | uuid PK | references users ON DELETE CASCADE |
| discord_user_id | text UNIQUE | one Discord account ↔ one person |
| display_name | text | refreshed on use |
| linked_at | timestamptz | |

## discord_link_sessions — a link being made (US6)

| Column | Type | Notes |
|---|---|---|
| state | text PK | OAuth `state`, random (uuid v4); single use |
| user_id | uuid | references users ON DELETE CASCADE; who began it |
| code_verifier | text | PKCE |
| redirect_uri | text | as sent to Discord |
| expires_at | timestamptz | 10 minutes |
| consumed_at | timestamptz null | set when Discord returns |

## discord_server_settings — per Discord server (US2)

| Column | Type | Notes |
|---|---|---|
| guild_id | text PK | |
| registrations_open | bool | default true; set by the server's administrators |
| companion_installed | bool | maintained by the companion's state |

## discord_registrations — a world registered in a server (US2, US3)

| Column | Type | Notes |
|---|---|---|
| world_id | uuid PK | references worlds ON DELETE CASCADE; one server per world |
| guild_id | text | |
| channel_id | text | UNIQUE: one channel speaks for one world |
| registered_by | uuid | |
| registered_at | timestamptz | |
| state | text | `registered`, `broken` (with `broken_reason`) |
| post_choices | jsonb | `{rolls, sessions, recaps, joins}` booleans; default rolls only (owner, 2026-12-21) |
| role_loss | text | `tell` (default), `remove`, `nothing` |

Unregistering deletes the row; `discord_world_memory (world_id, guild_id,
post_choices, role_limits, role_loss, unregistered_at, unregistered_by)`
keeps the choices for a later registration in the same server (FR-032), and
who unregistered it (`game_master` or `server_administrator`) and when, for
the Connections page (US2 scenario 7). A registration in another server
drops it.

## discord_role_limits — roles that may be invited (US5)

| Column | Type | Notes |
|---|---|---|
| world_id | uuid | |
| role_id | text | |
| grants | text | `Player` or `TrustedPlayer`; never Game Master |
| self_join | bool | |
| PK | (world_id, role_id) | |

## discord_invites — an invite sent through Discord (US4)

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | |
| world_id | uuid | |
| discord_user_id | text | the one person it is for |
| token_hash | bytea UNIQUE | the button's secret, stored hashed |
| offered_actor_id | uuid null | preselected on the claim screen |
| role | text | `Player` / `TrustedPlayer` |
| state | text | `sent`, `undeliverable`, `used`, `revoked`, `expired` |
| expires_at | timestamptz | |
| via_role_id | text null | set when joined through a role limit (for role loss) |
| created_by | uuid null | the Game Master who sent it; null for a self-join |
| used_by, used_at | uuid null, timestamptz null | who joined with it; `used_at` is set exactly when `state = 'used'` |
| role_lost_at | timestamptz null | they lost `via_role_id`, handled once (research D13) |
| role_loss | text null | `told`, `removed` or `dismissed`; null under `nothing` |

Burns in the joining transaction (spec 027). The direct message is a
`discord_posts` row of kind `invite` (research D13).

## discord_requests — what the companion asks (companion writes)

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | |
| interaction_id | text UNIQUE | Discord's id; a retry is the same request |
| kind | text | `roll`, `check`, `register`, `unregister`, `list_worlds`, `close_registrations`, `open_registrations`, `invite`, `self_join`, `role_lost`, `dm_undeliverable` |
| discord_user_id | text | |
| guild_id, channel_id | text | |
| body | jsonb | the command's arguments |
| state | text | `pending` → `done` / `refused` (server sets) |
| outcome | jsonb | what to answer in Discord, player-safe |
| decided_at | timestamptz | |

## discord_posts — what to post (server writes)

| Column | Type | Notes |
|---|---|---|
| id | bigserial PK | the companion's cursor |
| world_id | uuid | |
| happening_key | text UNIQUE | e.g. `roll:<id>`, `session:<event id>`; at most once |
| kind | text | `roll`, `session_started`, `session_ended`, `recap`, `joined`, `notice`, `invite` |
| text | jsonb | the player-visible rendering |
| posted_message_id | text null | set by the companion once posted (via its state row, not an update grant) |
| channel_id | text null | a channel named outright: the farewell when a world is unregistered, sent after its registration is gone |
| recipient_discord_user_id | text null | an `invite`'s member: a direct message, never a channel post (set exactly for `invite`) |

## discord_companion_state — the companion's own state (companion writes)

| Column | Type | Notes |
|---|---|---|
| id | int PK (always 1) | one companion per instance |
| last_seen_at | timestamptz | connected = seen within 45 s |
| guilds | jsonb | the servers it is in: `id`, `name`, `channels` (text channels: id, name) and `linked_members` (the linked Discord accounts among its members; research D2); where a world is registered, also `roles` (id, name) and `members` (id, name, role_ids) (research D13) |
| post_cursor | bigint | last `discord_posts.id` posted |
| errors | jsonb | last error per guild, fixed reasons |

## world_roll_records (changed)

`source text not null default 'app'` (`app`, `assistant`, `discord`).

## World events (new codes)

`SESSION_STARTED`, `SESSION_ENDED` (payload `{byUserId}`), and
`DISCORD_REGISTRATION_CHANGED` (payload `{state}`), registered in
`telemetry/event_names.rs`.

## Role `thunderforge_discord`

NOLOGIN group role (created by migration where permitted): SELECT/INSERT on
`discord_requests`; SELECT on `discord_posts`, `discord_registrations`'
server/channel/world/post-choice columns (a view `discord_companion_view`),
`discord_role_limits`, `discord_links (user_id, discord_user_id)`;
INSERT/UPDATE on `discord_companion_state`. Nothing else.
