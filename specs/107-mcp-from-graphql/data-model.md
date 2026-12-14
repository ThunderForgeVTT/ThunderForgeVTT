# Data Model: AI Assistants Through MCP

Three additive Diesel migrations under
`crates/thunderforge-server/migrations/`, paired `up.sql`/`down.sql`:

1. `2026-12-14-100000-0000_assistant_connections`: clients, consent,
   connections, tokens, calls and the world capabilities. It lands with US1,
   because the debug mint route of research R15 writes connections before
   the consent flow (US3) exists.
2. `2026-12-14-100001-0000_assistant_provenance`: provenance and writes
   (US2).
3. `2026-12-14-100002-0000_assistant_import_links`: import links (US5).

Every new table carries `created_at`; tables a person changes carry
`created_by`/`updated_by` (constitution III).

## assistant_clients

A client that registered (dynamic registration or a metadata document).

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | |
| client_id | text unique | issued (registration) or the metadata URL |
| client_name | text | as the client declared it, trimmed to 100 chars |
| redirect_uris | text[] | exact match; loopback any port |
| registration | text | `dynamic` or `metadata_document` |
| created_at | timestamptz | |

Unused clients (no connection, older than 30 days) are pruned.

## assistant_consent_requests

One trip through `/oauth/authorize` → consent page.

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | in the consent page URL |
| client_id | uuid FK assistant_clients | |
| redirect_uri, state | text | |
| code_challenge | text | S256 only |
| requested_scopes | text[] | what the client asked; the person decides |
| user_id | uuid null | set when a signed-in person opens it |
| decided_at | timestamptz null | |
| outcome | text null | `granted`, `declined`, `expired` |
| expires_at | timestamptz | 10 minutes |

## assistant_connections

One person's grant to one client (FR-016–FR-024).

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | |
| user_id | uuid FK users | cascade on account deletion |
| client_id | uuid FK assistant_clients | |
| client_name | text | copied, for the tag and the list |
| scopes | text[] | subset of `SCOPES` |
| created_at, last_used_at | timestamptz | `last_used_at` moves on each call or refresh |
| revoked_at | timestamptz null | |
| revoked_reason | text null | `person`, `signed_out_everywhere`, `password_changed`, `suspended`, `idle`, `reuse_detected`, `operator_off` |
| created_by, updated_by | uuid | |

A connection is live when `revoked_at` is null and `last_used_at` is
within 90 days. The idle sweep sets `revoked_reason = idle`.

## assistant_connection_worlds

| Column | Type | Notes |
|---|---|---|
| connection_id | uuid FK, cascade | PK with world_id |
| world_id | uuid FK worlds, cascade | |
| perspective | text | `game_master` or `character` |
| actor_id | uuid null FK world_actors | required for `character` |

Validation at consent: `game_master` only where the person runs the world;
`character` only for an actor the person has claimed (or, for a person
who runs the world, a character they play); a world whose capabilities do
not let that perspective connect is not offered. Rows are deleted when
the matching connect capability is turned off, the character is
unclaimed, or the person leaves the world (FR-018, FR-027).

Whether a `character` row is a player's or a Game Master's is decided at
each call by whether the person runs the world, so a promotion or
demotion changes it at once.

## assistant_auth_codes

| Column | Type | Notes |
|---|---|---|
| code_hash | bytea PK | SHA-256 |
| connection_id | uuid FK | |
| expires_at | timestamptz | 60 s |
| used_at | timestamptz null | a second use revokes the connection |

## assistant_tokens

| Column | Type | Notes |
|---|---|---|
| token_hash | bytea PK | SHA-256 of 32 random bytes |
| connection_id | uuid FK, cascade | |
| kind | text | `access` (1 h) or `refresh` |
| expires_at | timestamptz | refresh tokens: none beyond the connection's idle limit |
| replaced_by | bytea null | rotation chain; reuse of a replaced refresh token revokes the connection |
| created_at | timestamptz | |

