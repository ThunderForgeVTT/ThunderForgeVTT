# Contract: The Image Worker

**Feature**: [../spec.md](../spec.md) | **Research**: [../research.md](../research.md) R2-R8

**Extended by**: [spec 116](../../116-generation-prompt-fields/contracts/worker-protocol.md): the hello's optional `negativePrompt`, the workflow's `_thunderforge` statement, and leave-out routing.

**Extended by**: [spec 129](../../129-consistent-pictures/contracts/worker-protocol.md): the hello's optional `references`, a claimed job's reference pictures and the route that serves them. It also changes the default image server and model.

## 1. Worker routes (server side)

All under `/api/local-ai/`, JSON, `Authorization: Bearer tfai_…` (a
worker key), mounted outside the signed-in layer and outside GraphQL. Any
other route refuses a worker key. Traces record the route template only.
While `feature.image_generation` is off every route answers `503
{code: "FEATURE_OFF"}` and the worker idles, retrying each minute.

Common refusals: `401 KEY_UNKNOWN` (unknown or revoked: the worker stops),
`429 TOO_MANY_CLAIMS` (a second concurrent claim from one key).

### `POST /hello`

```json
{ "version": "0.1.0", "capabilities": ["image_generation"],
  "modelLabel": "FLUX.1 [schnell] fp8",
  "workflowFingerprint": "sha256:…", "capacity": 1 }
```

`200 { "heartbeatSeconds": 3, "claimWaitSeconds": 25, "keyName": "desktop" }`.
Records the reported fields on the key and `last_seen_at`. Sent at start and
whenever the workflow changes. `capabilities` keeps the suite open to later
local capabilities; today the server knows only `image_generation` and
ignores names it does not know. A claim's job carries `"kind":
"image_generation"` for the same reason.

### `POST /claim`

Body `{}`. Waits up to 25 s. `204` when nothing arrived. Otherwise:

```json
{ "job": {
    "kind": "image_generation", "id": "…", "prompt": "…", "negativePrompt": "", "width": 832, "height": 1216,
    "seed": null, "deadline": "2026-12-17T20:03:00Z",
    "upload": { "url": "https://…/api/image-uploads/<ticket>", "expiresAt": "…" } } }
```

Moves one `waiting` job requested by the key's owner to `running`
(`FOR UPDATE SKIP LOCKED`) only while the key's running jobs are below its
capacity; records the key, its name, model label and fingerprint on the job;
issues the generation ticket. Holds no database connection while waiting.

### `POST /jobs/{id}/progress`

`{ "stage": "queued_locally" | "sampling" | "uploading", "percent": 40 }` →
`200 { "cancel": false }`. `cancel: true` when the requester cancelled, the
job ended, or the flag went off. Every 3 s while running. A job not held by
this key: `404 JOB_UNKNOWN`.

### `POST /jobs/{id}/fail`

`{ "code": "out_of_memory", "message": "CUDA out of memory" }` → `204`. `code`
from: `generator_unreachable`, `workflow_refused`, `out_of_memory`,
`bad_output`, `cancelled`, `timeout`, `other` (anything else is `other`).
`message` is cut to 200 characters and shown to the requester.

### `PUT /api/image-uploads/{ticket}` (spec 111's route, `generation` kind)

Raw bytes, `Content-Type: image/*`, header `X-Seed-Used: <u64>` (optional).
Validates and transcodes with the job target's rules, stores the candidate,
sets the job `finished`. `201 { "kind": "generation", "jobId": "…" }`.
Refusals as spec 111 (`404`, `410` used/expired, `413`, `415`, `422`), plus
`410 JOB_ENDED` when the job is no longer `running` (cancelled, timed out,
interrupted): nothing stored. A `413`/`415`/`422` also ends the job as
`failed` (`unusable_picture`).

## 2. The port (`crates/thunderforge-imagegen`)

```rust
pub struct GeneratorInfo { pub adapter: &'static str, pub model_label: String, pub workflow_fingerprint: Option<String> }
pub struct GenerateRequest { pub prompt: String, pub negative_prompt: String, pub width: u32, pub height: u32,
                             pub seed: Option<u64>, pub run_label: String, pub max_bytes: u64 }
pub struct GeneratedImage { pub bytes: bytes::Bytes, pub content_type: String, pub seed_used: Option<u64> }

#[non_exhaustive]
pub enum GenerateError { Unreachable, Busy, Refused(String), OutOfMemory, Timeout, Cancelled, BadOutput(String), Protocol(String) }
impl GenerateError { pub fn code(&self) -> &'static str; }   // maps to the fail route's codes

#[async_trait::async_trait]
pub trait ImageGenerator: Send + Sync {
    fn describe(&self) -> GeneratorInfo;
    async fn health(&self) -> Result<(), GenerateError>;
    async fn generate(&self, req: GenerateRequest, cancel: CancellationToken) -> Result<GeneratedImage, GenerateError>;
}
```

Rules (a conformance test runs against `mem` and the fake ComfyUI): returns
`Cancelled` promptly after `cancel`, having stopped only its own run; error
messages never carry an address, key or prompt; `bytes.len() <= max_bytes`,
enforced while streaming.

## 3. ComfyUI adapter

| Step | Request | Success | Failure |
|---|---|---|---|
| health | `GET /system_stats` (2 s) | 200 | `Unreachable` |
| submit | `POST /prompt {"prompt": <workflow>, "client_id": run_label}` | `prompt_id` | `node_errors` → `Refused`; connect → `Unreachable` |
| wait | `GET /history/{prompt_id}`, 1 s backing off to 3 s | output node `images[0]` | `status_str: "error"` → `Refused` (or `OutOfMemory` when the message says so) |
| fetch | `GET /view?filename=&subfolder=&type=output` | bytes | non-image / oversize → `BadOutput` |
| cancel, queued | `POST /queue {"delete": [prompt_id]}` | | ignored |
| cancel, running | `GET /queue`; only if running this `prompt_id`: `POST /interrupt` | | ignored |

### Workflow placeholders

Whole JSON string values, replaced by typed values in the parsed tree:
`"$prompt"` (required, string), `"$negative_prompt"` (string), `"$seed"`
(integer; random u32 if none), `"$width"`, `"$height"` (integers). Load-time
refusals: not JSON / not API format, no `$prompt`, zero or several
`SaveImage` nodes without `--output-node`. Fingerprint: SHA-256 of the file.

## 4. Worker CLI (`apps/thunderforge-local-ai`)

- `thunderforge-local-ai run`: the loop (configuration in data-model.md).
  Logs to stdout: connected, each job's id and outcome (never the prompt
  unless `--log-prompts`), retries once per failure streak.
- `thunderforge-local-ai check`: ComfyUI health, workflow load, a `hello`
  with the key; exit 0 or non-zero with the reason.

## 5. GPU-side packaging

- `compose.local-ai.yml`: `comfyui` (GPU via the NVIDIA device reservation,
  `127.0.0.1:8188:8188`, `./models` bind mount, healthcheck on
  `/system_stats`) and `worker` (`depends_on: comfyui: condition:
  service_healthy`). Both `restart: ${RESTART_POLICY:-no}`. No other port
  published.
- `apps/thunderforge-local-ai/models/<model>.lock`, one line per file:
  `<folder> <file name> <bytes> <sha256> <url>`.
- `scripts/local-ai-fetch-models.sh <model>`: prints the model's licence
  and URL, downloads with resume into `models/<folder>/`, verifies size and
  SHA-256, deletes and reports a mismatching file, exits non-zero unless
  every file verifies.
