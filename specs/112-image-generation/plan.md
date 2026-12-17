# Implementation Plan: A Game Master Generates an Image

**Branch**: `112-image-generation` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/112-image-generation/spec.md`

**Note**: Written for the recommended answers to the spec's three open
questions (Q1 candidate-then-accept, Q2 FLUX.1 [schnell] default workflow,
Q3 players see a mark, not the record). Where another answer changes the
plan, research.md says how much.

## Summary

A Game Master, or their assistant through the MCP, asks the instance to
generate one picture for one target (a lore entry, an actor's portrait or
token art, a world image role, a scene's background). The server admits or
refuses at once (flag, rights, pause, limits, generator reachable), starts
a job in-process, and the job calls an **image-generation port** whose first
adapter speaks **ComfyUI**'s HTTP API with an operator-supplied workflow.
The finished picture is checked and transcoded like an upload and held as a
**candidate** only its requester sees. Accepting it runs the target's own
upload implementation, so it becomes an ordinary image of the target, and
the job row stays as its **provenance**. The web app follows a job by
subscription; an assistant reads it with a bounded wait. Everything sits
behind a runtime flag that defaults off, configured in the instance settings
registry. See [research.md](research.md) for each decision.

## Technical Context

**Language/Version**: Rust 1.100 (edition 2024) server and new library crate; TypeScript 5 / React 19 web

**Primary Dependencies**: Axum, async-graphql, sqlx (PostgreSQL), `reqwest` 0.13 (already a server dependency), `tokio-util` `CancellationToken`, the server's `storage/rustfs.rs` and `storage/transcode.rs`, the settings registry (spec 040), the MCP surface from `@mcp` directives (spec 107); React, `@thunderforge/ui`

**Storage**: PostgreSQL: one new table, `image_generation_jobs` ([data-model.md](data-model.md)); RustFS: candidates under a `generated/` key prefix until accepted or expired, then the target's usual keys

**Testing**: `cargo test -p thunderforge-imagegen` (adapter against a fake ComfyUI built on an in-process Axum router: queue, history, view, refusals, slow, dead); `cargo test -p thunderforge-server image_generation` with `MemGenerator` (admission, limits, pause, rights per target, accept per target, cancel, interrupt, sweep, provenance, players' view, MCP executor flow); Vitest for the hook; Playwright slice `image-generation` with the in-memory generator

**Target Platform**: Linux server container (k3s, thunderforge-dev via Flux); generator on a separate GPU host (owner's workstation via a tunnel until a GPU node exists)

**Project Type**: Web application (Rust server + React web)

**Performance Goals**: admission answers in under 1 s with a reachable generator and within 5 s with an unreachable one (SC-003); job state reaches the requester's dialog within 1 s of changing; generation time is the GPU's (FLUX.1 [schnell] at 1024 px: seconds on a 3090 Ti)

**Constraints**: drop, don't queue (AGENTS.md); no prompt, seed, address or id in the project's telemetry (Principle VII); no second pool connection held while holding one (spec 109); ComfyUI never exposed bare; generator credential is a write-only secret setting

**Scale/Scope**: one generator per instance; default 1 job in flight on the instance; ~6 GraphQL operations plus one subscription; 4 image pickers gain a Generate choice; 1 migration; 1 new crate

## Constitution Check

| Principle | How this plan holds it |
|---|---|
| I. ECS owns simulation, React owns chrome | No canvas state: the dialog and marks are React chrome. A scene background set by accepting reaches the engine through the level update it already reads. |
| II. Plugin-modular engine | No engine change. |
| III. Ownership and authorization at the data boundary | Generation re-uses each target's own check (`authorize_lore_image_upload`, `require_actor_imagery`, `require_gm_unpaused`, `is_dm_of_scene_pg` + `refuse_scene_if_paused_pg`) **plus** a Game Master check for every kind (FR-001: players never generate, even where `uploadCanvasImage` admits any member). Accept re-runs the target's upload implementation as the accepter. Jobs carry `created_by`/`updated_by`. Tests per target kind. |
| IV. Specs and ADRs before divergent implementation | This spec and plan; **ADR-123 "Image generation through a port, ComfyUI first"** lands with the first code change (new subsystem, new outbound dependency, new crate). |
| V. Verify before claiming done | `cargo clippy` on the server and the new crate, `node scripts/check-graphql-contract.mjs`, sqlx prepare + offline check, `tsc`, the slice. |
| VI. Every feature is proven by its own slice | New slice **`image-generation`** (`pnpm e2e:image-generation`), own prefix `image-generation-`. Neighbours and seams: `actor-art.spec.ts` (an accepted portrait is the actor's portrait), `lore-book.spec.ts` (an accepted cover is the entry's cover), `scene-levels.spec.ts` (an accepted background is the level's), `instance-feature-flags.spec.ts` (the flag hides and refuses), `instance-settings.spec.ts` (generator settings and status), `play-pause.spec.ts` (pause refuses generate and accept), `assistants-write.spec.ts` (an assistant's generate-accept-attach). No standalone half: every story needs the server; the dialog's states are proved in a `packages/ui` layout case for the mark only. Touches `apps/thunderforge/schema.graphql`, which `slices.json` lists as cross-cutting: the batch-end full suite runs once before landing, as for every schema change. |
| VII. Telemetry is on, anonymous, the operator's to redirect | Four new instruments with bounded labels (research R11). Adding them to `crates/thunderforge-telemetry-policy` `INSTRUMENTS` (and the browser list if any browser event is added; none is planned) is a Principle VII change: reviewed as one, spec 086 Appendix A updated, gateway shipped first. Spans carry no prompt, seed, endpoint host or id. Tests run with `TELEMETRY=false` and the in-memory generator. |
| DMCA / moderation guardrail | Not re-engaged: nothing is published beyond a world (research R10). Generated images fall under existing takedowns of their target. |

**Gate**: passes. One item to watch rather than a violation: the instrument
additions need their own Principle VII review in the same change.

**Re-check after design**: unchanged. The data model adds one table with
provenance columns; the contracts add no route outside GraphQL (candidates
are served through an authenticated asset route like other images).

## Project Structure

### Documentation (this feature)

```text
specs/112-image-generation/
├── spec.md
├── plan.md              # this file
├── research.md          # R1-R12: job model, port, ComfyUI, limits, provenance, models, moderation, telemetry, upstream
├── data-model.md        # image_generation_jobs, settings, state machine
├── quickstart.md        # running it locally and on vtt-dev; validation scenarios
├── contracts/
│   ├── graphql.md       # operations, types, refusal codes, @mcp scopes, tool flow
│   └── generator-port.md# the trait, the ComfyUI adapter's protocol and workflow placeholders
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
crates/thunderforge-imagegen/            # NEW library: no ThunderForge types; TODO(shared): imagegen
├── Cargo.toml                           # features: comfyui (default), mem; openai later
└── src/
    ├── lib.rs                           # ImageGenerator trait, GenerateRequest, GeneratedImage, GenerateError, GeneratorInfo
    ├── workflow.rs                      # parse API-format workflow, locate $placeholders, substitute typed values, fingerprint
    ├── comfyui.rs                       # /system_stats, /prompt, /history, /view, /queue, /interrupt
    ├── mem.rs                           # MemGenerator: fixed PNG, slow/unreachable/busy/fail switches
    └── unconfigured.rs                  # names what is missing

