# Data Model: Prompt Fields That Match the Model

## NegativePromptSupport (value)

`honoured` | `ignored`; absent = unknown. GraphQL enum
`NegativePromptSupport { HONOURED IGNORED UNKNOWN }`.

## Workflow statement (file)

Top-level `"_thunderforge": { "negativePrompt": "honoured" | "ignored" }` in
an API-format workflow. Optional. Any other value, or a non-object, refuses
the workflow at load with a message naming the entry. Removed before
filling. Shipped: `flux1-schnell-fp8` → `ignored`; `qwen-image-fp8` →
`honoured`.

## local_ai_keys (changed)

| Column | Type | Rule |
|---|---|---|
| `reported_negative_prompt` | `TEXT NULL` | `CHECK IN ('honoured','ignored')`; written by each hello; NULL = not said |

## image_generation_jobs (changed)

| Column | Type | Rule |
|---|---|---|
| `negative_prompt_support` | `TEXT NULL` | `CHECK IN ('honoured','ignored')`; set at admission from the requester's connected keys (combined, R4), replaced at claim by the claiming key's |

`negative_prompt` is unchanged and always keeps what was asked.

Derived:

- `negativePromptUsed`: NULL when `negative_prompt` is empty or support is
  NULL; true when `honoured`; false when `ignored`.
- `notice` (job): when used is false, a sentence naming the model label if
  known: "Your "leave out" text was not used: <model> cannot leave things
  out. <tip 1>".

## Combining keys (status, admission)

Over the person's connected, unrevoked keys: any `honoured` → HONOURED;
else any NULL → UNKNOWN; else IGNORED. No connected key → null.

## Claim routing

A key whose support is not `honoured` does not take a waiting job with
non-empty `negative_prompt` while another connected key of the same person
reports `honoured` and runs fewer jobs than its capacity.
