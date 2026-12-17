# Feature Specification: A Game Master Generates an Image

**Feature Branch**: `112-image-generation`

**Created**: 2026-12-17

**Status**: Draft

**Input**: Owner decision, 2026-12-17: "ThunderForge gains image generation
as a server feature: a Game Master (in the web UI) or their AI assistant
(through the MCP) can generate an image from a prompt and get it as an
ordinary image asset for a lore entry, an actor (portrait/token art), the
world, or a scene, then attach it as they would an upload." Immediate use:
portraits and covers for the five primordial deities of the owner's world.

## Overview

Spec 108 gave lore entries covers and lead images; spec 044 gave characters
portraits and token art; worlds have an icon, header, background and map;
scenes have backgrounds. Every one of those pictures arrives today as an
upload, and specs 110 and 111 let an assistant upload them too. A Game
Master who has no picture to upload has to leave ThunderForge, find or make
one, and come back.

This feature lets the instance generate the picture. The instance's operator
connects a generator they run themselves (first: a ComfyUI server, which the
owner runs on a workstation GPU), switches the feature on, and sets limits.
A Game Master then picks **Generate** beside **Upload** wherever an image is
chosen, describes the picture, waits a few seconds to a minute, looks at the
result and uses it, tries again, or throws it away. Their assistant can do
the same through the MCP. The image that results is an ordinary image of its
target: seen by exactly who sees the target, served, copied, reported and
removed like any upload. It also carries a record of how it was made.

**The stance this feature holds**: AI may assist a human Game Master; it
never replaces one. Generation is something a Game Master asks for, one
picture at a time, for something they may already change. Nothing generates
on its own, on a schedule, in reaction to play, or for a player.

**Out of scope**: generating maps with walls and lights (a scene is more
than its picture), image editing (inpainting, upscaling, variations of an
uploaded image), generating text, players generating anything, and any
hosted generator the project runs for operators.

## Clarifications

Three decisions are the owner's. Each is marked where it bites, with the
options and a recommendation; the rest of this spec is written for the
recommended answers.

- **Q1** (FR-010): does a finished generation change its target straight
  away, or wait for the Game Master to accept it?
- **Q2** (FR-022): which model does the project's documented default
  workflow use?
- **Q3** (FR-018): do players see that an image was generated?

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A Game Master generates a portrait for a character (Priority: P1)

