# Contract: GraphQL and MCP

**Feature**: [../spec.md](../spec.md) | **Data model**: [../data-model.md](../data-model.md)

**Extended by**: [spec 116](../../116-generation-prompt-fields/contracts/graphql.md): whether the connected model uses `negativePrompt`, steering tips, a job's notice and a record's `negativePromptUsed`.

**Extended by**: [spec 129](../../129-consistent-pictures/contracts/graphql.md): sheet and view targets, `references`, their refusals, and what jobs, records and shares say of them.

While `feature.image_generation` is off, `generateImage` and
`createLocalAiKey` are refused with `FEATURE_OFF` and `imageGenerationStatus`
answers unavailable. Reading jobs, cancelling, accepting and discarding keep
working, so candidates made before the switch can still be used for their 24
hours (spec US6-1); listing and revoking keys keep working too. Refusals are GraphQL errors with
`extensions.code` (and `extensions.retryAfterSeconds` where noted), so the
MCP executor passes them to assistants unchanged.

## Types

```graphql
enum ImageGenerationTargetKind { LORE_ENTRY ACTOR WORLD SCENE }
enum ImageShape { SQUARE PORTRAIT LANDSCAPE WIDE }
enum ImageGenerationState {
  WAITING RUNNING FINISHED ACCEPTED DISCARDED EXPIRED
  FAILED TIMED_OUT CANCELLED INTERRUPTED
}

input ImageGenerationTargetInput {
  kind: ImageGenerationTargetKind!
  id: UUID!
  """Actor: portrait | token. World: icon | header | background | map.
  Lore: cover | lead (optional: accepting then also sets it).
  Scene: background (optional: accepting then also sets it)."""
  role: String
}

input GenerateImageInput {
  target: ImageGenerationTargetInput!
  """What to draw, 1-2000 characters."""
  prompt: String!
  """What to leave out, up to 1000 characters."""
  negativePrompt: String
  """Defaults by target: portrait→PORTRAIT, token→SQUARE, cover/header→WIDE,
  scene background→LANDSCAPE, otherwise SQUARE."""
  shape: ImageShape
  seed: Int
}

type ImageGenerationTarget { kind: ImageGenerationTargetKind!  id: UUID!  role: String }

type ImageGenerationJob {
  id: UUID!
  target: ImageGenerationTarget!
  state: ImageGenerationState!
  """Worker's latest stage while RUNNING: queued_locally | sampling | uploading."""
  stage: String
  reasonCode: String
  reasonMessage: String
  shape: ImageShape!
  width: Int!
  height: Int!
  createdAt: DateTime!
  finishedAt: DateTime
  """Requester only; a short-lived URL served through the authenticated asset route."""
  candidateUrl: String
  candidateExpiresAt: DateTime
  """Once ACCEPTED."""
  asset: GeneratedImageAsset
  generation: ImageGeneration!
}

type GeneratedImageAsset {
  """The job that made it (an MCP write tool returns an id)."""
  id: UUID!
  assetKind: String!   # lore_image | actor_image | world_image | canvas_image
  assetId: UUID!
  url: String!
  thumbnailUrl: String
  """Whether accepting already put it in the target's role (cover, lead,
  scene background, actor or world role)."""
  attached: Boolean!
  """The stored picture's size, in pixels."""
  width: Int!
  height: Int!
}

"""How an image was made. Visible to whoever may edit its target.
Model label and fingerprint are what the worker reported."""
type ImageGeneration {
  prompt: String!
  negativePrompt: String!
  workerName: String
  modelLabel: String
  workflowFingerprint: String
  seed: Int
  width: Int!
  height: Int!
  requestedBy: GraphQLUserSummary      # null once the account is gone
  requestedByName: String!
  assistantClient: String
  createdAt: DateTime!
}

type ImageGenerationStatus {
  """True when the flag is on and one of the caller's workers is connected."""
  available: Boolean!
  """FEATURE_OFF | NO_GENERATOR_CONNECTED when not available."""
  reason: String
  modelLabel: String
  shapes: [ImageShape!]!
  remainingToday: Int!
  inFlight: Int!
}

type LocalAiKey {
  id: UUID!
  name: String!
  connected: Boolean!
  lastSeenAt: DateTime
  reportedModelLabel: String
  reportedVersion: String
  createdAt: DateTime!
}

type CreatedLocalAiKey {
  key: LocalAiKey!
  """Shown once."""
  secret: String!
}
```

Each image type (`LoreImageAsset`, `ActorImage`, `WorldImage`,
`CanvasImageAsset`; names as in the schema) gains:

```graphql
  """Made by the instance's image generator (spec 112)."""
  generated: Boolean!
  """Null unless the reader may edit the image's target."""
  generation: ImageGeneration
```

## Operations

