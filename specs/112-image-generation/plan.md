# Implementation Plan: Generating Images on Your Own GPU

**Branch**: `112-image-generation` | **Date**: 2026-12-17 (revised) | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/112-image-generation/spec.md`

**Note**: Revised after the owner's answers, all recorded in the spec's
Clarifications: candidate then accept; players see a mark, not the record;
generation runs locally on the person's own GPU, built into the repository,
FLUX.1 [schnell] fp8 pinned; any signed-in person may connect their own
worker, which makes only their requests, for targets they may already
write; the worker sends no telemetry of its own (a narrow Principle VII
exception recorded in ADR-123). No question is open.

## Summary

The server never runs or calls a generator. Anyone who wants to generate
runs an **image worker** from this repository on their own machine, beside a packaged
**ComfyUI** with the pinned **FLUX.1 [schnell] fp8** model. The worker
authenticates with a **worker key** made in the app, connects **out** to the
server, long-polls for its owner's jobs, drives the local ComfyUI through
the **image-generation port**, and returns each picture through a **spec 111
upload ticket** of a new `generation` kind, which validates and transcodes it
with the target's rules and stores it as a **candidate**. Whoever asked (or
their assistant through the MCP) accepts it, which runs the target's own
upload implementation. With no worker connected, a request is refused at
once. Jobs, limits, provenance, the flag, MCP tools and web UI are the
server's. See [research.md](research.md) R1-R14.

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) for the server, the new library crate and the worker binary; TypeScript 5 / React 19 web

**Primary Dependencies**: server: Axum, async-graphql, sqlx (PostgreSQL), `storage/rustfs.rs`, `storage/transcode.rs`, the settings registry (spec 040), spec 111's `image_upload_tickets`, the `@mcp` surface (spec 107). Worker: `reqwest` 0.13 (rustls), `tokio`, `tokio-util` (`CancellationToken`), `clap`, `serde_json`, `sha2`. ComfyUI (pinned release, in a container on the GPU machine). Web: React, `@thunderforge/ui`

**Storage**: PostgreSQL: new `image_generation_jobs` and `local_ai_keys`; `image_upload_tickets` CHECK widened with `generation`. RustFS: candidates under `generated/` until accepted or expired. GPU machine: model files in a bind-mounted `models/` directory (never in the repository)

**Testing**: `cargo test -p thunderforge-imagegen` (workflow placeholders; ComfyUI adapter against a fake ComfyUI router; the worker loop against a fake server); `cargo test -p thunderforge-server image_generation` (admission, presence, limits, rights per target, claim/beat/fail/upload routes, key isolation, accept per target, cancel, interruption sweep, provenance and players' view, MCP executor flow) with an in-process worker over the `mem` adapter; Vitest for the hook; Playwright slice `image-generation` with a `mem` worker started by the e2e stack

**Target Platform**: server: Linux container in k3s (no GPU). Worker and ComfyUI: each person's own machine with an NVIDIA GPU (reference: RTX 3090 Ti, 24 GB), Linux + NVIDIA container toolkit or Windows + WSL 2

**Project Type**: Web application (Rust server + React web) plus a desktop-side worker (Rust binary + compose project)

**Performance Goals**: refusal with no worker connected in under 1 s (SC-004); a job reaches its worker within 1 s of admission; cancellation reaches the worker within 5 s; state changes reach the requester within 1 s; generation itself is the GPU's (seconds for FLUX.1 [schnell] at 1024² on a 3090 Ti)

**Constraints**: drop, don't queue (AGENTS.md); outbound-only from the GPU machine; ComfyUI bound to the machine (127.0.0.1 / compose network); worker key reaches nothing but the worker routes; no prompt, seed, key or id in the project's telemetry; no second pool connection held while holding one (spec 109), and no pool connection held across a long-poll wait; compose `restart: ${RESTART_POLICY:-no}`; model weights never committed

**Scale/Scope**: workers per instance: one per person who has a GPU and chooses to; one job in flight per worker by default; ~8 GraphQL operations + 1 subscription; 5 worker HTTP routes (4 new + spec 111's PUT); 4 image pickers gain Generate; 1 profile section (Local AI suite); 1 admin panel; 2 migrations; 1 library crate; 1 binary; 1 compose file; 2 Dockerfiles; 1 script

## Constitution Check

| Principle | How this plan holds it |
|---|---|
| I. ECS owns simulation, React owns chrome | No canvas state: dialogs, marks and settings are React chrome. An accepted scene background reaches the engine through the level update it already reads. |
| II. Plugin-modular engine | No engine change. |
| III. Ownership and authorization at the data boundary | Every target kind: exactly the target's own upload check, nothing looser and nothing extra (`authorize_lore_image_upload`: Editor on the entry; `require_actor_imagery`: includes a player's own character and the world's withholding of player art; `require_gm_unpaused` for world images; `require_world_member` + `refuse_scene_if_paused_pg` for scene images, as `uploadCanvasImage`; setting a scene background additionally the Game Master, as `setSceneBackground`). A player generates only what they could upload. Requests reach only the requester's own worker. Accept re-runs the target's upload implementation as the accepter. Worker keys authorize only the worker routes, only for jobs their owner requested; tests prove a key reaches nothing else. New tables carry `created_by`/`updated_by`. |
| IV. Specs and ADRs first | This spec and plan; **ADR-123 "Image generation on your own GPU through an outbound worker"**, which also records the worker's telemetry exception, (the next free number on main; check against the spec 109 and 111 branches) lands with the first code change. |
| V. Verify before claiming done | `cargo clippy` for the server, `thunderforge-imagegen` and the worker binary; `node scripts/check-graphql-contract.mjs`; sqlx prepare + offline check; `tsc`; `docker compose -f compose.local-ai.yml config`; the slice. A manual GPU run on the owner's machine before the flag is switched on for vtt-dev. |
| VI. Every feature is proven by its own slice | New slice **`image-generation`** (`pnpm e2e:image-generation`, prefix `image-generation-`). Neighbours and seams: `actor-art.spec.ts` (accepted portrait is the actor's), `lore-book.spec.ts` (accepted cover is the entry's), `scene-levels.spec.ts` (accepted background is the level's), `instance-feature-flags.spec.ts` (flag hides and refuses), `play-pause.spec.ts` (pause refuses generate and accept), `assistants-write.spec.ts` (an assistant's generate-accept-attach), `assistants-connect.spec.ts` (the profile's settings gain Local AI suite beside Assistants). No standalone half: every story needs the server. The schema is cross-cutting (`slices.json`), so the batch-end full suite runs once before landing. |
| VII. Telemetry | **Complies under constitution 1.7.0** (amended 2026-12-17, tasks T004): Principle VII now covers what the project or an operator runs, and excludes software a person runs on their own machine. Server: five instruments with bounded labels (R13), a Principle VII review in the same change, gateway first. **Worker: sends nothing of its own** (owner's decision), a narrow exception to "every build ships with telemetry on", justified in Complexity Tracking and recorded in ADR-123. Tests and e2e run with `TELEMETRY=false` and the `mem` adapter. |
| DMCA / moderation guardrail | Not re-engaged: nothing is published beyond a world (R12). |

**Gate**: passes for the server and web. The worker's no-telemetry decision
(the owner's) conflicts with Principle VII as written; it needs the
amendment in tasks T004, approved by the owner, before the worker ships.
ADR-123 records the reasoning.

**Re-check after design**: unchanged. The worker routes are outside the
GraphQL schema and the MCP surface by construction; the data model adds two
tables and widens one CHECK.

## Project Structure

### Documentation (this feature)

```text
specs/112-image-generation/
├── spec.md
├── plan.md                    # this file
├── research.md                # R1-R14
├── data-model.md              # jobs, worker keys, ticket kind, settings, states
├── quickstart.md              # without a GPU; on the owner's workstation; validation
├── contracts/
│   ├── graphql.md             # person/assistant/admin operations, refusal codes, MCP flow
│   └── worker-protocol.md     # worker routes, the port, the ComfyUI adapter, workflow placeholders
├── checklists/requirements.md
└── tasks.md                   # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
crates/thunderforge-imagegen/                 # NEW library (generic half: TODO(shared): imagegen)
└── src/
    ├── lib.rs                                # ImageGenerator, GenerateRequest, GeneratedImage, GenerateError, GeneratorInfo
    ├── workflow.rs                           # API-format workflow: $placeholders, typed substitution, fingerprint
    ├── comfyui.rs                            # /system_stats, /prompt, /history, /view, /queue, /interrupt
    ├── mem.rs                                # fixed PNG; slow / failing / unreachable switches
    ├── protocol.rs                           # worker route request/response types (shared with the server)
    └── worker.rs                             # hello → claim → run with beats/cancel → upload or fail