The Game Master opens Ser Anwen's sheet, picks her portrait, and chooses
**Generate** beside **Upload**. They describe her ("a weathered knight of
the Ember Vow, grey braid, scarred cheek, oil painting"), keep the portrait
shape the portrait slot suggests, and press Generate. The dialog shows that
the picture is being made and how long it has taken. Some seconds later the
picture appears in the dialog. They choose **Use this**, and Ser Anwen has
her portrait: in the sheet, on her token's art if that follows the portrait,
everywhere a portrait shows. Had they disliked it, **Try again** would make
another from the same description, and **Discard** would close the dialog
with nothing changed.

**Why this priority**: it is the whole feature end to end on the target the
owner needs first (the five deities are characters and lore entries), and it
proves the port, the adapter, the job, the limits, the accept step and the
provenance on one target.

**Independent Test**: with the in-memory generator configured and the flag
on, a Game Master generates a portrait for an actor, sees the candidate,
accepts it, and the actor's portrait is the generated image with a
provenance record; with the flag off, the Generate choice is absent and the
server refuses the call.

**Acceptance Scenarios**:

1. **Given** the flag is on and a generator is configured, **When** a Game
   Master chooses Generate for an actor's portrait and submits a
   description, **Then** a job starts and the dialog shows it working within
   a second.
2. **Given** a running job, **When** the generator finishes, **Then** the
   picture appears in the dialog without the Game Master refreshing, and the
   actor is unchanged until they accept it.
3. **Given** a finished candidate, **When** the Game Master chooses **Use
   this**, **Then** the actor's portrait becomes that picture exactly as an
   upload to the portrait would, and every client watching the actor sees
   it.
4. **Given** a finished candidate, **When** the Game Master chooses
   **Discard** or closes the dialog and does nothing for 24 hours, **Then**
   nothing about the actor changed and the candidate is gone.
5. **Given** a running job, **When** the Game Master cancels it, **Then** the
   generator is told to stop that run and nothing is stored.
6. **Given** the flag is off, **Then** no Generate choice appears anywhere,
   and a direct call to generate is refused with a sentence saying an
   administrator can switch it on.

---

### User Story 2 - The same for lore, the world and scenes (Priority: P1)

The Game Master generates a cover for the lore entry *Vaelith, the First
Flame* and uses it as the entry's cover; a header for the world; a
background for the Crypt scene. Each Generate dialog suggests the shape that
target shows best (a wide banner for a cover or header, a landscape for a
scene, a square for token art), and accepting puts the picture where an
upload would go: a lore image of the entry that they then set as its cover
or lead (or that the dialog sets, when it was opened from the cover slot);
the world's role; a scene image that becomes the scene's background.

**Why this priority**: the owner's immediate use needs lore covers as much as
portraits, and the feature's promise is "wherever an image is chosen".

**Independent Test**: one generation per target kind, accepted, lands where
the same target's upload lands.

**Acceptance Scenarios**:

1. **Given** a lore entry the Game Master may edit, **When** they generate
   from its cover slot and accept, **Then** the entry has a new lore image
   and it is the cover.
2. **Given** the world's settings, **When** they generate for the header and
   accept, **Then** the world's header is the generated picture.
3. **Given** a scene not in play, **When** they generate a background and
   accept, **Then** the scene's background is the picture, edges walled as
   the app does by default for a new background.
4. **Given** the scene in play, **When** accepting would set its background,
   **Then** it is refused as setting a background on a scene in play is
   (spec 107 FR-033, spec 111), and the candidate stays to be used elsewhere
   or discarded.

---

### User Story 3 - A Game Master's assistant generates the five deities (Priority: P1)

The owner asks their assistant: "Give each of the five primordial deities a
portrait and a cover for their lore entry." The assistant, connected as the
Game Master with the image-generation permission ticked, starts a
generation for the first deity's portrait, waits on the job, accepts it, and
moves on; for each lore cover it accepts the candidate and sets it as the
entry's cover with the existing imagery tool. When the instance answers that
the generator is busy, the assistant waits the time the answer gives and
tries again rather than starting five at once.

**Why this priority**: it is the owner's immediate use, and the MCP is how
they work with their world.

**Independent Test**: through the MCP executor, `generateImage` for a lore
entry, `imageGenerationJob` with a wait until it is finished,
`acceptGeneratedImage`, then `setLoreEntryImagery` with the returned id: the
entry has a generated cover with provenance naming the assistant's
connection.

**Acceptance Scenarios**:

1. **Given** a Game Master connection with the image-generation permission,
   **When** the assistant calls generate, **Then** it gets a job id at once,
   and a call to read the job with a wait returns when the job changes state
   or the wait (at most 25 seconds) ends.
2. **Given** a finished job, **When** the assistant accepts it, **Then** it
   gets back the new image's id (and, for a lore or scene image, is told
   which tool attaches it); for an actor's or the world's role the role is
   set.
3. **Given** a connection without the image-generation permission, or a
   player's or character connection, **Then** the generate tool is not
   offered to it and a direct call is refused.
4. **Given** the instance is at its limit of generations in flight, **When**
   the assistant asks for another, **Then** it is refused at once with the
   number of seconds after which trying again is reasonable, and nothing is
   queued.

---

### User Story 4 - Anyone allowed can see how a picture was made (Priority: P2)

On any generated image, the Game Master can open "How this was made": the
description, the excluded terms, the model or workflow the instance used,
the seed, who asked for it (and through which assistant, if one did) and
when. They can start a new generation from that description to make a
variation.

**Why this priority**: provenance is required, but the feature is usable
before its display is.

**Independent Test**: accept a generated image; the image's provenance
answers with every field; an uploaded image answers none.

**Acceptance Scenarios**:

1. **Given** a generated image, **When** the Game Master opens its details,
   **Then** they see the description, model, seed, size, requester and time.
2. **Given** an uploaded image, **Then** it has no generation record and no
   mark.
3. **Given** a player who may see the image, **Then** what they see follows
   FR-018.
4. **Given** a world copied from one with generated images, **Then** the
   copies keep their provenance, naming the original requester by name.

---

### User Story 5 - The operator connects, limits and watches a generator (Priority: P2)

The owner switches the feature on for vtt-dev from the instance settings,
names the generator's address (their workstation's ComfyUI, reached through
a tunnel), the workflow file and the model label, and leaves the default
limits. The settings page shows whether the generator answers right now and
whether the workflow loaded. When the workstation is off, Game Masters who
try to generate are told the generator is not reachable, and nothing is
half-written. The admin portal lists recent generations (who, which world,
when, outcome) so the operator can answer a report.

