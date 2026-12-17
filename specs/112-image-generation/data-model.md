# Data Model: Generating Images on Your Own GPU

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

## `local_ai_keys` (new)

| Column | Type | Notes |
|---|---|---|
| `id` | `uuid` PK | |
| `user_id` | `uuid` NOT NULL, FK `users` ON DELETE CASCADE | The owner; account deletion revokes by deleting. |
| `name` | `text` NOT NULL, 1-60 chars | "desktop". Unique per user among unrevoked keys. Shown in Profile → Local AI suite as a connected generator. |
| `token_hash` | `bytea` NOT NULL UNIQUE | SHA-256 of the 32 random bytes; the key (`tfai_…`) is shown once. |
| `reported_model_label` | `text` NULL | From the latest `hello`. |
| `reported_workflow_fingerprint` | `text` NULL | From the latest `hello`. |
| `reported_version` | `text` NULL | Worker version, for the profile list. |
| `reported_capabilities` | `text[]` NOT NULL DEFAULT '{}' | From `hello`; today only `image_generation` is acted on. |
| `capacity` | `smallint` NOT NULL DEFAULT 1 | From `hello`, capped at 4. |
| `last_seen_at` | `timestamptz` NULL | Every hello, claim and beat. "Connected" = within 45 s. |
| `revoked_at` | `timestamptz` NULL | |
| `created_at`, `updated_at` | `timestamptz` NOT NULL | |
| `created_by`, `updated_by` | `uuid` NULL | Constitution III. |

At most 5 unrevoked keys per user. Any signed-in person may hold keys; a
key's worker takes only its owner's jobs.

## `image_generation_jobs` (new)

One row per admitted request: the job while it runs, the candidate's record
while it waits, the image's provenance once accepted. Refusals write nothing.

| Column | Type | Notes |
|---|---|---|
| `id` | `uuid` PK | ComfyUI `client_id`; the generation ticket's `target_id`. |
| `world_id` | `uuid` NOT NULL, FK `worlds` ON DELETE CASCADE | |
| `target_kind` | `text` NOT NULL, CHECK (`lore_entry`, `actor`, `world`, `scene`) | |
| `target_id` | `uuid` NOT NULL | No FK (four tables), as spec 111's tickets; re-checked at accept. |
| `target_role` | `text` NULL | Actor `portrait`/`token`; world `icon`/`header`/`background`/`map`; lore `cover`/`lead`/NULL; scene `background`/NULL. CHECK per kind. |
| `requested_by` | `uuid` NULL, FK `users` ON DELETE SET NULL | |
| `requested_by_name` | `text` NOT NULL | Kept for provenance after deletion or copy. |
| `connection_id` | `uuid` NULL | Assistant connection, when one asked. |
| `assistant_client` | `text` NULL | |
| `prompt` | `text` NOT NULL, 1-2 000 | |
| `negative_prompt` | `text` NOT NULL DEFAULT '', ≤ 1 000 | |
| `shape` | `text` NOT NULL, CHECK (`square`, `portrait`, `landscape`, `wide`) | |
| `width`, `height` | `integer` NOT NULL | 1024², 832×1216, 1216×832, 1344×768. |
| `seed_requested` | `bigint` NULL | |
| `seed_used` | `bigint` NULL | Reported by the worker with the upload. |
| `local_ai_key_id` | `uuid` NULL, FK `local_ai_keys` ON DELETE SET NULL | Set at claim. |
| `worker_name` | `text` NULL | Key name at claim (provenance). |
| `model_label` | `text` NULL | Reported by the worker, copied at claim. |
| `workflow_fingerprint` | `text` NULL | Reported by the worker, copied at claim. |
| `state` | `text` NOT NULL, CHECK (below) | |
| `stage` | `text` NULL | Worker's latest progress stage (`queued_locally`, `sampling`, `uploading`), display only. |
| `cancel_requested` | `boolean` NOT NULL DEFAULT false | Returned to the worker's next beat. |
| `reason_code` | `text` NULL | Bounded: `generator_unreachable`, `workflow_refused`, `out_of_memory`, `bad_output`, `unusable_picture`, `timeout`, `worker_silent`, `not_claimed`, `cancelled`, `other`. |
| `reason_message` | `text` NULL | Short, person-readable; never an address. |
| `heartbeat_at` | `timestamptz` NULL | Claim and beats. |
| `deadline_at` | `timestamptz` NOT NULL | Admission + `imagegen.timeout_seconds` + 30 s claim allowance. |
| `counts_against_limit` | `boolean` NOT NULL DEFAULT true | False for worker failures, `interrupted`, `timed_out`. |
| `candidate_key` | `text` NULL | `generated/<id>`; NULL once accepted, discarded or expired. |
| `candidate_content_type`, `candidate_byte_size` | `text` NULL, `integer` NULL | |
| `candidate_expires_at` | `timestamptz` NULL | `finished_at + 24 h`. |
| `asset_kind` | `text` NULL, CHECK (`lore_image`, `actor_image`, `world_image`, `canvas_image`) | Set on accept. |
| `asset_id` | `uuid` NULL | UNIQUE (`asset_kind`, `asset_id`) WHERE NOT NULL. |
| `copied_from` | `uuid` NULL | Rows copied with a world. |
| `created_at`, `updated_at`, `claimed_at`, `finished_at`, `accepted_at` | `timestamptz` | |
| `created_by`, `updated_by` | `uuid` NULL | |