| Operation | Kind | `@mcp` | Who | Notes |
|---|---|---|---|---|
| `imageGenerationStatus(worldId: UUID!): ImageGenerationStatus!` | Query | `images:generate` | Any member of the world | Drives whether "Generate" shows. |
| `generateImage(input: GenerateImageInput!): ImageGenerationJob!` | Mutation | `images:generate` | Exactly the target's upload check | Admission order and refusals in plan.md. Play-pause gated. |
| `imageGenerationJob(id: UUID!, waitSeconds: Int = 0): ImageGenerationJob!` | Query | `images:generate` | Requester | `waitSeconds` 0-25: returns when the state changes or the wait ends. |
| `myImageGenerationJobs(worldId: UUID!): [ImageGenerationJob!]!` | Query | none | Requester | Running and finished-unaccepted jobs, so a second tab or a reload finds them. |
| `cancelImageGeneration(jobId: UUID!): ImageGenerationJob!` | Mutation | `images:generate` | Requester | WAITING or RUNNING; the worker learns at its next beat (≤ 3 s) and stops only that run. |
| `acceptGeneratedImage(jobId: UUID!): GeneratedImageAsset!` | Mutation | `images:generate` | Requester, re-checked | FINISHED and unexpired; runs the target's upload as the accepter. Play-pause gated; scene in play refused when it would set the background. |
| `discardGeneratedImage(jobId: UUID!): ImageGenerationJob!` | Mutation | `images:generate` | Requester | FINISHED → DISCARDED; deletes the candidate; returns the job (an MCP write tool returns an id). |
| `imageGenerationJobUpdated(jobId: UUID!): ImageGenerationJob!` | Subscription | none | Requester | Emits on each state change; ends after a terminal state. |
| `imageGenerations(first: Int, after: String, worldId: UUID): ImageGenerationConnection!` | Query | none | Instance admin | Requester name, world, target kind, state, worker name, time; `generation` (with prompt) readable by admins for answering a notice. |
| `connectedLocalAiSuites: [LocalAiKey!]!` | Query | none | Instance admin | Names, owners' display names, last seen; never a secret. |
| `myLocalAiKeys: [LocalAiKey!]!` | Query | none | Signed-in person | Their keys. |
| `createLocalAiKey(name: String!): CreatedLocalAiKey!` | Mutation | none | Signed-in person, flag on | At most 5 unrevoked. Never a tool. |
| `revokeLocalAiKey(id: UUID!): Boolean!` | Mutation | none | Owner | Running jobs on it end as interrupted. Never a tool. |

Not tools: `myImageGenerationJobs` (an assistant has the id it was given),
the subscription (tools cannot subscribe), the admin queries, and every
worker-key operation (an assistant never mints or sees a worker key). The
worker itself uses [worker-protocol.md](worker-protocol.md), not GraphQL.

## Refusal codes

| Code | When | Extra |
|---|---|---|
| `FEATURE_OFF` | Flag off | "An administrator can switch image generation on." |
| `NO_GENERATOR_CONNECTED` | None of the requester's generators is connected | "No image generator is connected to your profile. Run ThunderForge's local AI suite and connect it under Profile → Local AI suite." |
| `GENERATOR_BUSY` | The requester's workers are all at capacity | `retryAfterSeconds` |
| `ALREADY_GENERATING` | Requester's in-flight limit reached | `retryAfterSeconds` |
| `DAILY_LIMIT` | Per-person or per-instance day count reached | `retryAfterSeconds` until the oldest counted job leaves the window |
| `PROMPT_INVALID` | Length rules | |
| `PROMPT_REFUSED` | Contains an operator-refused term | Does not say which term. |
| `FORBIDDEN` | The target's upload check fails (including a world withholding players' art), wrong connection or scope | |
| `WORLD_PLAY_PAUSED` | Target's world paused (generate, accept) | |
| `SCENE_IN_PLAY` | Accept would set the background of a scene in play | Candidate kept. |
| `JOB_NOT_FINISHED` / `CANDIDATE_EXPIRED` / `JOB_UNKNOWN` | Accept/discard on the wrong state; someone else's job reads as unknown | |

Job reason codes (terminal states, lower-case as stored): `generator_unreachable`,
`workflow_refused`, `out_of_memory`, `bad_output`, `unusable_picture`,
`timeout`, `worker_silent`, `not_claimed`, `cancelled`, `other`.

## Tool descriptions (summary of what each says)

- `generateImage`: "Start generating one picture for a lore entry, character,
  world or scene you run. Returns a job at once. Then call
  `imageGenerationJob` with `waitSeconds: 25` until it is FINISHED, and
  `acceptGeneratedImage` to use it (nothing changes until you accept). If
  refused GENERATOR_BUSY or ALREADY_GENERATING, wait `retryAfterSeconds`
  before trying again; do not start several at once. If refused
  NO_GENERATOR_CONNECTED, pass on its message (how to connect their
  local AI suite); do not retry."
- `acceptGeneratedImage`: "Use a finished picture. For a character or world
  role, and for a lore or scene target asked for with a role, it is in place
  (`attached: true`). Otherwise attach it: lore with `setLoreEntryImagery`,
  a scene with `setSceneBackground`."