crates/thunderforge-server/
├── migrations/2026121710000100_image_generation_jobs.{up,down}.sql
└── src/
    ├── image_generation/
    │   ├── mod.rs                       # GeneratorSeam on AppState (as mail::MailSeam), built from settings
    │   ├── settings.rs                  # resolve generator settings, load workflow, health for admin
    │   ├── targets.rs                   # per-kind authorize (GM + target's own check + pause), default shape
    │   ├── admission.rs                 # flag, prompt rules, refused terms, limits (one conditional INSERT)
    │   ├── runner.rs                    # spawned job: deadline, cancel, validate + transcode, store candidate, watch channel
    │   ├── accept.rs                    # run the target's *_impl as the accepter; record asset; delete candidate
    │   ├── sweep.rs                     # spawn_periodic: expire candidates, fail orphaned RUNNING rows, purge old rows
    │   ├── provenance.rs                # ImageGeneration loader by (asset_kind, asset_id); players' view (mark only)
    │   ├── graphql.rs                   # mutations, queries, subscription, admin list
    │   └── tests.rs
    ├── settings/registry.rs             # Kind::Int { min, max } + Validator::IntRange
    ├── settings/registry/declarations.rs# feature.image_generation + "Image generation" group
    ├── settings/features.rs             # FEATURES entry (public: false)
    ├── mcp/scopes.rs                    # images:generate
    ├── graphql/types_lore.rs, mutations_actor_images.rs, mutations_world_images.rs, types_scene.rs (or canvas asset type)
    │                                    # `generation` / `generated` fields on each image type
    ├── play_pause_surface_gated.rs      # GATED: generateImage, acceptGeneratedImage
    ├── telemetry/instruments.rs         # four instruments
    └── state.rs                         # the seam
