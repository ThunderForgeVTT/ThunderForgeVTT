# Data Model: D&D Beyond Character Import (spec 118)

One migration pair, `<version>_dndbeyond_import.{up,down}.sql`, under
`crates/thunderforge-server/migrations/`.

## dndbeyond_connections (FR-001 to FR-005)

| Column | Type | Notes |
|---|---|---|
| user_id | uuid PK | `REFERENCES users(id) ON DELETE CASCADE` |
| username | varchar(64) NOT NULL | checked: `^[A-Za-z0-9_.-]{1,64}$` |
| created_at, updated_at | timestamptz NOT NULL DEFAULT now() | |

One row per account. Deleted with the account (cascade) and by "Remove".
Removing the row also deletes the account's `dndbeyond_session` credential
(FR-120), in the same transaction.

## user_credentials (FR-110 to FR-124)

| Column | Type | Notes |
|---|---|---|
| id | uuid PK DEFAULT gen_random_uuid() | |
| user_id | uuid NOT NULL | `REFERENCES users(id) ON DELETE CASCADE` |
| kind | varchar(32) NOT NULL | `dndbeyond_session` only, for now; CHECK |
| value_sealed | text NOT NULL | `v2.<nonce>.<ct>`, AES-256-GCM under the DEK |
| dek_wrapped | text NOT NULL | `k1.<nonce>.<ct>`, the DEK under the KEK |
| last4 | varchar(4) NOT NULL | the value's last ≤4 characters |
| created_at | timestamptz NOT NULL DEFAULT now() | |
| last_used_at | timestamptz NULL | |
| refused_at | timestamptz NULL | set on a 401/403 with the session (FR-123), cleared on save |
| UNIQUE (user_id, kind) | | |

`ENABLE` + `FORCE ROW LEVEL SECURITY`; policy `user_credentials_own`
`USING (user_id = current_setting('app.current_user_id', true)::uuid)
WITH CHECK (same)`. Role `thunderforge_credentials` (NOLOGIN, no bypass)
created only where the migrating role may (research R7), granted
`SELECT, INSERT, UPDATE, DELETE` on this table only. AAD for both seals:
`user:<user_id>|kind:<kind>`.

## dndbeyond_import_jobs (FR-040 to FR-046)

| Column | Type | Notes |
|---|---|---|
| id | uuid PK | `Uuid::now_v7()` |
| user_id | uuid NOT NULL | who started it; `REFERENCES users ON DELETE CASCADE` |
| world_id | uuid NOT NULL | `REFERENCES worlds ON DELETE CASCADE` |
| actor_id | uuid NULL | `REFERENCES world_actors ON DELETE CASCADE`; NULL until created for "as a new actor" |
| new_actor_label | varchar(200) NULL | set when importing as a new actor |
| character_id | bigint NOT NULL | the D&D Beyond id |
| sheet_owner | varchar(64) NOT NULL | the username the URL uses (a direct sheet link may name another); never sent to telemetry or the import record |
| assistant_connection_id | uuid NULL | `REFERENCES assistant_connections ON DELETE SET NULL` |
| assistant_client | varchar(120) NULL | |
| state | varchar(24) NOT NULL | see States |
| reason_code, reason_message | varchar(48), text NULL | on failed |
| file_key | text NULL | RustFS `dndbeyond-pending/<job>.pdf` while waiting |
| file_sha256 | char(64) NULL | |
| reading | jsonb NULL | the server's reading, kept for re-previews with corrections |
| plan_hash | char(64) NULL | of the last review shown |
| apply_input | jsonb NULL | corrections, overwritePlayState, clearDescription, planHash, given on accept |
| import_id | uuid NULL | `REFERENCES actor_imports ON DELETE SET NULL`, once done |
| used_session | boolean NOT NULL DEFAULT false | whether the fetch sent the saved session |
| claimed_at, heartbeat_at | timestamptz NULL | worker claim |
| created_at, updated_at, state_at, review_expires_at, finished_at | timestamptz | |

Index `(state, created_at)` for the claim; `(user_id, state)` for limits.

### States

```
queued ──claim──▶ downloading ──▶ parsing ──▶ ready_for_review ──accept──▶ importing ──▶ done
   │                 │               │              │                        │
   ├──cancel─────────┴───────────────┴──────────────┴──▶ cancelled           └──▶ failed
   ├──────────────── failed (bad answer, too big, timeout, not a sheet, session expired)
   └── ready_for_review past review_expires_at ──▶ expired
```

- Each move is one conditional `UPDATE ... WHERE state = <from>`.
- The worker claims with `SELECT id FROM dndbeyond_import_jobs WHERE state IN
  ('queued', 'importing') AND claimed_at IS NULL ORDER BY created_at FOR
  UPDATE SKIP LOCKED LIMIT 1`, then sets `claimed_at`. `accept` sets
  `importing` and clears `claimed_at`.
- Sweep: `downloading`/`parsing`/`importing` with no heartbeat for 120 s →
  `failed` (`worker_silent`); `ready_for_review` past expiry → `expired`
  (file deleted); terminal rows after 30 days → deleted.
- Terminal: `done`, `failed`, `cancelled`, `expired`. Their `file_key` is
  deleted, except `done`, whose file became the import version's kept file.
- Limits: 3 open jobs per user; 10 jobs created per user per rolling hour
  (FR-018). Instance concurrency: 2 working jobs per process.

## world_actors (FR-100 to FR-106)

`dndbeyond_link varchar(80) NULL`, CHECK `~ '^https://www\.dndbeyond\.com/characters/[0-9]{1,12}$'`.
Set by an applied link import (FR-101) and by `setActorDndBeyondLink`.

## actor_imports (spec 048, extended)

| Column | Type | Notes |
|---|---|---|
| source | varchar(16) NOT NULL DEFAULT 'file' | `file` or `dndbeyond` |
| dndbeyond_character_id | bigint NULL | for `dndbeyond` |
| assistant_connection_id | uuid NULL | `ON DELETE SET NULL`; AI-assisted record |

`before_snapshot` gains `description` (`{"text": <string or null>}`); its
absence on older rows means "leave the description alone" on rollback.

## assistant_import_links (spec 107, extended)

`kind varchar(8) NOT NULL DEFAULT 'book'` (`book`, `sheet`), `actor_id uuid
NULL REFERENCES world_actors ON DELETE CASCADE`. CHECK: `sheet` ⇒ actor_id
NOT NULL.

## 5e system data

`trait_data.appearance` (string) declared in `packs/systems/dnd5e/system.json`
and mapped from `persona.appearance` (G2).