**Why this priority**: an instance needs this to turn the feature on at all,
but on vtt-dev the owner can set it through the environment before the
settings page shows status.

**Independent Test**: with the generator address pointing at nothing, a
Game Master's generate is refused as unreachable within a few seconds and no
job, candidate or image exists afterwards; the settings page shows the
generator as not reachable.

**Acceptance Scenarios**:

1. **Given** the flag is on but no generator is configured, **Then** the
   Generate choice is absent and the server refuses with "no generator is
   configured".
2. **Given** a configured generator that does not answer, **When** a Game
   Master generates, **Then** the refusal says the generator is not
   reachable right now, within 5 seconds, and nothing is stored or counted
   against them.
3. **Given** a generator that dies mid-job, **Then** the job ends as failed
   with that reason, nothing is stored, and the attempt does not count
   against the person's daily limit.
4. **Given** a generator slower than the instance's timeout (default 180
   seconds), **Then** the job ends as timed out, the generator is told to
   stop that run, and nothing is stored.
5. **Given** a workflow file that lacks the prompt placeholder, **Then** the
   settings page says so and generation is refused until it is fixed.

### Edge Cases

- **World play paused**: generating for a target in a paused world is
  refused as an upload to it would be; a job finishing while the world is
  paused keeps its candidate, and accepting is refused until the pause ends
  (or the candidate expires).
- **Rights lost mid-job**: the Game Master is demoted, or the target is
  deleted, while the job runs. The job finishes, but accepting re-checks
  rights at that moment and is refused; the candidate expires.
- **A player's own character**: a Game Master may generate a portrait for a
  player's character, because they may change its imagery. The player cannot
  generate for it, even where the world lets players upload their own art.
- **Two tabs**: the same Game Master starts a job in one tab and another in a
  second. The second is refused while their in-flight limit is reached; both
  tabs show the running job.
- **Server restart mid-job**: the job ends as interrupted, does not count
  against the person, and the generator is told to stop that run when the
  server can still reach it.
- **The description is empty, too long (over 2 000 characters), or contains
  a term the operator refused**: refused before anything reaches the
  generator, and not counted.
- **The generator returns something that is not an image, or an image over
  the target's size limit**: the job fails with "the generator returned
  something unusable"; nothing is stored.
- **A shared ComfyUI**: the owner uses the same ComfyUI for other work.
  Cancelling a ThunderForge job never stops a run ThunderForge did not start.
- **Account deletion**: deleting the requester's account keeps the images
  (they belong to the world) and their provenance, with "requested by" shown
  as a deleted account; un-accepted candidates are deleted with the account.
- **The flag is switched off mid-job**: running jobs finish, their
  candidates can still be accepted for their 24 hours, and no new job starts.

## Requirements *(mandatory)*

### Functional Requirements

**Who may generate**

- **FR-001**: Only a person who is a Game Master of the target's world, and
  who may write the target's image (as its upload checks), MAY generate an
  image for it. Players MUST NOT be able to generate, for any target,
  including their own character.
- **FR-002**: Generation MUST be refused for a target whose world's play is
  paused, exactly as an upload to that target is refused.
- **FR-003**: Generation MUST only ever start from an explicit request by a
  Game Master or their assistant for one named target. Nothing in the
  product MAY start a generation on its own.

**Switching it on and configuring it**

- **FR-004**: Image generation MUST be behind an instance feature flag that
  defaults to off, changeable at runtime from the instance settings (and
  overridable by the environment) as every other feature flag is.
- **FR-005**: The operator MUST be able to set, without a rebuild: which
  generator kind is used, its address, its credential (write-only: stored encrypted and
  shown only as set or not set), the workflow it runs, the model label
  shown in provenance, the job timeout, and the limits in FR-011.
- **FR-006**: The instance settings MUST show whether the configured
  generator answers now and whether its workflow is usable, with the reason
  when it is not.

**The job**

- **FR-007**: Asking to generate MUST answer at once with a job (or a
  refusal), never hold the request open until the picture is made.
- **FR-008**: A job MUST move through *queued at the generator*, *running*,
  and one end: *finished*, *failed* (with a reason), *timed out*,
  *cancelled* or *interrupted*. Whoever started it MUST be able to follow it
  live in the app and read it (with a wait of up to 25 seconds) through the
  MCP.
- **FR-009**: Whoever started a job MUST be able to cancel it; the generator
  MUST be told to stop that run, and only that run.
