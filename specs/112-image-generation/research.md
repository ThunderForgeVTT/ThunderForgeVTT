# Research: Generating Images on Your Own GPU

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

Revised 2026-12-17 after the owner's answers: generation runs on the
person's own GPU through a worker shipped in this repository, and the server
never calls a generator. Any signed-in person may connect their own worker,
which makes only their own requests ("a diy approach no one runs on my
machine"), for targets they may already write. The worker sends no telemetry
of its own. Each section records a decision, why, and what was rejected.

## R1. Where generation runs: a worker on the person's own machine

**Decision**: **ThunderForge's local AI suite**, a bundle anyone may run:
its worker program (`apps/thunderforge-local-ai`) runs on the
person's machine beside a packaged ComfyUI, connects **out** to the
ThunderForge server over HTTPS, takes jobs, drives the local ComfyUI, and
sends each picture back through a one-time upload ticket. The server keeps
the jobs, limits, provenance, accept flow, flag, MCP tools and web UI.

**Why**: the server's cluster has no GPU; the owner's workstation has a 24 GB
card behind a home connection. An outbound connection needs no tunnel, no
open port, no DNS and no certificate on the workstation, and it works the
same for anyone behind NAT. The server stays free of a generator
dependency, so an instance with no workers is exactly today's instance.

**Rejected**:
- *Server calls ComfyUI through a tunnel* (the previous design): an inbound
  path to a desktop that must stay up, be authenticated by a proxy, and be
  re-plumbed per person; ComfyUI's API can run any installed node, so
  exposing it is a liability.
- *Generation in the cluster*: no GPU there.
- *A browser-side generator (WebGPU)*: models of this size do not fit a tab.

## R2. Worker authentication: a worker key, not an assistant connection

**Decision**: a **worker key** the person creates in their profile
(section "Local AI suite"): 32 random bytes shown once as `tfai_<base64url>`,
stored as SHA-256 (as spec 110's tickets), with a name, created/last-used
times, the model label the worker last reported, and revoked-at. The worker
sends it as `Authorization: Bearer`. It authorizes only the worker routes
(R3) and only for jobs its owner requested. There is no shared or
administrator worker (owner's decision): nobody's description ever reaches
another person's machine, and each person's GPU carries only their own
load.

**Why**: a worker is a machine acting for one person on one narrow surface.
A key is what a headless daemon on a desktop can hold (a file or an
environment variable), is revoked in one click, and is invisible to every
other route because those routes do not accept it.

**Rejected**: an OAuth connection with a dedicated scope (spec 107's
machinery). Its consent page, refresh tokens and MCP surface are built for a
person's assistant calling tools; a worker calls no tools, and adding an
`images:work` scope would put a worker permission on the assistant consent
page. A device-code flow could replace key copying later without changing
the routes.

## R3. The worker protocol: long-poll over plain HTTP routes

**Decision**: JSON routes under `/api/local-ai/`, authenticated by the
worker key, mounted beside spec 111's ticket route and outside the
signed-in layer:

| Route | Purpose |
|---|---|
| `POST /api/local-ai/hello` | Report version, model label, workflow fingerprint, capacity (1). Returns heartbeat interval. Marks the key "connected". |
| `POST /api/local-ai/claim` | Long-poll up to 25 s. Returns `204` or one job with its candidate upload ticket. Each call is also a presence beat. |
| `POST /api/local-ai/jobs/{id}/progress` | Beat while running (every 3 s): stage, optional percent; answer says `cancel: true` when the requester cancelled or the job ended. |
| `POST /api/local-ai/jobs/{id}/fail` | Bounded failure code and a short message. |
| `PUT /api/image-uploads/{ticket}` | Spec 111's route: the picture, stored as the job's candidate (R4). |

A waiting claim returns as soon as its key has a job: at once through an
in-process `tokio::sync::Notify` per key when admission happened on the same
replica, and otherwise at the claim's next look at the jobs table, which it
makes once a second while it waits (one indexed read per connected worker
per second). So a job reaches its worker within a second (FR-006).
Presence is "a claim or beat from this key in the last 45 s".

**Why**: long-poll needs only outbound HTTPS, passes every proxy and Cloudflare
in front of vtt-dev, and is trivial to reason about under restarts. Plain
routes keep the worker key away from the GraphQL schema, whose context and
MCP surface are built around a person; the precedent is spec 110/111's
`PUT` ticket route.

**Rejected**: a GraphQL subscription (needs a WebSocket client in the worker
and a person-shaped auth context for a machine); GraphQL mutations over HTTP
with a worker identity (every resolver's context would have to learn a third
kind of caller, and the generated MCP surface would have to exclude it
forever); NATS/JetStream (a new dependency for one queue of length ~1).

## R4. Returning the picture: a spec 111 ticket of a new kind

**Decision**: spec 111's `image_upload_tickets` gains `target_kind =
'generation'` (the CHECK widened), `target_id` = the job id. A claim issues
one such ticket for the job, its expiry the job's deadline plus a minute,
bound to the job's requester (`user_id`) as every ticket is. `PUT
/api/image-uploads/{ticket}` for a generation ticket runs **the target
kind's own validation and transcoding without storing to the target**:
`transcode_to_renditions_within` with the target's limit for lore, actor and
world; the canvas path's decode and size checks for scenes. It writes the
result under `generated/<job id>` in RustFS, sets the job `finished`, and
answers `201 { kind: "generation", jobId }`. A job not `running`, or held by
another key, makes the upload `410` (nothing stored).

**Why**: the owner asked to build on spec 111's tickets, and they already
give one-time, hashed, short-lived, size-capped upload with the right
refusals (`413`, `415`, `422`). Validating at upload with the target's rules
means a candidate the requester sees is one that will accept cleanly.

**Rejected**: the worker uploading straight to the target's ticket kind
(would attach before the requester accepted, against Q1's answer); bytes
inside a JSON route (base64 bloat, no streaming cap).

**Dependency**: spec 111 must land first (it is finished on
`111-assistant-image-assets`).

## R5. Following a job: subscription for the app, bounded wait for assistants

**Decision**: `imageGenerationJobUpdated(jobId)` (subscription) for the web
app; `imageGenerationJob(id, waitSeconds)` (query, 0-25) for everyone. Both
read a per-job in-process `watch` channel when the change happened on this
replica, and re-read the job row once a second otherwise.

**Why**: tools cannot subscribe; a bounded wait makes the assistant's loop
two or three calls. The jobs are not world events: a candidate is its
requester's alone until accepted, and a world event would fan it out to
every member and into the audit trail. Accepting records whatever world
event the target's upload already records.

**Rejected**: a `world_events` code for job progress; a second LISTEN channel
on the wake listener in `network/listener.rs` (a pure wake for world-event
delivery that ignores payloads; AGENTS.md forbids a second listener).

## R6. The port stays: it now lives in the worker

**Decision**: `crates/thunderforge-imagegen` keeps the agnostic port:

```rust
#[async_trait]
pub trait ImageGenerator: Send + Sync {
    fn describe(&self) -> GeneratorInfo;              // model label, workflow fingerprint
    async fn health(&self) -> Result<(), GenerateError>;
    async fn generate(&self, req: GenerateRequest, cancel: CancellationToken)
        -> Result<GeneratedImage, GenerateError>;
}
```

with adapters `comfyui` (default), `mem` (fixed PNG; slow, failing and
unreachable switches) and later `openai` (an OpenAI-compatible images
endpoint, for someone who prefers LocalAI or similar). Beside it, the
crate holds the **worker loop** (`worker::run(server, key, generator)`):
hello, claim, run with beats and cancellation, upload or fail. The binary
`apps/thunderforge-local-ai` only parses configuration and calls it.

**Why**: agnostic core plus adapters, per the owner's architecture rule. The
worker loop over `mem` is also the server's test worker: server tests start
an in-process worker against the test router, so the e2e stack needs no GPU.

## R7. The ComfyUI adapter

Speaks ComfyUI's HTTP API on the same machine (`http://127.0.0.1:8188` by
default, or `http://comfyui:8188` inside the compose project):

1. `GET /system_stats` for health (2 s).
2. `POST /prompt {prompt: <workflow>, client_id: <job id>}` → `prompt_id`;
   `node_errors` → `Refused`.
3. Poll `GET /history/{prompt_id}` every second (backing off to 3 s) until
   the output node has `images`; `status_str == "error"` → `Refused`.
4. `GET /view?filename=&subfolder=&type=output`, capped while streaming.
5. Cancel: `POST /queue {"delete": [prompt_id]}` if queued; `POST /interrupt`
   only if `GET /queue` shows that prompt running, so the person's own
   other work in the same ComfyUI is never interrupted.

**Workflow placeholders** are whole JSON string values replaced by typed
values in the parsed tree (`"$prompt"` required; `"$negative_prompt"`,
`"$seed"`, `"$width"`, `"$height"`), so a description can never alter the
workflow's structure. Load-time refusals: not API format, no `$prompt`, zero
or several `SaveImage` nodes without an explicit output node. Fingerprint:
SHA-256 of the file.

## R8. What ships in the local AI suite

- **`compose.local-ai.yml`** (repository root, beside the other compose
  files), a project of its own run on the GPU machine:
  - `comfyui`: built from `apps/thunderforge-local-ai/comfyui/Dockerfile`, a
    multi-stage build pinned to a ComfyUI release tag on an NVIDIA CUDA
    runtime base, no custom nodes. GPU through `deploy.resources.reservations
    .devices: [{driver: nvidia, count: all, capabilities: [gpu]}]` (the NVIDIA
    container toolkit). Port published on `127.0.0.1:8188` only, for the
    person's own browser; models from a bind-mounted `models/`
    directory. `restart: ${RESTART_POLICY:-no}`.
  - `worker`: built from `apps/thunderforge-local-ai/Dockerfile` (cargo-chef
    planner → cook → builder → slim runtime), reaching ComfyUI at
    `http://comfyui:8188`, key from `.env` (`THUNDERFORGE_LOCAL_AI_KEY`) or a
    file. `restart: ${RESTART_POLICY:-no}`; `depends_on` ComfyUI healthy.
- **`apps/thunderforge-local-ai/workflows/flux1-schnell-fp8.api.json`**: the
  default workflow (checkpoint loader for the all-in-one fp8 file, 4 steps,
  `euler`/`simple`, CFG 1.0, `$` placeholders).
- **`apps/thunderforge-local-ai/models/*.lock`**: per model, each file's
  publisher URL, byte size, SHA-256 and target folder.
- **`scripts/local-ai-fetch-models.sh <model>`**: downloads the files in a
  lock to `models/` with resume (`curl -C -`), verifies each SHA-256, refuses
  to finish on a mismatch, and prints the licence and its URL before the
  download starts. Bash, curl and `sha256sum` only. SHA-256 values are
  recorded at implementation time from the publisher's files.
- The worker binary can also run natively (`cargo run -p
  thunderforge-imagegen -- run`) against a ComfyUI the person already
  has.
- `thunderforge-local-ai check` verifies ComfyUI, the workflow and the key
  and exits non-zero with the reason (FR-008).

## R9. Models (owner: FLUX.1 [schnell] fp8 pinned; Qwen-Image fp8 the swap)

Licences as on each card on Hugging Face, 2026-12-17. The default lock
points at Comfy-Org's repackaging, whose card also lists Apache 2.0.

| Model | Files (ComfyUI) | Licence | 24 GB | Role |
|---|---|---|---|---|
| FLUX.1 [schnell] fp8 | `Comfy-Org/flux1-schnell` → `flux1-schnell-fp8.safetensors` (17.2 GB, checkpoint with encoders and VAE) | Apache 2.0 | Yes | **Pinned default.** 1-4 steps; seconds per 1024² image on a 3090 Ti. |
| Qwen-Image fp8 | `Comfy-Org/Qwen-Image_ComfyUI` → `qwen_image_fp8_e4m3fn.safetensors` (20.4 GB) + its fp8 Qwen2.5-VL text encoder + VAE | Apache 2.0 | Tight (ComfyUI offloads the encoder) | **Documented swap** for quality, prompt adherence and lettering; slower. Second lock + workflow file. |
| HiDream-I1 | — | MIT transformer; Llama 3.1 encoder under its own licence | Quantised only | Mentioned, not shipped. |
| SDXL 1.0 + fine-tunes | — | CreativeML Open RAIL++-M; fine-tunes vary | Yes | Mentioned: each fine-tune's licence governs. |
| FLUX.1 / FLUX.2 [dev] | — | FLUX Non-Commercial License | — | Not a default: non-commercial. |
| SD 3.5 | — | Stability Community License (free under USD 1M revenue) | — | Not a default: revenue-capped. |

Weights are never committed or redistributed by the project (FR-023); the
script fetches them from the publisher's repository.

**Gated download** (owner, 2026-12-17): FLUX.1 [schnell] is gated on Hugging
Face; downloading it needs a login that has accepted its terms at
huggingface.co/black-forest-labs/FLUX.1-schnell. The fetch script takes a
token from `HF_TOKEN` or the one `hf auth login` saved, sends it only to
huggingface.co (in a curl config on stdin, not on the command line), and
when it is missing or refused (401/403) prints one line saying where to
accept the terms and how to log in. It never falls back to a third-party
mirror. A model's lock marks this with a `# gated: <url>` line.

**System memory** (owner's machine, 31 GB RAM): the bf16 FLUX.1 transformer
and the T5 encoder do not fit in RAM together. What works is encoding the
prompt first, freeing the text encoders, then loading the transformer
quantised to 8 bits, which is what ComfyUI does with the fp8 checkpoint: a
further reason the default is the fp8 checkpoint rather than bf16 weights.
The guide states the RAM need beside the 24 GB of video memory.

## R10. Admission, limits and load shedding

Order, all before anything is stored: flag; target authorized by exactly
the target's own upload check (so a player may generate their own
character's art where the world allows it, and nothing they could not
upload) and not paused; prompt
rules and refused terms; **a worker that may take it is connected** (else
`NO_GENERATOR_CONNECTED`); limits; insert as `waiting`; wake the key's
claim.

| Limit | Where set | Default | Refusal |
|---|---|---|---|
| Jobs in flight per worker key | the worker's `hello` (capacity), capped by the server at 4 | 1 | `GENERATOR_BUSY` + `retryAfterSeconds` |
| Jobs in flight per person | setting `imagegen.max_in_flight_per_user` | 1 | `ALREADY_GENERATING` + `retryAfterSeconds` |
| Per person per day | `imagegen.daily_per_user` | 40 | `DAILY_LIMIT` |
| Per instance per day | `imagegen.daily_per_instance` | 300 | `DAILY_LIMIT` |
| Job timeout | `imagegen.timeout_seconds` (10-600) | 180 | job `timed_out` |

"In flight" is `waiting` + `running`. Admission is one conditional `INSERT
... SELECT ... WHERE` over those counts, so two replicas cannot both take
the last slot. Nothing is ever queued past capacity: `waiting` exists only
for the moment between admission and the worker's claim (30 s at most,
then `interrupted`). Daily counts include only jobs that reached a worker
and did not end by worker failure, interruption or timeout.

The settings registry has no integer kind today (`settings/registry.rs`);
this feature adds `Kind::Int { min, max }` with a range validator.
(Rejected: constants, as spec 107 kept; an operator could not change them.)

Worker routes: the long-poll holds one request per connected key; keys per
person are capped at 5, and the claim route refuses a second concurrent
claim from the same key (`409`), so a misbehaving worker cannot pile up
held requests.

## R11. Provenance

The job row is the record (FR-018). On accept it records `asset_kind` /
`asset_id`; each image type gains `generated: Boolean!` (everyone who sees
the image, Q3 = A) and `generation: ImageGeneration` (null unless the reader
may edit the target, or is an administrator answering a notice). Model label
and workflow fingerprint are what the worker reported at `hello` for the job
it took, stored on the job when claimed; the guide says plainly that the
server records what the worker reports.

Not `aiAssisted`: spec 107's `content_ai_provenance` covers written content
kinds, not images, and generation is recorded whether a person or an
assistant asked. The accept tool carries no `@mcp(writes:)`.

World copy: accepted rows of copied images are copied with the new ids and
`copied_from`, requester kept by name.

## R12. Moderation

Nothing is published beyond a world, so the constitution's DMCA checkpoint
is not re-engaged. There is no in-app "report this image" today; a notice
(`submitTakedownNotice`) names a `ModerationEntityType`, and a generated
image is part of its target (`WorldLoreEntry`, `WorldActor`, `Scene`;
world images as far as world-level moderation covers them today). The admin
portal lists generations and lets an administrator read a record when
answering a notice. `imagegen.refused_terms` (empty by default) refuses
descriptions before any worker sees them. A workflow's own safety nodes are
the worker owner's choice on their own machine.

## R13. Telemetry

Server: spans `image_generation.admit`, `.claim`, `.upload`, `.accept`
(attributes `outcome`, `target_kind`, `shape`; never the description, seed,
key or ids). Metrics (bounded labels):

- `thunderforge.image_generation.jobs` (counter; `outcome`, `reason` from the
  bounded worker failure codes)
- `thunderforge.image_generation.refusals` (counter; `reason`)
- `thunderforge.image_generation.duration` (histogram, s; `outcome`)
- `thunderforge.image_generation.in_flight` (gauge)
- `thunderforge.image_generation.workers_connected` (gauge)

Adding these to `crates/thunderforge-telemetry-policy` `INSTRUMENTS` is a
Principle VII change, reviewed as one, with Appendix A of spec 086 updated
and the gateway shipped first (R27).

Worker (owner's decision): sends nothing of its own. It reports a job's failure as a
code from a fixed list (`generator_unreachable`, `workflow_refused`,
`out_of_memory`, `bad_output`, `cancelled`, `timeout`, `other`) through the
fail route, which the server counts. It logs locally to stdout. The ADR
records the reasoning: the worker is not a service the project or an
operator runs, and what the project needs from it already arrives through
the server. Principle VII says every build ships with telemetry on, and an
ADR cannot waive a constitutional MUST, so the worker ships only after a
constitution amendment the owner approves (tasks T004).

## R14. Shared crates (contribute back)

`mbround18-shared` (latest tag v0.2.0) has no image-generation crate, and
this repo does not use `mbr-flags` (its flags are its own settings
registry). `thunderforge-imagegen`'s port, ComfyUI and `mem` adapters and the
workflow placeholder loader are generic; the worker loop and protocol are
ThunderForge's. Per the owner's rule, the generic half is proposed upstream
as `mbr-imagegen` when implementation starts (message to a running
`mbround18-crates` session, or a proposal in that repo's `specs/inbox/`),
and kept in-repo meanwhile behind a module boundary marked
`// TODO(shared): imagegen`. Not blocking.
