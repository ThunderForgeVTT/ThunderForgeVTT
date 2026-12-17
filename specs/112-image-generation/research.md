# Research: A Game Master Generates an Image

**Feature**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

Each section records a decision, why, and what was rejected.

## R1. Job, not a synchronous mutation

**Decision**: `generateImage` returns at once with a job; the job runs in the
server process that accepted it, and the client follows it (the web app by
subscription, an assistant by polling with a bounded wait).

**Why**: a generation takes seconds to a minute on a 3090 Ti and longer on a
busy or remote card. A mutation held open that long would outlive the
request timeouts AGENTS.md recommends (30 s in its `ServiceBuilder`
example), hold a connection and a request open per image, and an
assistant's tool call would time out in its client. A job also gives the
Game Master a place to see "still working" and to cancel.

The job runner is a `tokio::spawn`ed task per admitted job, and a
`background::spawn_periodic` sweep (as mail, feedback and lore sync use)
expires candidates and fails jobs orphaned by a restart.

**Rejected**: a synchronous mutation (timeouts above); a durable queue
(NATS/JetStream, or a `mail_outbox`-style table workers drain). AGENTS.md says drop under
overload rather than queue, and one GPU makes a queue a promise the instance
cannot keep. A job that is not admitted is refused, never parked.

## R2. Following a job: subscription for the app, bounded wait for assistants

**Decision**: `imageGenerationJobUpdated(jobId)` (subscription) for the web
app; `imageGenerationJob(id, waitSeconds)` (query) for everyone, where
`waitSeconds` (0-25) holds the answer until the job changes state or the wait
ends. Both are fed the same way: the process running the job publishes each
state change on an in-process `tokio::sync::watch` per job (instant for a
client on that replica), and the stream also re-reads the job row once a
second (so a client on another replica, or one that reconnects, catches up
within a second). A job lives a minute or two and only its requester
watches it, so a per-job one-second read is cheap.

**Why**: an MCP tool call cannot subscribe; a bounded wait turns "poll every
two seconds" into two or three calls per image. The jobs are not world
events: a candidate is the requester's alone until accepted (FR-010), and a
world event (`worldEventsCreated`) would fan it out to every member's socket
and land in the world's audit trail. When a candidate is accepted, the target's own upload path
records whatever world event an upload already records.

**Rejected**: a `world_events` event code for job progress (leaks candidates
to the table, bloats the audit trail); a second LISTEN channel on the wake
listener in `network/listener.rs`. That listener is a pure wake for world
event delivery and ignores payloads, so routing a second channel through it
would change it for every world event to save a one-second read on a
handful of jobs. AGENTS.md also forbids a second listener.

## R3. The port is one call with a deadline

**Decision**:

```rust
#[async_trait]
pub trait ImageGenerator: Send + Sync {
    /// What this generator is, for provenance: adapter name and the
    /// operator's label for the model/workflow ("FLUX.1 schnell").
    fn describe(&self) -> GeneratorInfo;
    /// Is the generator reachable now? Cheap; used before admitting a job
    /// and by the admin settings' status line.
    async fn health(&self) -> Result<(), GenerateError>;
    /// Run one generation to completion or failure. The adapter owns its
    /// protocol (queue + poll, or one blocking request); the caller owns the
    /// deadline and cancellation.
    async fn generate(
        &self,
        request: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError>;
}
```

`GenerateRequest { prompt, negative_prompt, width, height, seed }`,
`GeneratedImage { bytes, content_type, seed_used }`, and
`GenerateError::{Unreachable, Busy, Refused(reason), Timeout, Cancelled,
BadOutput, Protocol}`, each with a stable code. An in-memory adapter
(`MemGenerator`) returns a fixed PNG, can be told to be slow, unreachable,
busy or to fail, and is what tests and e2e stacks use.

The server holds the generator the way it holds mail: a seam on `AppState`
(as `mail::MailSeam`), empty in production so the adapter is built from the
resolved settings on use (and cached until a setting changes), and filled
with `MemGenerator` by tests. `Unconfigured` is an adapter too, whose
`health` names the missing settings, as `mail::MailTransport`'s
`availability()` does.

**Why**: ComfyUI is queue-then-poll; an OpenAI-compatible images endpoint is
one blocking request returning base64. A single `generate` hides that
difference from every caller, so adding an adapter touches the adapter and
the config switch only. The job runner owns time and cancellation in one
place.

