# Contract: GraphQL and MCP

**Feature**: [../spec.md](../spec.md) | **Data model**: [../data-model.md](../data-model.md)

Every operation below is refused with `FEATURE_OFF` while
`feature.image_generation` is off. Refusals are GraphQL errors with
`extensions.code` (and `extensions.retryAfterSeconds` where noted), so the
MCP executor passes them to assistants unchanged.

## Types

```graphql
enum ImageGenerationTargetKind { LORE_ENTRY ACTOR WORLD SCENE }
enum ImageShape { SQUARE PORTRAIT LANDSCAPE WIDE }
enum ImageGenerationState {
  RUNNING FINISHED ACCEPTED DISCARDED EXPIRED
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
  assetKind: String!   # lore_image | actor_image | world_image | canvas_image
  assetId: UUID!
  url: String!
  thumbnailUrl: String
  """Whether accepting already put it in the target's role (cover, lead,
  scene background, actor or world role)."""
  attached: Boolean!
}

"""How an image was made. Visible to whoever may edit its target."""
type ImageGeneration {
  prompt: String!
  negativePrompt: String!
  generator: String!
  modelLabel: String!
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
  """True when the flag is on, a generator is configured and its workflow loaded.
  Reachability is not probed here (it is at generate)."""
  available: Boolean!
  reason: String
  modelLabel: String
  shapes: [ImageShape!]!
  remainingToday: Int!
  inFlight: Int!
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
| `imageGenerationStatus(worldId: UUID!): ImageGenerationStatus!` | Query | `images:generate` | GM of the world | Drives whether "Generate" shows. |
| `generateImage(input: GenerateImageInput!): ImageGenerationJob!` | Mutation | `images:generate` | GM + target's own check | Admission order and refusals in plan.md. Play-pause gated. |
| `imageGenerationJob(id: UUID!, waitSeconds: Int = 0): ImageGenerationJob!` | Query | `images:generate` | Requester | `waitSeconds` 0-25: returns when the state changes or the wait ends. |
| `myImageGenerationJobs(worldId: UUID!): [ImageGenerationJob!]!` | Query | none | Requester | Running and finished-unaccepted jobs, so a second tab or a reload finds them. |
| `cancelImageGeneration(jobId: UUID!): ImageGenerationJob!` | Mutation | `images:generate` | Requester | RUNNING only; stops only that run. |
| `acceptGeneratedImage(jobId: UUID!): GeneratedImageAsset!` | Mutation | `images:generate` | Requester, re-checked | FINISHED and unexpired; runs the target's upload as the accepter. Play-pause gated; scene in play refused when it would set the background. |
| `discardGeneratedImage(jobId: UUID!): Boolean!` | Mutation | `images:generate` | Requester | FINISHED → DISCARDED; deletes the candidate. |
| `imageGenerationJobUpdated(jobId: UUID!): ImageGenerationJob!` | Subscription | none | Requester | Emits on each state change; ends after a terminal state. |
| `imageGenerations(first: Int, after: String, worldId: UUID): ImageGenerationConnection!` | Query | none | Instance admin | Requester name, world, target kind, state, time; `generation` (with prompt) readable by admins for answering a notice. |

Not tools: `myImageGenerationJobs` (an assistant has the id it was given),
the subscription (tools cannot subscribe), and the admin list.

## Refusal codes

| Code | When | Extra |
|---|---|---|
| `FEATURE_OFF` | Flag off | "An administrator can switch image generation on." |
| `GENERATOR_UNCONFIGURED` | No generator, or the workflow did not load | |
| `GENERATOR_UNREACHABLE` | `health` failed within 2 s | "The image generator isn't reachable right now." |
| `GENERATOR_BUSY` | Instance in-flight limit reached | `retryAfterSeconds` |
| `ALREADY_GENERATING` | Requester's in-flight limit reached | `retryAfterSeconds` |
| `DAILY_LIMIT` | Per-person or per-instance day count reached | `retryAfterSeconds` until the oldest counted job leaves the window |
| `PROMPT_INVALID` | Length rules | |
| `PROMPT_REFUSED` | Contains an operator-refused term | Does not say which term. |
| `FORBIDDEN` | Not a GM, target's own check fails, wrong connection or scope | |
| `WORLD_PLAY_PAUSED` | Target's world paused (generate, accept) | |
| `SCENE_IN_PLAY` | Accept would set the background of a scene in play | Candidate kept. |
| `JOB_NOT_FINISHED` / `CANDIDATE_EXPIRED` / `JOB_UNKNOWN` | Accept/discard on the wrong state; someone else's job reads as unknown | |

Job reason codes (terminal states): `GENERATOR_ERROR`, `GENERATOR_REFUSED_WORKFLOW`,
`UNUSABLE_OUTPUT`, `TIMED_OUT`, `INTERRUPTED`, `CANCELLED`.

## Tool descriptions (summary of what each says)

- `generateImage`: "Start generating one picture for a lore entry, character,
  world or scene you run. Returns a job at once. Then call
  `imageGenerationJob` with `waitSeconds: 25` until it is FINISHED, and
  `acceptGeneratedImage` to use it (nothing changes until you accept). If
  refused GENERATOR_BUSY or ALREADY_GENERATING, wait `retryAfterSeconds`
  before trying again; do not start several at once."
- `acceptGeneratedImage`: "Use a finished picture. For a character or world
  role, and for a lore or scene target asked for with a role, it is in place
  (`attached: true`). Otherwise attach it: lore with `setLoreEntryImagery`,
  a scene with `setSceneBackground`."