**Indexes**: (`requested_by`, `created_at`); (`created_at`); partial
(`requested_by`, `state`) WHERE `state IN ('waiting','running')` for
claims, in-flight counts and the sweep; (`local_ai_key_id`) WHERE `state =
'running'`; unique partial (`asset_kind`, `asset_id`).

### States

```text
admit ─► waiting ─claim─► running ─upload─► finished ─accept─► accepted
           │                 │                  ├─ discard ─► discarded
           │                 │                  └─ 24 h ────► expired
           │                 ├─ worker fail ───────────────► failed
           │                 ├─ deadline ──────────────────► timed_out
           │                 └─ silent 30 s / key revoked ─► interrupted
           ├─ not claimed in 30 s ─────────────────────────► interrupted
           └─ cancel (also from running) ──────────────────► cancelled
```

Only `finished` holds a candidate. `counts_against_limit` is false for
`failed`, `timed_out` and `interrupted`; true for `cancelled` (once
claimed), `discarded`, `expired`, `accepted`. A `waiting` job cancelled
before any claim does not count.

### Retention

`accepted` rows live as long as their image (target delete paths delete
them; world deletion cascades). Other terminal rows are purged 30 days after
`finished_at` (or `updated_at`). Account deletion: keys cascade, candidates
and their rows of that requester are deleted, accepted rows keep
`requested_by_name`.

## `image_upload_tickets` (spec 111; widened)

CHECK on `target_kind` gains `'generation'`; for it `target_id` is the job
id and `role` is NULL. Issued by `claim` (one per job), expiring at the
job's deadline + 60 s, `user_id` the requester, `connection_id` NULL,
`as_admin` false. The `PUT` dispatches to the candidate path (research R4).
The down migration deletes generation tickets before restoring the CHECK.

## Settings (registry)

Features group: `feature.image_generation` /
`THUNDERFORGE_FEATURE_IMAGE_GENERATION`, Bool, default `false`, `public:
false`.

Group "Image generation" (needs the new `Kind::Int { min, max }`):

| Key | Env | Kind | Default |
|---|---|---|---|
| `imagegen.timeout_seconds` | `THUNDERFORGE_IMAGEGEN_TIMEOUT_SECONDS` | Int 10-600 | 180 |
| `imagegen.max_in_flight_per_user` | `THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER` | Int 1-4 | 1 |
| `imagegen.daily_per_user` | `THUNDERFORGE_IMAGEGEN_DAILY_PER_USER` | Int 0-10 000 | 40 |
| `imagegen.daily_per_instance` | `THUNDERFORGE_IMAGEGEN_DAILY_PER_INSTANCE` | Int 0-100 000 | 300 |
| `imagegen.refused_terms` | `THUNDERFORGE_IMAGEGEN_REFUSED_TERMS` | Prose, one per line | empty |

No generator address or credential on the server: those belong to the
worker.

## Worker configuration (the GPU machine; not the server)

| Variable / flag | Default | Meaning |
|---|---|---|
| `THUNDERFORGE_URL` / `--server` | required | The instance's public URL. |
| `THUNDERFORGE_LOCAL_AI_KEY` (`_FILE`) / `--key` | required | The worker key. |
| `COMFYUI_URL` / `--comfyui` | `http://127.0.0.1:8188` (`http://comfyui:8188` in compose) | Local ComfyUI. |
| `IMAGEGEN_WORKFLOW` / `--workflow` | `workflows/flux1-schnell-fp8.api.json` | Workflow file. |
| `IMAGEGEN_MODEL_LABEL` / `--model-label` | `FLUX.1 [schnell] fp8` | Reported for provenance. |
| `IMAGEGEN_CAPACITY` | 1 | Jobs at once (server caps at 4). |
| `--generator` | `comfyui` | `mem` only in debug/test builds. |

## Existing entities touched

- Image GraphQL types (lore, actor, world, canvas): `generated`, `generation`.
- `mcp/scopes.rs`: `images:generate` ("generate pictures on your own image
  worker for things you may already change; you choose whether to use
  each"), offered to any connection; a character connection reaches only
  its own character's images.
