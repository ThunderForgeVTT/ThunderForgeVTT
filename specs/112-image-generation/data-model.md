# Data Model: A Game Master Generates an Image

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

## `image_generation_jobs` (new)

One row per admitted generation. It is the job while it runs, the candidate's
record while it waits, and the image's provenance once accepted. Refused
requests write no row.

| Column | Type | Notes |
|---|---|---|
| `id` | `uuid` PK | Also ComfyUI's `client_id`. |
| `world_id` | `uuid` NOT NULL, FK `worlds` ON DELETE CASCADE | The target's world; scopes admin listing and cascade. |
| `target_kind` | `text` NOT NULL, CHECK in (`lore_entry`, `actor`, `world`, `scene`) | |
| `target_id` | `uuid` NOT NULL | No FK (four tables), as spec 111's tickets; re-checked at accept. |
| `target_role` | `text` NULL | Actor: `portrait`/`token`. World: `icon`/`header`/`background`/`map`. Lore: `cover`/`lead`/NULL. Scene: `background`. CHECK per kind. |
| `requested_by` | `uuid` NULL, FK `users` ON DELETE SET NULL | NULL once the account is gone. |
| `requested_by_name` | `text` NOT NULL | Display name at request time, kept for provenance after deletion or a world copy. |
| `connection_id` | `uuid` NULL | The assistant connection that asked, when one did. |
| `assistant_client` | `text` NULL | The client's own name, as spec 107 records it. |
| `prompt` | `text` NOT NULL, 1-2 000 chars | |
| `negative_prompt` | `text` NOT NULL DEFAULT '', ≤ 1 000 chars | |
| `shape` | `text` NOT NULL, CHECK in (`square`, `portrait`, `landscape`, `wide`) | |
| `width`, `height` | `integer` NOT NULL | From the shape (1024², 832×1216, 1216×832, 1344×768). |
| `seed_requested` | `bigint` NULL | |
| `seed_used` | `bigint` NULL | Set by the runner; NULL for adapters that do not report one. |
| `generator` | `text` NOT NULL | Adapter name: `comfyui` (later `openai`; `mem` in tests). |
| `model_label` | `text` NOT NULL | The operator's label at request time. |
| `workflow_fingerprint` | `text` NULL | SHA-256 hex of the workflow as loaded (ComfyUI). |
| `state` | `text` NOT NULL, CHECK (below) | |
| `reason_code` | `text` NULL | Stable code for a failed/timed-out/interrupted job. |
| `reason_message` | `text` NULL | Person-readable; never a stack or an address. |
| `remote_run_id` | `text` NULL | ComfyUI `prompt_id`, for cancel and interrupt. |
| `runner_process` | `uuid` NOT NULL | The admitting process's random id (diagnostics). |
| `heartbeat_at` | `timestamptz` NOT NULL | The runner touches it every 15 s; the sweep sets `running` rows older than 60 s to `interrupted` (a restart or a lost replica). |
| `counts_against_limit` | `boolean` NOT NULL DEFAULT true | False for generator-side failures, timeouts, interruptions. |
| `candidate_key` | `text` NULL | `generated/<id>`; NULL once accepted, discarded or expired. |
| `candidate_content_type`, `candidate_byte_size` | `text` NULL, `integer` NULL | |
| `candidate_expires_at` | `timestamptz` NULL | `finished_at + 24 h`. |
| `asset_kind` | `text` NULL, CHECK in (`lore_image`, `actor_image`, `world_image`, `canvas_image`) | Set on accept. |
| `asset_id` | `uuid` NULL | The image it became. UNIQUE (`asset_kind`, `asset_id`) WHERE `asset_id` IS NOT NULL. |
| `copied_from` | `uuid` NULL | Set on rows copied with a world (provenance travels). |
| `created_at`, `updated_at` | `timestamptz` NOT NULL | |
| `started_at`, `finished_at`, `accepted_at` | `timestamptz` NULL | |
| `created_by`, `updated_by` | `uuid` NULL | Constitution III provenance, as other tables. |

**Indexes**: (`requested_by`, `created_at`) for the per-person daily count;
(`created_at`) for the instance's daily count and the admin list;
partial (`state`) WHERE `state = 'running'` for in-flight counts and the
sweep; (`asset_kind`, `asset_id`) unique partial for the image's
`generation` field.