crates/thunderforge-telemetry-policy/src/lists.rs   # INSTRUMENTS entries (Principle VII review)

apps/thunderforge/
├── imagegen/flux1-schnell.api.json      # shipped default workflow (Q2), copied into the image
├── schema.graphql                       # regenerated
└── Dockerfile                           # copy imagegen/ into the runtime stage

apps/web/src/
├── api/imageGeneration.ts               # documents and fetchers (the only place the client is touched)
├── api/featureFlags.ts                  # FEATURE_IMAGE_GENERATION
├── hooks/useImageGeneration.ts          # start, follow (subscription), cancel, accept, discard; refetch()
├── components/images/GenerateImageDialog.tsx   # prompt, leave-out, shape, seed; working; candidate; Use / Try again / Discard
├── components/images/GenerateImageButton.tsx   # "Generate" beside "Upload"; hidden when the flag or status says no
├── pages/world/lore/LoreImageryEditor.tsx       # + Generate (cover, lead)
├── pages/world/actor/ActorImageryPanel.tsx      # + Generate (portrait, token)
├── pages/world/settings/WorldLookCard.tsx       # + Generate (icon, header, background, map)
├── components/world/LevelTabs/LevelTabs.tsx     # + Generate (background)
└── pages/admin/components/ImageGenerationPanel.tsx + adminSections.ts   # recent generations, generator status
packages/ui/src/generated-image-mark.tsx          # sibling of ai-assisted-tag; provenance popover for editors