**Rejected**: a submit/poll/fetch trait (forces the blocking adapters to fake
a queue, and makes restart recovery look possible when the in-memory
OpenAI-compatible call cannot be resumed anyway).

## R4. The ComfyUI adapter

**Decision**: the adapter speaks ComfyUI's HTTP API:

1. `GET /system_stats` for `health` (2-second timeout).
2. `POST /prompt` with `{ "prompt": <workflow>, "client_id": <job id> }`;
   the answer's `prompt_id` names the run. A non-empty `node_errors` is
   `Refused` with the node's message, which reaches the Game Master as "the
   generator refused the workflow" and the operator's log in full.
3. Poll `GET /history/{prompt_id}` every second (backing off to 3 s) until it
   holds the output node's `images`, or the deadline. (ComfyUI's `/ws`
   progress socket is a later refinement; polling keeps the adapter one
   `reqwest` client and survives proxies that do not pass WebSockets, which
   matters through a tunnel.)
4. `GET /view?filename=&subfolder=&type=output` for the bytes, capped at the
   instance's generated-image size limit while streaming.
5. On cancellation: `POST /queue {"delete": [prompt_id]}` if still queued,
   `POST /interrupt` if it is the one running (only when `GET /queue` shows
   that prompt running, so another user's run on a shared ComfyUI is never
   interrupted).

**The workflow**: the operator exports their workflow from ComfyUI in API
format and names it in settings. The server does not ship model weights or
pick a model. Placeholders are whole JSON string values, not substrings:
`"$prompt"`, `"$negative_prompt"`, `"$seed"`, `"$width"`, `"$height"`. The
adapter parses the workflow once at start (and on settings change), records
where each placeholder is, and on each request replaces those values with
typed JSON values (a string for the prompts, integers for the rest). Because
it replaces values in a parsed tree, a prompt can never break out into the
workflow's structure. A workflow without `$prompt`, or with more than one
`SaveImage`-class output, is refused at load with a message the admin settings
show. The output node is the one `SaveImage` (or the node named by the
optional `imagegen.comfyui.output_node` setting).

**Auth through a tunnel**: ComfyUI has no authentication of its own. The
adapter sends an optional `Authorization: Bearer` from the secret setting
`imagegen.token` (`THUNDERFORGE_IMAGEGEN_TOKEN`; a registry secret, encrypted
at rest and shown only as set or not set), meant for an authenticating proxy
or tunnel in front of ComfyUI.

**The HTTP client** follows `mcp/oauth/client_metadata.rs`: `reqwest` with
`redirect::Policy::none()`, a connect timeout of 3 s and per-request
timeouts, and body caps. Unlike that client it must allow `http://` and
private addresses, because the generator is the operator's own (a LAN or
tunnel address is the normal case); the address comes only from an
administrator's setting, never from a user. The quickstart says plainly that ComfyUI must
never be exposed to the internet bare: its API can run any installed node.

## R5. The OpenAI-compatible adapter (later, shaped now)

`POST {endpoint}/v1/images/generations` with `{ model, prompt, size: "WxH",
n: 1, response_format: "b64_json" }` and the bearer secret. `health` is
`GET {endpoint}/v1/models`. Negative prompt and seed are dropped when the
endpoint does not take them, and provenance records `seed: null`. This fits
LocalAI, a self-hosted vLLM-style images server, or a hosted provider an
operator chooses. It is not built in this feature; R3's trait is checked
against it so it can be added without touching callers.

## R6. Candidate, then accept