- **FR-010**: A finished job MUST produce a candidate that only its
  requester can see, and the target MUST NOT change until the candidate is
  accepted. Accepting MUST put the image where the target's upload puts it,
  re-checking rights, the pause and the target's limits at that moment. An
  un-accepted candidate MUST be deleted after 24 hours.
  [NEEDS CLARIFICATION Q1: does a finished generation change its target
  straight away, or wait for acceptance?
  (A) **Candidate, then accept** (written here): nothing on a character or
  world changes until the Game Master has seen the picture; one extra step
  (and one extra tool call for an assistant); candidates need storage and a
  24-hour sweep.
  (B) **As an upload does**: a finished job is an upload to the target.
  Lore and scene images land unattached (then set as usual), but an actor's
  portrait or the world's header is replaced the moment the generator
  finishes, before anyone has looked. Fewer steps, no candidate storage.
  (C) **Accept for roles only**: lore and scene images land as images
  straight away (they are not shown until set); actor and world roles wait
  for acceptance. Least extra steps, two behaviours to explain.
  Recommendation: **A**. A generated picture is a guess until a person has
  looked at it, and B lets an unseen guess replace a character's portrait in
  front of the table.]
- **FR-011**: The instance MUST refuse, at once and without queuing, a
  generation that would exceed: generations in flight on the instance
  (default 1), in flight per person (default 1), per person per day
  (default 40), or per instance per day (default 300). A refusal for being
  busy MUST say after how many seconds trying again is reasonable. Refusals,
  and jobs that fail through no fault of the person, MUST NOT count against
  daily limits.
- **FR-012**: If the generator cannot be reached when a generation is
  asked for, the request MUST be refused within 5 seconds as "not reachable
  right now", and no job, candidate or image MAY be stored.
- **FR-013**: A job that fails, times out, is cancelled or is interrupted
  MUST leave nothing stored but its record.
- **FR-014**: The description MUST be 1 to 2 000 characters; an optional
  "leave out" description up to 1 000. The operator MAY list refused terms;
  a description containing one MUST be refused before reaching the
  generator.
- **FR-015**: The Game Master MUST be able to choose the picture's shape from
  a small set (square, portrait, landscape, wide), defaulted by the target
  (portrait for a portrait, square for token art, wide for a lore cover or
  world header, landscape for a scene), and MAY give a seed to repeat a
  result.
- **FR-016**: The generated picture MUST go through the same checks and
  conversion as an upload to the same target (format, size, transcoding,
  metadata stripping) before it can be accepted.

**Provenance**

- **FR-017**: Every accepted generated image MUST carry a record of: the
  description and "leave out" description, the generator kind, the model
  label and a fingerprint of the workflow, the seed and size, who asked for
  it, through which assistant connection if any, and when. The record MUST
  survive the image being copied with its world, and outlive the
  requester's account (shown as a deleted account).