### States

```text
            ┌──────────── cancel ───────────► cancelled
            │
admit ─► running ─► finished ─► accepted
            │          ├── discard ──────────► discarded
            │          └── 24 h ─────────────► expired
            ├── generator error ─────────────► failed
            ├── deadline ────────────────────► timed_out
            └── process gone (restart) ──────► interrupted
```

`running` covers "queued at the generator" and "running": ComfyUI's own
queue position is shown as a progress detail, not a state. Terminal states
other than `accepted` hold no candidate. `counts_against_limit` is false for
`failed` (generator-side), `timed_out` and `interrupted`; `cancelled`,
`discarded` and `expired` count (the GPU did the work, or would have).

### Retention

- `accepted` rows live as long as their image (deleting the image or its
  target deletes the row through the target's delete path; world deletion
  cascades).
- Other terminal rows are purged 30 days after `finished_at` by the sweep.
- Account deletion: `requested_by` set NULL (FK), `requested_by_name` kept;
  the deletion flow also deletes that account's candidate objects and
  their rows.

### World copy

Copying a world (templates, collections) copies the accepted rows of the
images it copies, with the new `world_id`, `target_id`, `asset_id`, and
`copied_from`; `requested_by` NULL, `requested_by_name` kept.

## Settings (settings registry)

Features group:

| Key | Env | Kind | Default |
|---|---|---|---|
| `feature.image_generation` | `THUNDERFORGE_FEATURE_IMAGE_GENERATION` | Bool | `false` (`public: false`) |

New group "Image generation":

| Key | Env | Kind | Default |
|---|---|---|---|
| `imagegen.generator` | `THUNDERFORGE_IMAGEGEN_GENERATOR` | Enum `none`, `comfyui` | `none` |
| `imagegen.endpoint` | `THUNDERFORGE_IMAGEGEN_ENDPOINT` | Url (http or https) | unset |
| `imagegen.token` | `THUNDERFORGE_IMAGEGEN_TOKEN` | Text, `secret: true` | unset |
| `imagegen.workflow_path` | `THUNDERFORGE_IMAGEGEN_WORKFLOW` | Text (a path on the server) | the shipped `imagegen/flux1-schnell.api.json` |
| `imagegen.comfyui.output_node` | `THUNDERFORGE_IMAGEGEN_COMFYUI_OUTPUT_NODE` | Text | unset (the one `SaveImage`) |
| `imagegen.model_label` | `THUNDERFORGE_IMAGEGEN_MODEL_LABEL` | Text | `FLUX.1 [schnell]` |
| `imagegen.timeout_seconds` | `THUNDERFORGE_IMAGEGEN_TIMEOUT_SECONDS` | Int 10-900 | 180 |
| `imagegen.max_in_flight` | `THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT` | Int 1-32 | 1 |
| `imagegen.max_in_flight_per_user` | `THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER` | Int 1-8 | 1 |
| `imagegen.daily_per_user` | `THUNDERFORGE_IMAGEGEN_DAILY_PER_USER` | Int 0-10 000 | 40 |
| `imagegen.daily_per_instance` | `THUNDERFORGE_IMAGEGEN_DAILY_PER_INSTANCE` | Int 0-100 000 | 300 |
| `imagegen.refused_terms` | `THUNDERFORGE_IMAGEGEN_REFUSED_TERMS` | Prose (one per line) | empty |

`mem` is accepted for `imagegen.generator` only from the environment of a
test stack (plan, Slice); the settings UI never offers it.

A readiness `Capability` "Image generation" reports `off`, `unconfigured`,
`unreachable` (soft: never fails readiness) or `ready`, with the workflow
load error when there is one.

## Existing entities touched

- **Lore image, actor image, world image, canvas image** (GraphQL types):
  gain `generated: Boolean!` and `generation: ImageGeneration` (research R8).
  No column added to their tables.
- **MCP scopes** (`mcp/scopes.rs`): `images:generate`, "generate images for
  your worlds with this instance's generator (one at a time; you choose
  whether to use each)". Offered only to Game Master connections.
