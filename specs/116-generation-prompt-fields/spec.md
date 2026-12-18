# Feature Specification: Prompt Fields That Match the Model

**Feature Branch**: `116-generation-prompt-fields`

**Created**: 2026-12-17

**Status**: Draft

**Input**: Owner request, 2026-12-17: "write the negative prompt spec".
Spec 112 (generating images on a person's own local AI suite) offers a
"leave out" field (the negative prompt) in the Generate dialog, on the
`generateImage` GraphQL mutation and on the matching MCP tool. The shipped
default model, FLUX.1 [schnell] fp8 (4 steps, guidance 1.0), ignores a
negative prompt entirely: at that guidance there is no pass for it to act
on. Field evidence from art round 3 on the owner's GPU, 2026-12-17:
negative prompts such as "text, signature, beard" had no effect; writing
"no beard" in the main description added beards; the person is offered a
control that silently does nothing. The other shipped workflow, Qwen-Image
fp8, does use a negative prompt. Goal: a person, and an assistant over the
MCP, only sees a "leave out" field when the connected suite's model honours
it; otherwise they get honest guidance on steering the picture with that
model (describe what should be visible; use framing to hide things rather
than writing "no X").

## Background

Spec 112 shipped image generation on a person's own graphics card: their
local AI suite (a worker beside a packaged image generator and a model)
connects to ThunderForge, picks up the pictures its owner asked for and
sends them back. Each worker already reports a model label ("FLUX.1
[schnell] fp8"), which the profile shows beside the connected generator and
each picture's record keeps.

Whether a model can act on a "leave out" description depends on the model
and on how its workflow is set up, not on ThunderForge. Today ThunderForge
offers the field regardless, so with the default model the person types
"beard", gets a beard, and has no way to know the field was never used.
Worse, the natural fallback (writing "no beard" in the description) makes
things worse with this kind of model, because it reads every word it is
given as something to draw.

This feature makes the worker say what its model can do, and makes every
surface that offers generation honest about it.

## Clarifications

### Session 2026-12-17

Clarify ran without the owner, so these questions are open: each has its
options and a recommendation, and no answer has been applied to the spec.
Q1 to Q3 are the `[NEEDS CLARIFICATION]` markers in FR-008, FR-010 and
FR-011; Q4 and Q5 refine FR-007 and FR-002, which stand as written until
answered.

- Q1 (open): When a request through GraphQL or the MCP carries "leave out"
  text and the model that takes the job ignores it, what should happen?
  (FR-008) Options: A. refuse the request with a message saying the model
  cannot leave things out; B. accept it, pass the text on as today, and
  attach a warning to the job; C. accept it, do not pass the text to the
  model, keep it in the record, and say in the response and on the job
  that it was not used. **Recommended: C**: the picture still gets made
  (assistants that already send the field do not break), nothing pretends
  the text did anything, and the record stays truthful. A is the most
  explicit but fails batches on a harmless extra field; B keeps sending
  text the owner saw do nothing.
- Q2 (open): How should a worker from before this feature, which does not
  report the capability, be treated? (FR-010) Options: A. unknown: show the
  field with a note that this generator did not say whether it honours it;
  B. treat it as ignoring "leave out" (the shipped default model does);
  C. treat it as honouring it, as today. **Recommended: A**: it neither
  takes the field from someone running Qwen-Image on an old worker nor
  repeats today's silent promise; the note tells them to update the suite.
- Q3 (open): When a person has several connected workers whose models
  differ, how should the dialog and the availability answer behave?
  (FR-011) Options: A. offer the field if any worker honours it, and give a
  request with "leave out" text to a worker that honours it (others take
  the rest); B. offer the field only if every connected worker honours it;
  C. report each worker and let the person pick which one makes the
  picture. **Recommended: A**: it keeps the field wherever it can work and
  keeps the promise by routing; C adds a choice most people (one worker)
  never need, and B hides a working field.
- Q4 (open): Should the dialog warn when a description contains "no",
  "not" or "without" and the model ignores "leave out"? (FR-007) Options:
  A. yes, a non-blocking hint beside the description, as written; B. no,
  the guidance note alone is enough; C. yes, and offer to rewrite the
  phrase. **Recommended: A**: "no beard" adding beards was the owner's own
  field finding, and a hint at the moment of typing is where it helps; C
  needs language understanding the feature does not otherwise need.
- Q5 (open): Who decides a workflow's capability? (FR-002) Options:
  A. it is stated with the workflow (shipped workflows carry it; a custom
  workflow's owner states it, like the model label), falling back to
  unknown; B. the worker works it out from the workflow's settings (a
  "leave out" input wired in and guidance above 1); C. both: stated wins,
  otherwise worked out. **Recommended: A**: it is predictable and matches
  how the model label already works; working it out is model-specific
  guesswork that can be wrong in both directions.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The dialog offers only what the model can do (Priority: P1)

A Game Master opens Generate for a deity's portrait. Their suite runs the
default FLUX.1 [schnell] model, which ignores "leave out" descriptions.
Under "More options" there is no "Leave out" field. In its place, a short
note says that this model draws what it is told and cannot leave things out,
with two or three tips: describe what should be visible, use framing and
composition to keep things out of the picture ("clean-shaven face",
"close-up portrait, cropped at the shoulders"), and avoid writing "no X",
which this model reads as "X". Later they swap their suite to Qwen-Image;
the next time they open Generate the "Leave out" field is back.

**Why this priority**: this is the defect the owner hit. A control that
silently does nothing teaches the person that generation is unreliable, and
the obvious workaround makes the picture worse.

**Independent Test**: with the test generator reporting "does not honour
leave out", open Generate: no "Leave out" field, the tips are shown. Switch
the test generator to report "honours leave out": the field is shown and
its text reaches the job.

**Acceptance Scenarios**:

1. **Given** the person's connected worker reports that its model ignores a
   "leave out" description, **When** they open Generate and expand "More
   options", **Then** no "Leave out" field is shown, and a short guidance
   note with tips for steering this model is shown instead.
2. **Given** the person's connected worker reports that its model honours a
   "leave out" description, **When** they open Generate, **Then** the
   "Leave out" field is offered as today, and what they type is part of the
   request.
3. **Given** the person starts a new generation from an earlier picture's
   record, and that record has a "leave out" description, but the connected
   model now ignores one, **Then** the dialog does not silently drop it: it
   shows the earlier "leave out" text in the guidance note, says it will
   not be used by this model, and suggests rewriting it into the
   description.
4. **Given** the model honours "leave out" and the person types "no beard"
   in the description, **Then** nothing changes (the model handles it).
   **Given** the model ignores it, **When** the description contains a
   negation such as "no", "without" or "not", **Then** the dialog shows a
   gentle, non-blocking hint that this model may draw what follows the
   negation, and generation is not prevented.

---

### User Story 2 - Assistants learn the capability before they ask (Priority: P1)

The Game Master's assistant, over the MCP, is asked to make a cover for a
lore entry. It first checks whether generation is available. The answer
says which model is connected and whether that model honours a "leave out"
description, with the same steering tips the dialog shows. The assistant
writes a description that names what should be visible and sends no
"leave out" text. If an assistant sends one anyway, the result tells it
plainly that the text was not used, so it learns rather than repeating it.

**Why this priority**: assistants generate in batches (the five deities)
and copy what worked; a silently ignored field gets sent on every call and
the pictures never improve.

**Independent Test**: call the availability tool with the test generator in
each capability state; the answer reports the capability and, when the
model ignores "leave out", the tips. Send a generation with a "leave out"
description to a model that ignores it; the outcome follows the chosen
policy and says so in the response and in the job.

**Acceptance Scenarios**:

1. **Given** a connected worker, **When** the generation-availability
   answer is read (by the dialog, the GraphQL API or the MCP tool), **Then**
   it states whether the connected model honours a "leave out" description,
   and when it does not, includes the steering tips.
2. **Given** the availability tool's description, **Then** it tells the
   assistant to check this capability and not to send "leave out" text to
   a model that ignores it.
3. **Given** a model that ignores "leave out", **When** a generation request
   carries a "leave out" description, **Then** the system handles it as
   FR-008 decides, and in every case the requester is told, in the response
   and on the job, that the "leave out" text was not used by this model.

---

### User Story 3 - The suite says what its model can do (Priority: P1)

The person running the local AI suite does not have to know about guidance
scales. The suite's shipped workflows each come with the right answer
(FLUX.1 [schnell]: ignores "leave out"; Qwen-Image: honours it). Someone
who swaps in their own workflow can say which it is, the same way they can
already name the model. The profile page that lists connected generators
shows it beside the model label.

**Why this priority**: every other story depends on the worker reporting
the capability.

**Independent Test**: start the worker with each shipped workflow; the
profile shows the model label and "Leave out: supported" or "not
supported" accordingly. Start it with a custom workflow and an explicit
setting; the profile reflects the setting.

**Acceptance Scenarios**:

1. **Given** the worker starts with the default FLUX.1 [schnell] workflow,
   **Then** it reports that its model ignores a "leave out" description,
   and the profile's connected-generator entry says so.
2. **Given** the worker starts with the Qwen-Image workflow, **Then** it
   reports that its model honours a "leave out" description.
3. **Given** a person runs their own workflow and states its capability,
   **Then** the worker reports what they stated.
4. **Given** a worker from before this feature that does not report the
   capability, **Then** the system treats the capability as unknown and
   behaves as FR-010 decides.

---

### User Story 4 - The record keeps what was asked, and what was used (Priority: P2)

On a generated image's "How this was made", the Game Master sees the
description and, when one was given, the "leave out" description exactly as
it was asked, marked as used or not used by the model that made the
picture.

**Why this priority**: provenance must stay truthful (spec 112 FR-018), and
"what was asked" and "what the model acted on" are now two different
things.

**Independent Test**: generate with a "leave out" description on a model
that ignores it (through the API, as the policy allows); accept the
picture; its record shows the text and marks it as not used.

**Acceptance Scenarios**:

1. **Given** a job whose "leave out" text was not used by the model,
   **When** the record is shown, **Then** it shows the text as asked and
   marks it "not used by this model".
2. **Given** a job on a model that honours "leave out", **Then** the record
   shows the text with no such mark.

---

### Edge Cases

- The person has more than one worker connected, and they report different
  capabilities (one FLUX, one Qwen). Which one takes the job decides
  whether "leave out" is used; the dialog must not promise what the job
  may not get. Resolved by FR-011.
- The worker reconnects with a different workflow while the dialog is open.
  The dialog reflects the capability when it was opened; the request is
  judged against the worker that takes it, and the job says so if they
  differ (FR-008 applies at the time the worker takes the job).
- A request sends an empty or whitespace-only "leave out" description: it
  counts as none, on every model, and triggers no notice.
- No worker is connected: Generate already says so (spec 112); no capability
  is shown.
- The test generator used by the end-to-end suite must be able to report
  either capability, so both paths are provable without a GPU.
- A "leave out" description over 1 000 characters is still refused by
  spec 112's limit, whatever the model.

## Requirements *(mandatory)*

### Functional Requirements

**Capability reporting**

- **FR-001**: A worker MUST report, alongside the model label it already
  reports, whether the model it runs honours a "leave out" (negative)
  description: honoured, or ignored.
- **FR-002**: Each workflow the suite ships MUST carry its capability:
  FLUX.1 [schnell] fp8 ignores "leave out"; Qwen-Image fp8 honours it.
  Someone running their own workflow MUST be able to state its capability
  as easily as they can name the model.
- **FR-003**: The profile's list of connected generators MUST show the
  reported capability beside the model label.
- **FR-004**: The suite's guide MUST explain in plain words what the
  capability means, which shipped workflows have it, and how to state it
  for a custom workflow.

**The Generate dialog**

- **FR-005**: When the connected model honours "leave out", the dialog MUST
  offer the "Leave out" field as it does today.
- **FR-006**: When the connected model ignores "leave out", the dialog MUST
  NOT offer the field, and MUST show in its place a short guidance note
  (at most three tips) on steering that model: describe what should be
  visible; use framing and composition to keep things out of view; avoid
  "no X", which the model may read as "X".
- **FR-007**: When the connected model ignores "leave out" and the
  description contains a negation ("no", "not", "without"), the dialog
  SHOULD show a non-blocking hint beside the description. It MUST NOT
  prevent generation or rewrite the description.

**Requests through GraphQL and MCP**

- **FR-008**: When a generation request carries a non-empty "leave out"
  description and the model that takes the job ignores it, the system MUST
  [NEEDS CLARIFICATION: refuse the request; accept it and attach a warning
  to the job; or accept it, not pass the text to the model, and say so in
  the response and on the job? Recommended: accept, do not pass it on, and
  say so (FR-009).]
- **FR-009**: Whatever FR-008 decides, the requester (person or assistant)
  MUST be told in plain words, in the response and on the job, that the
  "leave out" text was not used and why, with the steering tips. Nothing
  about a "leave out" description MAY be silently discarded.
- **FR-010**: A worker that does not report the capability (from before this
  feature) MUST be treated as [NEEDS CLARIFICATION: unknown, with the field
  shown and a note that it may be ignored; as ignoring "leave out"; or as
  honouring it, as today? Recommended: unknown, field shown with a note.]
- **FR-011**: When a person has several connected workers whose capabilities
  differ, the dialog and the availability answer MUST [NEEDS CLARIFICATION:
  offer the field if any worker honours it and send a request with "leave
  out" text only to a worker that honours it; offer it only if every worker
  honours it; or report per worker and let the person choose one?
  Recommended: offer it if any honours it, and prefer an honouring worker
  for such a request.]

**Availability for assistants**

- **FR-012**: The generation-availability answer (shared by the dialog,
  GraphQL and the `imageGenerationStatus` MCP tool) MUST include the
  capability and, when "leave out" is ignored, the same steering tips the
  dialog shows.
- **FR-013**: The descriptions of the `imageGenerationStatus` and
  `generateImage` tools MUST tell an assistant to check the capability
  first, to send no "leave out" text to a model that ignores it, and to
  write descriptions that name what should be visible rather than what
  should not.

**The record**

- **FR-014**: A job and the image it becomes MUST keep the "leave out"
  description exactly as it was asked, and MUST record whether the model
  that made the picture used it.
- **FR-015**: "How this was made" MUST show an unused "leave out"
  description marked as not used by the model.
- **FR-016**: Starting a new generation from a record whose "leave out" text
  the current model would ignore MUST show that text to the person, say it
  will not be used, and suggest folding it into the description.

**Proof**

- **FR-017**: The test generator MUST be able to report either capability,
  so both dialog paths, the availability answer and the FR-008 outcome are
  provable in the image-generation end-to-end slice without a GPU.

### Key Entities

- **Prompt capability**: what a worker's model does with a "leave out"
  description: honoured, ignored, or unknown (not reported). Reported by
  the worker with its model label; shown on the profile; read by the
  dialog, the API and the assistant tools.
- **Image generation job** (from spec 112): gains, beside the "leave out"
  description it already keeps, whether the model used it, and the notice
  given to the requester when it did not.
- **Steering tips**: a short, fixed set of plain-language tips for models
  that ignore "leave out", shown in the dialog and returned to assistants.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With the default FLUX.1 [schnell] suite connected, a person
  opening Generate is never offered a field the model ignores: 0 of the
  dialog's controls are no-ops for the connected model.
- **SC-002**: Every generation request whose "leave out" text was not used
  produces a visible notice to its requester: 100% of such jobs carry one,
  and 0 are discarded silently.
- **SC-003**: An assistant reading only the availability answer and tool
  descriptions can tell, in one call, whether to send a "leave out"
  description.
- **SC-004**: Every accepted picture's record shows the "leave out" text as
  asked and whether it was used, for 100% of generated images made after
  this feature.
- **SC-005**: Both capability paths are proven in the image-generation
  slice, which still finishes in about ten minutes on one shard.
- **SC-006**: In the owner's next art round, the owner reports no case of a
  control that "did nothing" in the Generate dialog.

## Assumptions

- The capability is a property of the model and workflow together, decided
  by whoever ships or configures the workflow; ThunderForge does not try to
  infer it from the picture or test it at run time.
- Two states plus unknown are enough. Partial support (a negative prompt
  that works only above some guidance) is reported as honoured or ignored
  for the workflow as shipped.
- The steering tips are fixed copy, the same for every model that ignores
  "leave out"; per-model tips are out of scope.
- The negation hint (FR-007) is a simple word check on the description, not
  language understanding; false positives are acceptable because it never
  blocks.
- Spec 112's limits (1 000 characters for "leave out", the operator's
  refused terms, rate limits) are unchanged, and the refused-terms check
  still applies to "leave out" text that will not be used.
- Images generated before this feature keep their records unchanged; whether
  their "leave out" text was used is shown as not recorded.
- Other model controls that a model may ignore (seed, shape) are out of
  scope; only the "leave out" description is covered.