apps/thunderforge-local-ai/                   # NEW thin binary: `run`, `check` (the local AI suite's worker)
├── src/main.rs                               # clap config → worker::run
├── Dockerfile                                # cargo-chef planner → cook → builder → slim runtime
├── comfyui/Dockerfile                        # pinned ComfyUI release on a CUDA runtime base, multi-stage
├── workflows/flux1-schnell-fp8.api.json      # pinned default (FR-024)
├── workflows/qwen-image-fp8.api.json         # documented swap
└── models/{flux1-schnell-fp8,qwen-image-fp8}.lock   # URL, size, SHA-256, folder per file
compose.local-ai.yml                          # comfyui (GPU, 127.0.0.1:8188) + worker; restart: ${RESTART_POLICY:-no}
scripts/local-ai-fetch-models.sh              # resumable download + SHA-256 check + licence notice

crates/thunderforge-server/
├── migrations/2026121710000200_image_generation.{up,down}.sql   # jobs, worker keys, ticket kind CHECK
└── src/
    ├── image_generation/
    │   ├── mod.rs                            # module wiring, presence (Notify per key)
    │   ├── targets.rs                        # per-kind authorize (exactly the target's upload check + pause), default shape, size limit per kind
    │   ├── admission.rs                      # flag, prompt rules, refused terms, presence, limits (one conditional INSERT)
    │   ├── worker_keys.rs                    # create (shown once), hash, list, revoke; bearer extractor for worker routes
    │   ├── worker_routes.rs                  # /api/local-ai/{hello,claim,jobs/{id}/progress,jobs/{id}/fail}
    │   ├── candidate.rs                      # generation ticket upload: target's validation/transcode → generated/<id>
    │   ├── accept.rs                         # target's *_impl as the accepter; record asset; delete candidate
    │   ├── sweep.rs                          # spawn_periodic: unclaimed/silent → interrupted, deadlines → timed_out, expire candidates, purge
    │   ├── provenance.rs                     # `generated` / `generation` fields; admin read
    │   ├── graphql.rs                        # mutations, queries, subscription, admin list, worker key operations
    │   └── tests.rs                          # with an in-process mem worker
    ├── image_upload_tickets.rs               # (spec 111) + `generation` kind dispatching to candidate.rs
    ├── settings/registry.rs                  # Kind::Int { min, max }
    ├── settings/registry/declarations.rs     # feature.image_generation + "Image generation" group
    ├── settings/features.rs                  # FEATURES entry
    ├── mcp/scopes.rs                         # images:generate (any connection; character connections for their character)
    ├── graphql/ (image types)                # `generated`, `generation` on lore, actor, world and canvas image types
    ├── play_pause_surface_gated.rs           # GATED: generateImage, acceptGeneratedImage
    └── telemetry/instruments.rs              # five instruments