See spec Q1. The plan is written for the recommended answer (every
generation lands as a candidate; nothing changes on the target until the Game
Master accepts it). Accepting runs the target's own upload implementation
(`upload_lore_image_impl`, `upload_actor_image_impl`, the world image upload,
`upload_canvas_image_impl`, the same functions spec 111's tickets call) as
the person who accepts, so rights, the pause, size limits and transcoding are
exactly an upload's. A candidate's bytes live under a `generated/` key prefix
in the existing bucket until accepted or expired (24 h).

If the owner chooses "as an upload does" instead, the job's completion calls
the same implementation directly, `acceptGeneratedImage` disappears, and the
candidate storage and its sweep go away. Nothing else in the plan changes.

## R7. Limits and load shedding

**Decision**: four counters, all refusing at once (never queuing):

The settings registry has no integer kind today (`settings/registry.rs`:
Text, Email, Url, Port, Bool, Enum, Prose), which is why spec 107 kept its MCP
limits as constants. This feature adds `Kind::Int { min, max }` with a range
validator, a small change the next numeric setting would need anyway.
(Rejected: constants, which an operator with a faster card could not raise;
enum presets, which name numbers badly.)

| Limit | Setting | Default | Refusal |
|---|---|---|---|
| Jobs in flight, instance | `imagegen.max_in_flight` | 1 | `GENERATOR_BUSY` with `retryAfterSeconds` |
| Jobs in flight, per person | `imagegen.max_in_flight_per_user` | 1 | `ALREADY_GENERATING` |
| Generations per person per day | `imagegen.daily_per_user` | 40 | `DAILY_LIMIT` |
| Generations per instance per day | `imagegen.daily_per_instance` | 300 | `DAILY_LIMIT` |

In-flight is a process-local semaphore plus a count of `RUNNING` rows (so two
replicas cannot both admit the instance's last slot: admission is one
conditional `INSERT ... SELECT ... WHERE (SELECT count(*) ... ) < $max`).
Daily counts read the jobs table over the last 24 hours, counting jobs that
reached the generator (`RUNNING` or later), not refusals. A job that fails
because the generator failed does not count against the person.

Default of 1 in flight because the reference hardware is one consumer GPU
shared with its owner's other work.

## R8. Provenance lives on the job, linked from the asset

**Decision**: the jobs table is the provenance record. On accept it records
the asset kind and id, and each image type in GraphQL gains
`generation: ImageGeneration` (null for uploads), resolved by `(asset_kind,
asset_id)` from the jobs table. Fields: prompt, negative prompt, adapter,
model label, workflow fingerprint (SHA-256 of the workflow as loaded), seed,
size, who asked (and through which assistant connection, when one did), when.

**Why**: one table for all four targets, no column added to four image
tables, and the record already exists the moment the job is admitted.

**Not `aiAssisted`**: spec 107's `content_ai_provenance` is keyed by content
kind, and its `kind` check allows lore entries, actors, items, abilities,
collection entries and objectives, not images. Image generation is a
different fact (the instance made the picture) from "an assistant wrote
this text", and is recorded whether a person or an assistant asked. So the
accept tool carries no `@mcp(writes:)`: accepting a portrait through an
assistant does not tag the actor's text as AI-assisted. The job records the
assistant connection instead. The web shows the mark with the same
`@thunderforge/ui` tag family (a sibling of `AiAssistedTag`).

**Copying**: when a world is copied (template or collection copy), a
generated image's provenance travels with it as a copy of the job row's
provenance fields, `created_by` kept as the original requester's display
name, not an account link.

## R9. Default models for a self-hosted instance (input to spec Q2)

The model is configuration, not code: the operator's ComfyUI workflow file
names it, and the project ships a default workflow file the operator swaps.
Licences below were checked on each model's Hugging Face card on 2026-12-17;
an operator must still read the current licence before adopting one.
"Commercial" means an instance that charges, or one a company runs.

| Model | Licence (as on the card) | Commercial use | On one 24 GB card | Role |
|---|---|---|---|---|
| FLUX.1 [schnell] (Black Forest Labs, 12B) | `apache-2.0` | Yes | Yes at fp8 | **Shipped default.** 1-4 steps, fast, good prompt following; weaker on painterly styles. |
| Qwen-Image (Alibaba, 20B) | `apache-2.0` | Yes | Tight: fp8 or a quantised build | Higher-quality permissive option; strong prompt adherence and text in images (signs, labels). Slower. |
| HiDream-I1 (HiDream.ai, 17B) | Transformer MIT; VAE from FLUX.1 [schnell] (Apache 2.0); text encoders T5-v1.1-XXL (Apache 2.0) and Llama-3.1-8B-Instruct (Llama 3.1 Community License) | Yes, but the Llama encoder brings its licence's terms (acceptable-use policy, attribution, the large-service threshold) | Tight: quantised | Higher-quality permissive option, with a licence chain to read. |
| SDXL 1.0 base (Stability AI) | `openrail++` (CreativeML Open RAIL++-M) | Yes, with use-based restrictions the operator must pass on to users | Yes, easily | The light option; the largest ecosystem of fantasy-art fine-tunes and LoRAs, each under its **own** licence. |
| FLUX.1 [dev] / FLUX.2 [dev] | FLUX [dev] Non-Commercial License (FLUX.2's card points commercial users to separate terms) | No (weights) | Yes at fp8 | **Excluded as a default.** Listed so operators know why. |
| Stable Diffusion 3.5 Large / Medium | Stability AI Community License | Free only under USD 1M annual revenue; enterprise licence above | Yes | **Excluded as a default** (revenue-capped). |

**Recommendation** for the shipped default workflow: **FLUX.1 [schnell]**:
Apache 2.0 with no field-of-use limits or revenue threshold, fast on the
reference card. The operator guide documents Qwen-Image and HiDream-I1 as
higher-quality permissive swaps (noting HiDream's Llama encoder terms), SDXL
as the light option with the fine-tune caveat, and says why the [dev] models
and SD 3.5 are not defaults. The project ships a workflow file only, never
weights.

## R10. Moderation

Generation adds no new channel by which content leaves a world: a generated
image is an ordinary world asset once accepted, seen by exactly who sees the
target. The existing notice-and-takedown program (spec 015) and reports
(spec 052 / moderation slice) apply to it unchanged; its provenance helps an
administrator answer a report. The constitution's DMCA checkpoint is not
re-engaged, because nothing here publishes beyond a world.

Concretely: there is no in-app "report this image" today. A notice
(`submitTakedownNotice`) names a `ModerationEntityType`, and a generated
image is part of its target: a lore entry's images go with
`WorldLoreEntry`, an actor's with `WorldActor`, a scene's with `Scene`
(asset serving already checks takedowns). World images are covered only as
far as world-level moderation covers them today; this feature does not
widen that.

What generation does add is that the instance itself produced the image on a
user's instruction. So:

- The administrator can see generation activity (who, when, which world,
  outcome; the prompt on request) in the admin portal, and can switch the
  feature off instance-wide at once (the flag).
- An optional instance setting, `imagegen.refused_terms`, lists words or
  phrases a prompt may not contain (case-insensitive, whole words), refused
  with `PROMPT_REFUSED` before anything reaches the generator. Empty by
  default: the operator's moderation stance is theirs.
- The workflow's own safety (a safety-checker node, a negative prompt baked
  into the workflow) is the operator's choice and documented as such.

## R11. Telemetry

Spans: `image_generation.admit`, `image_generation.run` (child spans from the
adapter: `comfyui.submit`, `comfyui.poll`, `comfyui.fetch`), `image_generation.accept`.
Attributes: `adapter`, `outcome`, `target_kind`, `size_preset`. Never the
prompt, the endpoint's host, a seed, or any id (Principle VII).

Metrics (all bounded labels: `adapter` in {comfyui, openai, mem}, `outcome`
in the job's terminal states, `reason` in the refusal codes):

- `thunderforge.image_generation.jobs` (counter; `adapter`, `outcome`)
- `thunderforge.image_generation.refusals` (counter; `reason`)
- `thunderforge.image_generation.duration` (histogram, seconds; `adapter`, `outcome`)
- `thunderforge.image_generation.in_flight` (gauge)

Adding these to `crates/thunderforge-telemetry-policy` `INSTRUMENTS` is a
Principle VII change: reviewed as one, Appendix A of spec 086 updated, and
the telemetry gateway shipped before the server release that emits them
(R27 shipping order).

## R12. Shared crates

`mbround18-shared` (latest tag v0.2.0) has no image-generation crate.
`mbr-flags` exists upstream, but this repo's flags are its own settings
registry and nothing here depends on `mbr-flags`; this feature keeps the
repo's mechanism (preserving conventions). Blob storage stays on the server's
`storage/rustfs.rs`; transcoding on `storage/transcode.rs`.

The port, the ComfyUI adapter, the OpenAI-compatible adapter and the
in-memory adapter are not ThunderForge-specific: any mbround18 service that
wants images would need the same thing. Per the owner's contribute-back rule
this belongs upstream as a proposed `mbr-imagegen` crate (core trait + `mem`,
`comfyui`, `openai` features). The plan builds it in-repo as
`crates/thunderforge-imagegen` with no ThunderForge types in it, marked
`// TODO(shared): imagegen`, and sends the proposal upstream when
implementation starts, so the crate can move without touching callers.
