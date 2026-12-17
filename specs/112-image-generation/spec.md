# Feature Specification: A Game Master Generates an Image

**Feature Branch**: `112-image-generation`

**Created**: 2026-12-17

**Status**: Draft (revised 2026-12-17 after the owner's answers)

**Input**: Owner decision, 2026-12-17: "ThunderForge gains image generation
as a server feature: a Game Master (in the web UI) or their AI assistant
(through the MCP) can generate an image from a prompt and get it as an
ordinary image asset for a lore entry, an actor (portrait/token art), the
world, or a scene, then attach it as they would an upload." Immediate use:
portraits and covers for the five primordial deities of the owner's world.
Revised the same day: "my system that runs thunderforge doesnt have a gpu
could we run image gen locally instead build it into the repo of
thunderforge pick something that fits my gpu".

## Overview

Spec 108 gave lore entries covers and lead images; spec 044 gave characters
portraits and token art; worlds have an icon, header, background and map;
scenes have backgrounds. Every one of those pictures arrives today as an
upload, and specs 110 and 111 let an assistant upload them too. A Game
Master who has no picture to upload has to leave ThunderForge, find or make
one, and come back.

This feature lets ThunderForge make the picture **on the Game Master's own
graphics card**. The server that runs ThunderForge needs no GPU (the owner's
does not have one). Instead, the ThunderForge repository ships an **image
worker**: a small program the Game Master runs on their own machine beside a
packaged image generator (ComfyUI) and a pinned, freely licensed model sized
for a 24 GB consumer card. The worker connects out to the ThunderForge
server, as a browser does, so it needs no tunnel and works behind a home
router. It picks up the pictures its owner asked for, makes them locally,
and sends each back.

A Game Master then picks **Generate** beside **Upload** wherever an image is
chosen, describes the picture, waits a few seconds to a minute, looks at the
result and uses it, tries again, or throws it away. Their assistant can do
the same through the MCP. When no worker is connected, Generate says so at
once; nothing waits for one. A picture that is used becomes an ordinary
image of its target: seen by exactly who sees the target, served, copied,
taken down and removed like any upload. It also carries a record of how it
was made.

**The stance this feature holds**: AI may assist a human Game Master; it
never replaces one. Generation is something a Game Master asks for, one
picture at a time, for something they may already change, and they decide
whether each picture is used. Nothing generates on its own, on a schedule,
in reaction to play, or for a player.

**Out of scope**: generating maps with walls and lights, image editing
(inpainting, upscaling, variations of an uploaded image), generating text,
players generating anything, a generator run inside the server or the
cluster, and any hosted generator the project runs for operators.

## Clarifications

### Session 2026-12-17

- Q: Does a finished generation change its target straight away, or wait
  for the Game Master to accept it? → A: **Candidate, then accept.**
  Nothing on the target changes until the Game Master has seen the picture
  and chosen to use it (FR-011).
- Q: Do players see that an image was generated? → A: **A mark, not the
  record.** Everyone who may see the image sees that it was generated; the
  description and the rest of the record are for those who may edit the
  target (FR-020).
- Q: Which model does the default use? → A: The owner asked for generation
  to run locally, built into the repository, on a model that fits their
  GPU (RTX 3090 Ti, 24 GB), because the server has none. So: a worker in
  the repository, run on the Game Master's machine, with **FLUX.1
  [schnell]** (Apache 2.0) at fp8 as the pinned default and Qwen-Image
  (Apache 2.0, fp8) documented as the higher-quality swap for 24 GB cards
  (FR-024).

### Open

- **QW1** (FR-005): who may connect a worker, and whose pictures does it
  make?
- **QW2** (FR-027): does the worker send telemetry of its own?

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A Game Master generates a portrait for a character (Priority: P1)

The Game Master's worker is running on their desktop. They open Ser Anwen's
sheet, pick her portrait, and choose **Generate** beside **Upload**. They
describe her ("a weathered knight of the Ember Vow, grey braid, scarred
cheek, oil painting"), keep the portrait shape the portrait slot suggests,
and press Generate. The dialog shows that the picture is being made and how
long it has taken. Some seconds later the picture appears in the dialog.
They choose **Use this**, and Ser Anwen has her portrait everywhere a
portrait shows. Had they disliked it, **Try again** would make another from
the same description, and **Discard** would close the dialog with nothing
changed.

**Why this priority**: it is the whole feature end to end on the target the
owner needs first, and proves the worker, the job, the limits, the accept
step and the provenance on one target.

**Independent Test**: with a test worker connected (one that returns a
fixed picture) and the flag on, a Game Master generates a portrait for an
actor, sees the candidate, accepts it, and the actor's portrait is that
picture with a provenance record; with the flag off, the Generate choice is
absent and the server refuses the call.

**Acceptance Scenarios**:

1. **Given** the flag is on and the Game Master's worker is connected,
   **When** they choose Generate for an actor's portrait and submit a
   description, **Then** a job starts and the dialog shows it working within
   a second.
2. **Given** a running job, **When** the worker sends the picture back,
   **Then** it appears in the dialog without a refresh, and the actor is
   unchanged until the Game Master accepts it.
3. **Given** a finished candidate, **When** the Game Master chooses **Use
   this**, **Then** the actor's portrait becomes that picture exactly as an
   upload to the portrait would, and every client watching the actor sees
   it.
4. **Given** a finished candidate, **When** the Game Master chooses
   **Discard** or does nothing for 24 hours, **Then** nothing about the
   actor changed and the candidate is gone.
5. **Given** a running job, **When** the Game Master cancels it, **Then**
   the worker is told to stop within a few seconds, and nothing is stored.
6. **Given** the flag is off, **Then** no Generate choice appears anywhere,
   and a direct call is refused with a sentence saying an administrator can
   switch it on.

---

### User Story 2 - The same for lore, the world and scenes (Priority: P1)

The Game Master generates a cover for the lore entry *Vaelith, the First
Flame*, a header for the world, and a background for the Crypt scene. Each
Generate dialog suggests the shape that target shows best (wide for a cover
or header, landscape for a scene, square for token art), and accepting puts
the picture where an upload would go; opened from the cover slot, it is the
cover at once.

**Why this priority**: the owner's immediate use needs lore covers as much
as portraits, and the promise is "wherever an image is chosen".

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
   the app does by default.
4. **Given** the scene in play, **When** accepting would set its background,
   **Then** it is refused as setting a background on a scene in play is
   (spec 107 FR-033, spec 111), and the candidate stays to be discarded or
   used once the scene is no longer in play.

---

### User Story 3 - A Game Master's assistant generates the five deities (Priority: P1)

The owner asks their assistant: "Give each of the five primordial deities a
portrait and a cover for their lore entry." The assistant, connected as the
Game Master with the image-generation permission ticked, starts a
generation for the first deity's portrait, waits on the job, accepts it, and
moves on; for each lore cover it accepts the candidate and sets it as the
cover. When the answer is that the generator is busy, it waits the time the
answer gives rather than starting five at once.

**Why this priority**: it is the owner's immediate use, and the MCP is how
they work with their world.

**Independent Test**: through the MCP executor with a test worker
connected: generate for a lore entry, read the job with a wait until it is
finished, accept, set the cover: the entry has a generated cover whose
record names the assistant's connection.

**Acceptance Scenarios**:

1. **Given** a Game Master connection with the image-generation permission,
   **When** the assistant calls generate, **Then** it gets a job at once,
   and reading the job with a wait returns when the job changes state or
   the wait (at most 25 seconds) ends.
2. **Given** a finished job, **When** the assistant accepts it, **Then** it
   gets back the new image's id and whether it is already in place; if not,
   the answer names the tool that attaches it.
3. **Given** a connection without the permission, or a player's or
   character connection, **Then** the generate tool is not offered and a
   direct call is refused.
4. **Given** the worker is already making a picture, **When** the assistant
   asks for another, **Then** it is refused at once with the number of
   seconds after which trying again is reasonable, and nothing is queued.

---

### User Story 4 - A Game Master sets up a worker on their own machine (Priority: P1)

The owner opens their account's settings, creates a worker key named
"desktop", and copies it (it is shown once). On their desktop, from a
checkout of the repository, they run the model download, which fetches the
pinned FLUX.1 [schnell] files and checks them, then start the packaged
generator and the worker with the key and their instance's address. The
settings page shows "desktop: connected" and the model it reported. They
generate a picture. When they shut the desktop down, the page shows the
worker as last seen at that time, and Generate says no image generator is
connected.

**Why this priority**: without a worker nothing generates; this is the
owner's path to the five deities on vtt-dev.

**Independent Test**: create a key, start a worker against the test
generator with it, see it connected; revoke the key, and the worker is
refused on its next contact and shown as disconnected.

**Acceptance Scenarios**:

1. **Given** the flag is on, **When** a Game Master creates a worker key,
   **Then** it is shown once, stored only in a form that cannot be read
   back, and listed by name with when it was last used.
2. **Given** a running worker with a valid key, **Then** the settings page
   shows it connected within 5 seconds, with the model label it reported.
3. **Given** a revoked key, **When** the worker next contacts the server,
   **Then** it is refused, and any job it held ends as interrupted.
4. **Given** the worker is stopped, **Then** within 45 seconds it is shown
   as disconnected, and new requests are refused with "no image generator
   is connected".
5. **Given** the model download was interrupted or a file is corrupted,
   **When** it is run again, **Then** it resumes or re-fetches and refuses
   to finish with a file whose checksum does not match the pinned one.
6. **Given** the packaged generator is not running or cannot load its
   workflow, **When** the worker starts, **Then** it says what is wrong and
   does not report itself as connected.

---

### User Story 5 - Anyone allowed can see how a picture was made (Priority: P2)

On any generated image, the Game Master can open "How this was made": the
description, the excluded terms, the model the worker reported, the seed,
who asked for it (and through which assistant, if one did) and when. They
can start a new generation from that description. Players see that it was
generated, nothing more.

**Why this priority**: provenance is required, but the feature is usable
before its display is.

**Independent Test**: accept a generated image; its record answers with
every field for the Game Master and only "generated" for a player; an
uploaded image has neither.

**Acceptance Scenarios**:

1. **Given** a generated image, **When** the Game Master opens its details,
   **Then** they see the description, model, seed, size, requester and time.
2. **Given** a player who may see the image, **Then** they see a
   "Generated" mark and no description.
3. **Given** an uploaded image, **Then** it has no mark and no record.
4. **Given** a world copied from one with generated images, **Then** the
   copies keep their records, naming the original requester by name.

---

### User Story 6 - The operator switches it on and watches it (Priority: P2)

The owner, as the instance's administrator, switches the feature on in the
instance settings and leaves the default limits. The admin portal lists
recent generations (who, which world, when, outcome) and connected workers,
so the operator can answer a takedown notice or see that nothing is
connected.

**Why this priority**: needed to turn the feature on, but on vtt-dev the
flag can be set through the environment first.

**Independent Test**: flag off: no worker key can be created and every
operation is refused; flag on: the admin list shows a test generation.

**Acceptance Scenarios**:

1. **Given** the flag is switched off, **Then** connected workers are told
   there is no work and new keys cannot be made; existing candidates can
   still be accepted for their 24 hours.
2. **Given** generations have happened, **Then** the admin list shows them
   without the description, and an administrator can open one's record when
   answering a notice.

### Edge Cases

- **No worker connected**: refused at once with "no image generator is
  connected"; nothing is stored or counted.
- **The worker goes away mid-job** (machine sleeps, network drops): with no
  word from it for 30 seconds the job ends as interrupted, does not count
  against the person, and a late upload from that worker is refused.
- **The worker never picks the job up** (it was connected at admission but
  stopped just after): after 30 seconds unclaimed the job ends as
  interrupted, not counted.
- **The generator on the Game Master's machine fails** (out of memory,
  workflow error): the worker reports it; the job ends as failed with that
  reason, not counted.
- **Slower than the timeout** (default 180 seconds): the job ends as timed
  out, the worker is told to stop, nothing is stored.
- **World play paused**: generating for a target in a paused world is
  refused as an upload would be; a candidate finished during the pause can
  be accepted only once the pause ends (or it expires).
- **Rights lost mid-job**: accepting re-checks rights at that moment and is
  refused; the candidate expires.
- **A player's own character**: a Game Master may generate its portrait; the
  player cannot generate, even where players may upload their own art.
- **Two tabs**: the second request is refused while the person's in-flight
  limit is reached; both tabs show the running job.
- **Server restart mid-job**: the worker's next contact finds the job; if
  its word arrives within 30 seconds the job carries on, otherwise it ends
  as interrupted.
- **Description empty, too long (over 2 000 characters), or containing a
  term the operator refused**: refused before any worker sees it.
- **The worker sends something that is not an image, or is over the target's
  size limit**: refused at upload; the job fails as "unusable picture";
  nothing is stored.
- **A stolen worker key**: it can fetch the descriptions of its owner's
  pending jobs and send pictures back as candidates, nothing else; the
  owner revokes it from settings and the theft ends at its next contact. A
  candidate is never used without its requester accepting it.
- **Account deletion**: the person's worker keys are revoked, their
  candidates deleted; accepted images keep their record with the requester
  shown as a deleted account.

## Requirements *(mandatory)*

### Functional Requirements

**Who may generate**

- **FR-001**: Only a person who is a Game Master of the target's world, and
  who may write the target's image (as its upload checks), MAY generate an
  image for it. Players MUST NOT be able to generate, for any target.
- **FR-002**: Generation MUST be refused for a target whose world's play is
  paused, exactly as an upload to that target is refused.
- **FR-003**: Generation MUST only ever start from an explicit request by a
  Game Master or their assistant for one named target. Nothing in the
  product MAY start a generation on its own.

**Switching it on**

- **FR-004**: Image generation MUST be behind an instance feature flag that
  defaults to off, changeable at runtime from the instance settings (and
  overridable by the environment) as every other feature flag is. The
  operator MUST be able to set the job timeout and the per-person and
  per-instance limits in FR-012 without a rebuild; a worker's own capacity
  is set by whoever runs it.

**Workers**

- **FR-005**: Pictures MUST be made by an image worker run outside the
  server, which connects to the server with a worker key; the server MUST
  NOT run or call a generator itself. A key MUST be created in the app,
  shown once, stored only as a hash, named, listed with when it was last
  used and which model its worker reported, and revocable.
  [NEEDS CLARIFICATION QW1: who may connect a worker, and whose pictures
  does it make?
  (A) **Any Game Master, for their own requests only**: a Game Master's
  worker makes only the pictures that Game Master (or their assistant)
  asked for. Descriptions never reach anyone else's machine; each Game
  Master brings their own GPU; a Game Master without one cannot generate.
  (B) **The instance administrator, for everyone**: one worker (or a few)
  serves every Game Master on the instance. Suits a future GPU node in the
  cluster; every Game Master's descriptions reach the administrator's
  machine, and the administrator's GPU carries everyone's load.
  (C) **Both**: a Game Master's own worker takes their requests first; an
  administrator's shared worker takes the rest. Most flexible; two kinds of
  key, a routing rule and two privacy stories to explain.
  Recommendation: **A** for this feature. It is the owner's case exactly
  (owner, Game Master and GPU in one person), keeps every description on
  the requester's own machine, and leaves B as an addition when a GPU node
  exists.]
- **FR-006**: The worker MUST connect outward to the server (no inbound
  connection to the Game Master's machine, no tunnel), so it works behind a
  home router, and MUST learn of new jobs within a second of their
  admission and of a cancellation within 5 seconds.
- **FR-007**: The repository MUST ship, for a Game Master's machine with an
  NVIDIA GPU: the worker; a packaged generator (ComfyUI) started with one
  command, kept to the machine itself, never restarting on its own unless
  the person asks; the default workflow; and a download step that fetches
  the pinned model files and verifies each against a recorded checksum.
- **FR-008**: The worker MUST check at start that the generator answers and
  its workflow is usable, and MUST NOT report itself connected otherwise.

**The job**

- **FR-009**: Asking to generate MUST answer at once with a job, or a
  refusal; it MUST be refused at once with "no image generator is
  connected" when no worker that may take it is connected, and nothing MAY
  be stored or queued for a later worker.
- **FR-010**: A job MUST move through *waiting for the worker*, *running*,
  and one end: *finished*, *failed* (with a reason), *timed out*,
  *cancelled* or *interrupted*. Its requester MUST be able to follow it
  live in the app and read it (with a wait of up to 25 seconds) through the
  MCP. A job not taken by a worker within 30 seconds, or whose worker is
  silent for 30 seconds, MUST end as interrupted.
- **FR-011**: A finished job MUST produce a candidate that only its
  requester can see, and the target MUST NOT change until the candidate is
  accepted. Accepting MUST put the image where the target's upload puts it,
  re-checking rights, the pause and the target's limits at that moment. An
  un-accepted candidate MUST be deleted after 24 hours. Whoever started a
  job MUST be able to cancel it, and discard its candidate.
- **FR-012**: The instance MUST refuse, at once and without queuing, a
  generation that would exceed: jobs in flight per worker (default 1), per
  person (default 1), per person per day (default 40), or per instance per
  day (default 300). A refusal for being busy MUST say after how many
  seconds trying again is reasonable. Refusals, and jobs that end through no
  fault of the person (worker failure, interruption, timeout), MUST NOT
  count against daily limits.
- **FR-013**: A job that fails, times out, is cancelled or is interrupted
  MUST leave nothing stored but its record, and nothing a worker sends for
  it afterwards MAY be stored.
- **FR-014**: The description MUST be 1 to 2 000 characters; an optional
  "leave out" description up to 1 000. The operator MAY list refused terms;
  a description containing one MUST be refused before any worker sees it.
- **FR-015**: The Game Master MUST be able to choose the picture's shape from
  a small set (square, portrait, landscape, wide), defaulted by the target,
  and MAY give a seed to repeat a result.
- **FR-016**: The picture a worker sends MUST go through the same checks and
  conversion as an upload to the same target (format, size, transcoding,
  metadata stripping) before it becomes a candidate.
- **FR-017**: A worker key MUST let its holder do nothing but take its
  owner's jobs, report on them and send their pictures back; it MUST NOT
  read or change anything else.

**Provenance**

- **FR-018**: Every accepted generated image MUST carry a record of: the
  description and "leave out" description, the model label and workflow
  fingerprint the worker reported, the seed and size, the worker's name,
  who asked for it, through which assistant connection if any, and when.
- **FR-019**: The record MUST survive the image being copied with its world,
  and outlive the requester's account (shown as a deleted account).
- **FR-020**: Whoever may see a generated image MUST see that it was
  generated; the record MUST be shown only to those who may edit the target
  (and to an administrator answering a notice). An uploaded image MUST NOT
  carry a mark or record.

**Assistants (MCP)**

- **FR-021**: Assistants MUST reach generation through tools generated from
  the GraphQL schema: generate (returns the job), read a job (with a bounded
  wait), cancel, accept (returns the image) and discard. Lore and scene
  images not already in place are then attached with the existing tools.
- **FR-022**: Generation MUST be its own assistant permission, offered only
  to Game Master connections. Each tool's description MUST give the whole
  flow, including waiting on a busy answer rather than retrying at once.
  Worker keys are not assistant connections and MUST NOT reach any tool.

**Model and moderation**

- **FR-023**: The model MUST be configuration, not code: the worker runs a
  workflow file the Game Master may swap. The project MUST NOT redistribute
  model weights in the repository; the download step fetches them from
  their publisher's release.
- **FR-024**: The pinned default MUST be FLUX.1 [schnell] at fp8 (Apache
  2.0), sized to run on one 24 GB card. The guide MUST document Qwen-Image
  at fp8 (Apache 2.0) as the higher-quality swap for 24 GB cards, and list
  the models that are not defaults (FLUX.1/FLUX.2 [dev]: non-commercial;
  Stable Diffusion 3.5: revenue-capped; SDXL and its fine-tunes: their own
  licences) with why.
- **FR-025**: Generated images MUST fall under the instance's existing
  notice-and-takedown handling exactly as uploads to the same target do,
  and an administrator MUST be able to list recent generations (requester,
  world, target kind, time, outcome) and read a generation's record when
  answering a notice.

**Telemetry**

- **FR-026**: The server MUST report counts, outcomes, refusal reasons,
  durations, jobs in flight and workers connected through the instance's
  telemetry, and MUST NOT send any description, seed, key, address or id to
  the project's collector.
- **FR-027**: The worker's own telemetry MUST follow the answer to QW2.
  [NEEDS CLARIFICATION QW2: does the worker send telemetry of its own?
  Principle VII says every ThunderForge build ships with telemetry on.
  (A) **None of its own**: the worker reports each job's outcome and a
  bounded failure code to the server, which already counts them (FR-026);
  the worker sends nothing anywhere else. Recorded as a narrow, justified
  exception to Principle VII in the ADR.
  (B) **Principle VII in full**: on by default to the project's collector
  under its own service name, anonymous allow-list, the two switches, a
  startup disclosure; the telemetry gateway learns a new service.
  (C) **Off by default, redirectable**: the operator may point it at their
  own collector; nothing reaches the project's.
  Recommendation: **A**. Everything the project needs to see (which jobs
  fail, how, how long they take) already reaches it through the server, and
  a program on a Game Master's desktop phoning home on its own is the
  hardest default to justify to that Game Master.]

### Key Entities

- **Image generation job**: one request to generate one picture for one
  target. Holds the target (kind, id, role), the requester and assistant
  connection, the description, "leave out" description, shape, seed, state
  and reason, the worker that took it, what that worker reported (model
  label, workflow fingerprint, seed used), timestamps, the candidate (until
  accepted or expired) and, once accepted, the image it became. It is the
  image's provenance record.
- **Generated-image candidate**: the picture a finished job produced,
  visible only to its requester, held for 24 hours.
- **Image worker key**: a named credential a person creates for one worker;
  its last contact, the model label it reported, revoked or not.
- **Image worker**: the program on the Game Master's machine, with the
  packaged generator, the workflow and the pinned model files.

## Success Criteria *(mandatory)*

- **SC-001**: With their worker running, a Game Master goes from choosing
  Generate to a picture on their character's sheet in under two minutes on
  a 24 GB consumer GPU, of which their own effort is one description and
  two clicks.
- **SC-002**: A Game Master with a 24 GB NVIDIA GPU goes from a checkout of
  the repository to a connected worker in under 30 minutes, most of it the
  model download, following the guide alone.
- **SC-003**: An assistant gives five characters a portrait and five lore
  entries a cover with no image bytes in the conversation, in at most four
  tool calls per picture when the worker is free.
- **SC-004**: With no worker connected, 100% of generation requests are
  refused within a second and leave nothing stored.
- **SC-005**: Every generated image on the instance has a provenance record,
  and no uploaded image has one.
- **SC-006**: No player, no connection without the permission, and no worker
  key can start a generation or reach anything beyond its owner's jobs
  (proved by tests for each target kind and for the key).

## Assumptions

- The Game Master's machine has an NVIDIA GPU with 24 GB (the owner's RTX
  3090 Ti) and can run containers with GPU access (Linux with the NVIDIA
  container toolkit, or Windows with WSL 2). Smaller cards are not a goal of
  this feature; the guide says what to try.
- One picture per job. Comparing options is "Try again".
- Candidates are kept 24 hours; job records as long as the image they
  became, and 30 days otherwise.
- A worker key is created by a signed-in person in the app; the worker is
  not an assistant connection and goes through no consent page.
- Accepting a picture through an assistant does not mark the target's text
  as AI-assisted (spec 107's tag is about written content); the picture's
  own record names the assistant.
- Copyright in generated images is not decided here; the guide says the law
  varies and the operator's moderation applies.

## Dependencies

- **Spec 111 must land first**: the worker returns pictures through spec
  111's one-time image upload tickets (`image_upload_tickets`, `PUT
  /api/image-uploads/{ticket}`), extended with a ticket that stores a job's
  candidate; accepting into scene targets uses its `setSceneBackground`
  path.
- Spec 108 (lore images), spec 044 (actor imagery rights), spec 107 (MCP
  from GraphQL, Game Master connections, `aiAssisted`), spec 110 (tickets),
  specs 015/052 (notice-and-takedown), spec 086 (telemetry policy), spec 051
  (play pause).
