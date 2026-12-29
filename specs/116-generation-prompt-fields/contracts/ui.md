# Contract: UI

**Extended by**: [spec 129](../../129-consistent-pictures/contracts/ui.md): the reference picker in the Generate dialog, and what a generator that cannot use references shows.

## Generate dialog, "More options"

| `status.negativePrompt` | Shows |
|---|---|
| HONOURED | "Leave out" field (as today). `data-testid="generate-image-negative"` |
| UNKNOWN | The field, and under it: "This generator did not say whether it uses this; it may be ignored." `generate-image-negative-unknown` |
| IGNORED | No field. A note `generate-image-prompt-tips`: "<model> draws what it is told and cannot leave things out." and the tips as a list. |

- IGNORED with carried-over text ("Generate again from this"): the note also
  shows the earlier text and "This model will not use it; fold what matters
  into the description." `generate-image-carried-negative`. The request
  sends no `negativePrompt`.
- IGNORED and the description contains a whole word "no", "not" or
  "without": a hint under the description, `generate-image-negation-hint`:
  "This model may draw what follows "no". Describe what should be there
  instead." Never disables Generate.
- After submit, when the job has a `notice`, it is shown in the dialog
  (`generate-image-notice`).

## Generator list (profile)

Each key's line adds " · Leave out: used" (HONOURED), " · Leave out: not
used" (IGNORED) or " · Leave out: not reported" (UNKNOWN); nothing before the
first hello.

## How this was made

When `negativePromptUsed` is false, the leave-out line reads
"<text> (not used by this model)".
