# Contract: GraphQL (amends spec 112 contracts/graphql.md)

**Extended by**: [spec 129](../../129-consistent-pictures/contracts/graphql.md): `references` beside `negativePrompt` on availability, keys and shares.

```graphql
enum NegativePromptSupport { HONOURED IGNORED UNKNOWN }

type ImageGenerationStatus {
  # …existing fields
  "What the connected generators do with a leave-out description; null when none is connected."
  negativePrompt: NegativePromptSupport
  "How to steer a model that ignores leave-out text. Empty when it is honoured."
  promptTips: [String!]!
}

type LocalAiKey {
  # …existing fields
  "Null until the generator has said hello."
  reportedNegativePrompt: NegativePromptSupport
}

type ImageGeneration {
  # …existing fields; negativePrompt keeps what was asked
  "True: the model used it. False: it was not passed on (the model ignores it). Null: none given, or not known."
  negativePromptUsed: Boolean
}

type ImageGenerationJob {
  # …existing fields
  "Set when the leave-out text is not used, with what to do instead."
  notice: String
}
```

No new root field: the MCP and play-pause surface tables are unchanged.

## Tool descriptions (MCP tools are generated from these)

- `imageGenerationStatus`: adds "Check `negativePrompt` before generating:
  when it is IGNORED, send no `negativePrompt` (it would not be used) and
  follow `promptTips`: name what should be visible, and avoid 'no X'."
- `generateImage`: adds "`negativePrompt` is used only when
  `imageGenerationStatus.negativePrompt` is HONOURED (or UNKNOWN); otherwise
  the job's `notice` says it was not used."

## generateImage with leave-out text and an ignoring model

Accepted. The response's `generation.negativePromptUsed` is false and
`notice` says why, when every connected generator ignores it. Once a
generator claims it, both reflect that generator.