- **FR-018**: Whoever may see a generated image MUST be able to see that it
  was generated, with the same visibility as the image; the description and
  the rest of the record are shown to those who may edit the target.
  [NEEDS CLARIFICATION Q3: do players see that an image was generated?
  (A) **A mark, not the record** (written here): players see a small
  "Generated" mark on the image; Game Masters see the full record. Matches
  how `aiAssisted` already shows on content to everyone who can see it
  (spec 107).
  (B) **Nothing for players**: the mark and record are the Game Master's;
  the table sees only a picture. Keeps immersion; breaks with spec 107's
  "the tag goes where the content goes".
  (C) **A per-world choice**, defaulting to A: one more setting for each
  Game Master to understand.
  Recommendation: **A**, for consistency with `aiAssisted` and because
  players are owed honesty about what is machine-made at their table; the
  description stays the Game Master's, since it may name secrets.]
- **FR-019**: An uploaded image MUST NOT carry a generation record or mark.

**Assistants (MCP)**

- **FR-020**: Assistants MUST reach generation through tools generated from
  the GraphQL schema like every other tool: generate (returns the job), read
  a job (with a bounded wait), cancel, accept (returns the image) and
  discard. Lore and scene images are then attached with the existing tools
  (`setLoreEntryImagery`, `setSceneBackground`).
- **FR-021**: Generation MUST be its own assistant permission ("generate
  images for your worlds; uses the instance's generator"), not folded into
  an existing one, and only a Game Master connection MAY hold it. Each tool's
  description MUST give the whole flow, including waiting on a busy answer
  rather than retrying at once.

**Models and moderation**

- **FR-022**: The model MUST be configuration, not code: the project ships a
  default generator workflow file, which the operator may swap for their own,
  and MUST NOT ship model weights. The operator guide MUST list reasonable
  models with their licence terms, so an operator who may run commercially
  can choose, and MUST say why some are not defaults.
  [NEEDS CLARIFICATION Q2: which model does the shipped default workflow
  use? (Licences as on each model's card, 2026-12-17; research R9.)
  (A) **FLUX.1 [schnell]** (Apache 2.0): no field-of-use limits or revenue
  threshold; fast, fits one 24 GB card at fp8.
  (B) **Qwen-Image** (Apache 2.0) or **HiDream-I1** (MIT, but its Llama 3.1
  text encoder brings the Llama licence's terms): higher quality, stronger
  prompt adherence (Qwen also renders text), but tight on 24 GB and slower.
  (C) **SDXL 1.0** (CreativeML Open RAIL++-M: commercial use with use-based
  restrictions passed to users): the light option with the largest
  fantasy-art fine-tune ecosystem, each fine-tune under its own licence.
  Not offered as defaults: FLUX.1 [dev] and FLUX.2 [dev] (non-commercial
  licences) and Stable Diffusion 3.5 (Stability Community License, free only
  under USD 1M annual revenue).
  Recommendation: **A** as the shipped default; B documented as the
  higher-quality permissive swaps and C as the light option.]
- **FR-023**: Generated images MUST fall under the instance's existing
  notice-and-takedown handling exactly as uploads to the same target do (a
  notice against the target covers its images), and an
  administrator MUST be able to list recent generations (requester, world,
  target kind, time, outcome) and read a generation's description when
  answering a report.

**Telemetry**

- **FR-024**: Generation MUST report counts, outcomes, refusal reasons,
  durations and jobs in flight through the instance's telemetry, and MUST
  NOT send any description, seed, generator address or id to the project's
  collector.

### Key Entities

- **Image generation job**: one request to generate one picture for one
  target. Holds the target (kind, id, role), the requester and assistant
  connection, the description, "leave out" description, shape, seed, the
  generator kind and model label and workflow fingerprint, its state and
  reason, timestamps, the candidate (until accepted or expired) and, once
  accepted, the image it became. It is the image's provenance record.
- **Generated-image candidate**: the picture a finished job produced, visible
  only to its requester, held for 24 hours.
- **Generator**: what the operator configured: kind (ComfyUI first), address,
  credential, workflow, model label, timeout, limits. One per instance.

## Success Criteria *(mandatory)*

- **SC-001**: A Game Master goes from choosing Generate to a picture on
  their character's sheet in under two minutes on the reference hardware
  (one 24 GB consumer GPU), of which their own effort is one description
  and two clicks.
- **SC-002**: An assistant gives five characters a portrait and five lore
  entries a cover with no image bytes in the conversation, in at most four
  tool calls per picture when the generator is free.
- **SC-003**: With the generator unreachable, 100% of generation requests
  are refused within 5 seconds and leave nothing stored.
- **SC-004**: Under twice the instance's in-flight limit of simultaneous
  requests, every request beyond the limit is refused at once; none waits
  and the rest of the app stays responsive.
- **SC-005**: Every generated image on the instance has a provenance record,
  and no uploaded image has one.
- **SC-006**: No player, and no connection without the permission, can start
  a generation (proved by tests for each target kind).

## Assumptions

- The generator is self-hosted by the operator (Self-hosted first). On
  vtt-dev it is the owner's workstation ComfyUI, reached through a tunnel,
  and is often off; the feature must be pleasant when it is.
- One picture per job. Comparing options is "Try again", which keeps limits
  simple and the GPU's memory use predictable.
- Candidates are kept 24 hours; job records are kept as long as the image
  they became, and 30 days otherwise.
- The Game Master's assistant uses its Game Master connection, as in specs
  110 and 111.
- Accepting into scene and world targets depends on spec 111's shared upload
  paths and `setSceneBackground` for the assistant flow; the web app's flow
  does not wait on spec 111.
- Accepting a picture through an assistant does not mark the target's text
  as AI-assisted (spec 107's tag is about written content); the picture's
  own record names the assistant.
- Copyright in generated images is not decided here; the operator guide says
  that the law varies and that the operator's moderation applies.

## Dependencies

- Spec 108 (lore images, covers, leads); spec 044 (actor imagery rights);
  spec 107 (MCP from GraphQL, `aiAssisted`, Game Master connections); specs
  110/111 (upload tickets, shared upload implementations, scene background
  tool); spec 015/052 (reports, notice-and-takedown); spec 086 (telemetry
  policy).
