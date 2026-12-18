# Research: Prompt Fields That Match the Model

## R1. Where a workflow states its capability (spec Q5)

- **Decision**: in the workflow file, as a reserved top-level entry
  `"_thunderforge": { "negativePrompt": "honoured" | "ignored" }`. The
  loader reads it and removes it from the tree it fills, so ComfyUI never
  sees it. A worker flag `--negative-prompt` / `IMAGEGEN_NEGATIVE_PROMPT`
  (`honoured` | `ignored`; empty means unset) overrides the file, for a
  custom workflow its owner does not want to edit. Neither: unknown.
- **Rationale**: "stated with the workflow" literally, so swapping
  `IMAGEGEN_WORKFLOW` to Qwen-Image changes the capability without a
  second setting to forget. The flag mirrors `IMAGEGEN_MODEL_LABEL`.
- **Alternatives**: a sidecar file (one more file per workflow to keep in
  step); only an environment variable (the default FLUX worker would report
  unknown unless every `.env` set it); working it out from the workflow's
  guidance value (rejected by the owner: model-specific guesswork).
- The reserved key is not a ComfyUI node; ComfyUI's API format is an
  object of nodes, so the loader's node check skips keys starting with
  `_thunderforge` only, and refuses a malformed statement with a clear
  message.

## R2. The wire (spec Q2: old workers keep working)

- **Decision**: `Hello` gains `negativePrompt` (optional; `"honoured"` or
  `"ignored"`), omitted when unknown. Absent means unknown.
- **Rationale**: serde ignores unknown fields on both sides: a new worker
  talks to an old server, an old worker to a new server. No version check.
- **Alternatives**: a capability string in the existing `capabilities`
  array (`negative_prompt`) cannot say "ignored" apart from "not said".

## R3. Storing it

- **Decision**: `local_ai_keys.reported_negative_prompt` (nullable text,
  `honoured`/`ignored`), written by every hello (NULL when not said).
  `image_generation_jobs.negative_prompt_support` (same domain): set at
  admission from the requester's connected keys (a prediction, so the
  `generateImage` response can already say "will not be used") and
  overwritten at claim with the claiming key's value.
- **Rationale**: the job keeps what the model that made it could do, like
  `model_label`; NULL on old rows reads as "not recorded".

## R4. Several workers (spec Q3)

- **Decision**: combining connected keys: any honoured → HONOURED; else any
  unknown → UNKNOWN; else IGNORED. At claim, a key that does not honour
  skips a waiting job with "leave out" text while another of the person's
  keys is connected, honours it, and has a free slot. If none is free, the
  job goes to whoever claims it and the text is dropped (or passed, for an
  unknown worker).
- **Rationale**: keeps the promise where possible without a queue that
  waits for one worker; the 30-second unclaimed sweep stays the backstop.

## R5. Dropping the text (spec Q1)

- **Decision**: at claim, a key reporting `ignored` receives
  `negativePrompt: ""`; the job's row keeps the text. The job and record
  expose `negativePromptUsed` (true / false / null) and the job a `notice`
  when false.
- **Rationale**: the owner's answer: accept, do not pass on, keep, say so.
  An unknown worker gets the text, as today.

## R6. The tips

- **Decision**: three fixed sentences, held by the server
  (`prompt_guidance::TIPS`) and returned on the availability answer, so the
  dialog and assistants read the same words.
  1. Describe what should be in the picture; this model draws every thing
     you name.
  2. Keep things out of view with framing: "close-up portrait, cropped at
     the shoulders", "clean-shaven face".
  3. Avoid "no …" or "without …": this model may draw what follows.
- **Alternatives**: tips in the web app only (assistants would not see
  them); per-model tips (out of scope).

## R7. The negation hint (spec Q4)

- **Decision**: a pure web function finds a whole word `no`, `not` or
  `without` (case-insensitive) in the description; shown only when the
  capability is IGNORED. Never blocks, never rewrites.

## R8. Where the dialog's pieces load

- **Decision**: a new `LeaveOutOption` component and `promptGuidance.ts`,
  imported only by `GenerateImageDialog`, which `GenerateImageButton`
  already loads with `React.lazy`; nothing new reaches the page's first
  chunk.

## R9. Spec 114 overlap

- Spec 114 (`114-connections-on-main`) moves the profile's generator list
  into `pages/user/connections/LocalAiSuitesSection.tsx` and changes
  `GenerateImageButton.tsx`. Server and worker work goes first; before the
  web tasks, main is checked: if 114 has landed, this branch is rebased on
  it and the label goes into the Connections section; otherwise into
  `LocalAiSuiteSettingsPage.tsx`.