crates/thunderforge-telemetry-policy/src/lists.rs   # INSTRUMENTS (Principle VII review)
apps/thunderforge/src/main.rs                 # mount worker routes outside the signed-in layer
apps/thunderforge/schema.graphql              # regenerated

apps/web/src/
├── api/imageGeneration.ts                    # documents + fetchers (only place the client is touched)
├── api/featureFlags.ts                       # FEATURE_IMAGE_GENERATION
├── hooks/useImageGeneration.ts               # status, start, follow (subscription), cancel, accept, discard
├── hooks/useLocalAiKeys.ts               # list, create, revoke; refetch()
├── components/images/GenerateImageButton.tsx # "Generate" beside "Upload"; disabled with a reason when no worker
├── components/images/GenerateImageDialog.tsx # description, leave-out, shape, seed → working → candidate → Use / Try again / Discard
├── pages/user/LocalAiSuiteSettingsPage.tsx # profile "Local AI suite": connect a generator (key once), connected/offline, model, revoke
├── pages/world/lore/LoreImageryEditor.tsx    # + Generate (cover, lead)
├── pages/world/actor/ActorImageryPanel.tsx   # + Generate (portrait, token)
├── pages/world/settings/WorldLookCard.tsx    # + Generate (icon, header, background, map)
├── components/world/LevelTabs/LevelTabs.tsx  # + Generate (background)
└── pages/admin/components/ImageGenerationPanel.tsx + adminSections.ts   # generations, connected workers
packages/ui/src/generated-image-mark.tsx      # sibling of ai-assisted-tag; record popover for editors