## assistant_calls

The audit (FR-022). Pruned after 90 days.

| Column | Type | Notes |
|---|---|---|
| id | bigserial PK | |
| connection_id | uuid FK, cascade | |
| tool | text | field name |
| outcome | text | `ok`, `refused`, `error`, `rate_limited` |
| duration_ms | int | |
| bytes_in, bytes_out | int | |
| at | timestamptz | index (connection_id, at desc) |

## content_ai_provenance

The tag (FR-009, FR-010). One row per piece of content an assistant ever
wrote.

| Column | Type | Notes |
|---|---|---|
| kind | text | `lore_entry`, `actor`, `item`, `ability`, `collection_entry`, `objective`, `objective_task` |
| content_id | uuid | PK with kind |
| world_id | uuid null | null for collection entries |
| client_name | text | the first assisting client |
| assisted_for | uuid null FK users, set null | null reads "a former member" |
| last_client_name | text | the latest assisting client |
| edited_by | uuid[] | people who edited it afterwards, in order, distinct |
| first_at, last_assisted_at, last_human_edit_at | timestamptz | |

Never deleted through the app (FR-010); deleted with its content by the
content's own delete path (a foreign key is impossible across kinds, so
each kind's delete calls `provenance::forget(kind, id)`; a test lists the
kinds and their delete paths).

## content_ai_writes

Append-only; the measure of storage written through assistants (FR-042).

| Column | Type | Notes |
|---|---|---|
| id | bigserial PK | |
| kind, content_id | text, uuid | |
| world_id | uuid null | |
| connection_id | uuid null FK, set null | |
| user_id | uuid | the account the write is attributed to |
| client_name | text | |
| tool | text | |
| bytes | int | size of the written text (the call's argument JSON) |
| world_event_id | bigint null | the code 45 event |
| at | timestamptz | index (user_id, at) |

`assistant_usage` is a view summing `bytes` and counting rows per user,
connection and calendar month (SC-010).

## Changes to existing tables

- `world_lore_revisions`: `via_assistant_write_id bigint null` FK
  `content_ai_writes` (FR-010 history).
- `world_events`: no column. New code `EVENT_CODE_ASSISTANT_WROTE = 45`
  in `world_events.rs`, payload `{ "kind", "contentId", "client" }`
  (well under the 8 KB NOTIFY limit; NOTIFY carries only the id anyway).

## world_assistant_capabilities

The world's assistant capabilities (FR-027, research R10). No row means
the defaults.

| Column | Type | Notes |
|---|---|---|
| world_id | uuid PK FK worlds, cascade | |
| players_connect | bool not null default false | players' assistants may connect |
| players_write | bool not null default false | they may write; checked as false while `players_connect` is false |
| game_masters_connect | bool not null default true | Game Masters' assistants may connect |
| gm_character_write | bool not null default false | a Game Master's assistant connected as their character may write that character |
| updated_by | uuid FK users | who last changed them (any Owner or Game Master) |
| updated_at | timestamptz | |

Each change also records a world event (the existing world settings event
code) so the change is in the world's record.

## assistant_import_links (US5)

| Column | Type | Notes |
|---|---|---|
| token_hash | bytea PK | |
| connection_id | uuid FK | |
| user_id | uuid | the only person it works for |
| world_id | uuid | preselected for switching the book on |
| expires_at | timestamptz | 30 minutes |
| used_at | timestamptz null | single use |
| compendium_id | uuid null | the book it led to, for attribution |

## State transitions

- **Consent request**: created → (granted | declined | expired). Granted
  creates a connection and an auth code.
- **Connection**: live → revoked (person, session end, password change,
  suspension, deletion, idle, reuse detected, operator switch off).
  Revoked is final; the person connects again.
- **Connection world**: present → deleted (connect capability off,
  unclaim, leave).
- **Provenance**: absent → assisted → (edited by people) ↔ assisted again;
  never back to absent while the content exists.