apps/web/e2e/image-generation-*.spec.ts   # one per story
scripts/e2e/slices.json                   # "image-generation" slice
package.json                              # e2e:image-generation, e2e:image-generation:integration
docs/adrs/20261217-123-image_generation_port_comfyui_first.md
docs/guides/image-generation.md           # GM how-to + operator setup, models and licences, tunnel safety
docs/guides/ai-assistants.md              # the tool flow, one paragraph
docs/guides/running-your-own-instance.md  # pointer to the new guide
.env.example                              # THUNDERFORGE_FEATURE_IMAGE_GENERATION, THUNDERFORGE_IMAGEGEN_*
```

**Structure Decision**: one new library crate in `crates/` for the port and
adapters (reusable, no server types, ready to move upstream), one server
module that composes it with settings, storage, permissions and GraphQL, and
web changes confined to one API file, one hook and two components plus the
four existing pickers.

**Slice**: `scripts/e2e/slices.json` gains `image-generation` (own prefix
`image-generation-`, the neighbours in the Constitution Check with their
seams, `paths` covering `specs/112-image-generation/**`,
`crates/thunderforge-imagegen/**`,
`crates/thunderforge-server/src/image_generation/**`,
`apps/web/src/{api/imageGeneration.ts,hooks/useImageGeneration.ts,components/images/**}`),
and the root `package.json` gains `e2e:image-generation` and
`e2e:image-generation:integration`. The e2e stack configures the `mem`
generator through an environment variable the test stack sets
(`THUNDERFORGE_IMAGEGEN_GENERATOR=mem`, accepted only in debug builds or
when `THUNDERFORGE_TEST_STACK=1`, never offered in the settings UI).

## Design

### Admission (`generateImage`), in order, all before anything is stored

1. Flag on (`settings::flag_on(state, features::IMAGE_GENERATION)`), else
   `FEATURE_OFF`.
2. Generator configured and workflow loaded, else `GENERATOR_UNCONFIGURED`.
3. Target authorized: Game Master of the target's world **and** the
   target's own upload check, and not paused (`FORBIDDEN`,
   `WORLD_PLAY_PAUSED`). An assistant call additionally needs
   `images:generate` on a Game Master connection.
4. Prompt rules: lengths, refused terms (`PROMPT_INVALID`,
   `PROMPT_REFUSED`).
5. `health()` with a 2 s budget (`GENERATOR_UNREACHABLE`; total under 5 s).
6. Limits and insert in one statement (`GENERATOR_BUSY` with
   `retryAfterSeconds` from the oldest running job's age and the timeout,
   `ALREADY_GENERATING`, `DAILY_LIMIT`). The row is inserted as `RUNNING`.
7. Spawn the runner; return the job.

Each refusal increments `thunderforge.image_generation.refusals{reason}`.

### The runner

Holds no pool connection while it waits on the generator (spec 109). Calls
`generate` under `tokio::time::timeout(imagegen.timeout_seconds)` and the
job's `CancellationToken`. On success: size cap, decode and transcode with
the target kind's rules (`transcode_to_renditions_within` for lore, actor
and world; the canvas path for scenes), write the candidate under
`generated/<job id>`, and set `FINISHED` with `candidate_expires_at = now +
24 h`. Any error sets the terminal state, reason and `counts_against_limit
= false` for generator-side failures. Every transition publishes on the
job's watch channel.

### Accept

Loads the job (requester only, `FINISHED`, not expired), reads the candidate
bytes, and calls the target's implementation as the accepter:
`upload_lore_image_impl` (then, if the job's role is `COVER`/`LEAD`, the
`setLoreEntryImagery` internals), `upload_actor_image_impl` (role),
the world image upload (role), `upload_canvas_image_impl` (kind
`Background`; then the entry level's background through spec 111's
`setSceneBackground` path, refused for a scene in play). Records
`asset_kind`/`asset_id`, deletes the candidate object, sets `ACCEPTED`.
Whatever world event the upload already records is recorded; no new event
code.

### Players' view (Q3, recommended A)

Each image type gains `generated: Boolean!` (everyone who sees the image)
and `generation: ImageGeneration` (null unless the reader may edit the
target). The web shows `GeneratedImageMark` on images where `generated`;
the popover with the record only where `generation` is present.

### MCP flow (the tool descriptions say this)

1. `generateImage({ target, prompt, shape? })` → job `{ id, state }`.
   On `GENERATOR_BUSY`, wait `retryAfterSeconds`, then try again.
2. `imageGenerationJob(id, waitSeconds: 25)` until `state` is terminal.
3. `acceptGeneratedImage(jobId)` → `{ assetKind, assetId, url }`.
4. Lore: `setLoreEntryImagery` with `coverAssetId`/`leadAssetId` (unless
   the job's role already set it). Scene: `setSceneBackground` (spec 111)
   unless the job's role already set it. Actor and world: done.

### Upstream (contribute back)

`crates/thunderforge-imagegen` is a generic port plus adapters that another
mbround18 service could use. Per the owner's rule it is proposed upstream as
`mbr-imagegen` when implementation starts (a `SendMessage` to a running
`mbround18-crates` session, or a spec proposal in
`~/development/mbround18-crates/specs/inbox/`), and kept here meanwhile,
marked `// TODO(shared): imagegen`. It is not blocking: nothing in the
server depends on where the crate lives. The proposal has not been written
yet; it is the first implementation task.

### Rollout on vtt-dev

1. Land with the flag off (default). 2. Run ComfyUI on the workstation
bound to localhost, with the FLUX.1 [schnell] weights. 3. Expose it to the
cluster only through an authenticated tunnel (quickstart lists options).
4. Set `THUNDERFORGE_IMAGEGEN_*` in fluxified's thunderforge overlay (the
token as a SOPS secret), then switch the flag on from the admin settings.
5. Generate the five deities.

## Complexity Tracking

No constitution violations. Two additions beyond the minimum, recorded so
they can be challenged:

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| New crate `thunderforge-imagegen` | Port + adapters with no server types, as the agnostic-core rule asks, and movable upstream | A module inside the server would tie adapters to server types and make the upstream move a rewrite |
| `Kind::Int` in the settings registry | Limits and timeout must be operator-settable without a deploy | Constants (spec 107's choice) cannot be raised for a faster card; enum presets name numbers badly |