apps/web/e2e/image-generation-*.spec.ts       # one per story
scripts/e2e/slices.json, package.json         # slice + e2e:image-generation(:integration)
docs/adrs/20261217-123-image_generation_local_worker.md
docs/guides/local-ai-suite.md                 # users: what the suite is, GPU requirements, setup in a few commands, connecting it to your profile, privacy, models and licences
docs/guides/ai-assistants.md                  # the tool flow
docs/guides/running-your-own-instance.md      # the flag and limits
.env.example                                  # THUNDERFORGE_FEATURE_IMAGE_GENERATION, THUNDERFORGE_IMAGEGEN_*
```

**Structure Decision**: the port, adapters, protocol types and worker loop in
one library crate in `crates/`; the worker's entry point in `apps/` as a
thin binary (the owner's apps/crates rule); the server composes jobs,
tickets, permissions and GraphQL in one module; the GPU-side packaging
(compose, Dockerfiles, workflows, locks, script) beside the worker app.

**Slice**: `scripts/e2e/slices.json` gains `image-generation` (prefix
`image-generation-`, the neighbours above with their seams, `paths` covering
`specs/112-image-generation/**`, `crates/thunderforge-imagegen/**`,
`apps/thunderforge-local-ai/**`,
`crates/thunderforge-server/src/image_generation/**`,
`apps/web/src/{api/imageGeneration.ts,hooks/useImageGeneration.ts,hooks/useLocalAiKeys.ts,components/images/**,pages/user/LocalAiSuiteSettingsPage.tsx}`).
The e2e stack starts a `mem` worker (the worker binary with
`--generator mem`, a debug/test-only adapter choice) with a key the fixture
creates through GraphQL; the GPU path is proved by hand (quickstart).

## Design

### Admission (`generateImage`)

1. Flag on, else `FEATURE_OFF`.
2. Target authorized by exactly its upload check, not paused: `FORBIDDEN`,
   `WORLD_PLAY_PAUSED`. Assistant calls also need `images:generate`; a
   character connection only for its own character.
3. Prompt rules, refused terms: `PROMPT_INVALID`, `PROMPT_REFUSED`.
4. A connected key owned by the requester: else
   `NO_GENERATOR_CONNECTED`.
5. Limits and insert as `waiting` in one statement: `GENERATOR_BUSY`,
   `ALREADY_GENERATING` (each with `retryAfterSeconds`), `DAILY_LIMIT`.
6. Notify the key's waiting claim; return the job.

### The worker's loop

`hello` (model label, workflow fingerprint, capacity, version) → `claim`
(long-poll 25 s; on `204` claim again) → on a job: `generate` with the job's
values under a `CancellationToken`, beating `progress` every 3 s and
cancelling when the answer says so → `PUT` the picture to the job's ticket,
or `fail` with a bounded code → claim again. On `401` (key revoked) it stops
and says so. On network errors it backs off (1 s doubling to 30 s) and says
once that it is retrying.

### The server's side of a job

`claim` atomically moves one `waiting` job of the key's owner to `running`
(`FOR UPDATE SKIP LOCKED`), records the key, model label and fingerprint,
issues the generation ticket and returns it. No pool connection is held
while a claim waits. `progress` updates `heartbeat_at` and returns `cancel`.
The ticket upload validates/transcodes per target kind, stores the
candidate, sets `finished` (24 h expiry). The sweep (every 5 s) ends
`waiting` > 30 s and `running` with `heartbeat_at` > 30 s as `interrupted`,
`running` past the deadline as `timed_out`, expires candidates, and purges
old rows. Each transition publishes on the job's watch channel.

### Accept

Requester only, `finished`, unexpired: run the target's implementation as
the accepter (`upload_lore_image_impl` then the imagery setter when the role
is `cover`/`lead`; `upload_actor_image_impl`; the world image upload;
`upload_canvas_image_impl` then spec 111's `setSceneBackground` path when
the role is `background`, refused for a scene in play). Record the asset,
delete the candidate object, set `accepted`.

### Players' view (Q3 = A)

`generated: Boolean!` on every image type for whoever sees the image;
`generation` only for those who may edit the target (and administrators).
The web shows `GeneratedImageMark` where `generated`, the record popover
only where `generation` is present.

### MCP flow (in the tool descriptions)

`generateImage` → `imageGenerationJob(id, waitSeconds: 25)` until terminal →
`acceptGeneratedImage` → if `attached` is false: `setLoreEntryImagery` or
`setSceneBackground`. On `GENERATOR_BUSY`/`ALREADY_GENERATING`, wait
`retryAfterSeconds`; on `NO_GENERATOR_CONNECTED` (whose message says how to
connect one: run the local AI suite, connect it under Profile → Local AI
suite), tell the person their
image worker is not running.

### Web UI

"Generate" sits beside "Upload" in the four pickers, shown when the flag is
on and the person may upload to that slot (so a player sees it on their own
character's portrait where the world allows player art); when no worker of theirs is
connected it is disabled with "Connect your local AI suite" and a link to the
setup guide. The dialog: description, "leave out" (collapsed), shape
(defaulted by the slot), seed (collapsed); then elapsed time and stage
(waiting for your worker / generating); then the candidate with Use this,
Try again, Discard. The profile gains a **Local AI suite** section: what it
is and a link to the guide, **Connect a generator** (key shown once with the
commands to paste), each connected generator with connected/offline, last
seen and reported model, and revoke. The admin portal gains "Image generation": recent
generations and connected workers.

### Rollout for the owner

1. Spec 111 lands; then this feature lands with the flag off.
2. On the workstation: `scripts/local-ai-fetch-models.sh flux1-schnell-fp8`,
   connect a generator under Profile → Local AI suite on vtt-dev, put it and the instance URL
   in `.env`, `docker compose -f compose.local-ai.yml up -d --build`.
3. Switch the flag on from the admin settings; generate the five deities.

### Upstream (contribute back)

The generic half of `thunderforge-imagegen` (port, ComfyUI and `mem`
adapters, workflow loader) is proposed upstream as `mbr-imagegen` as the
first implementation task, kept in-repo meanwhile behind a module boundary
marked `// TODO(shared): imagegen` (R14). Not blocking.

## Complexity Tracking

| Addition / exception | Why needed | Simpler alternative rejected because |
|---|---|---|
| A worker binary and GPU-side compose project in this repo | The owner's server has no GPU; the owner asked for local generation built into the repo | Server-side calls through a tunnel need an inbound path to a desktop and expose ComfyUI's API |
| Worker routes outside GraphQL | A machine credential must not enter the person-shaped GraphQL context or the generated MCP surface | GraphQL with a third caller kind would touch every resolver's context and need a permanent MCP exclusion |
| `Kind::Int` in the settings registry | Limits and timeout settable without a deploy | Constants cannot be changed by an operator |
| Worker sends no telemetry (owner's decision; constitution 1.7.0, T004) | A program on a person's desktop phoning home on its own is hard to justify, and the server already counts every outcome and failure code | Full Principle VII in the worker adds a gateway service and a disclosure for data the project already has |
