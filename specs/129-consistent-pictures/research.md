# Research: spec 129

## R1. Generator and default model

**Decision**: `sd-server` (stable-diffusion.cpp) through `mbr-imagegen`'s
`SdServer`, running FLUX.2 [klein] 4B. ComfyUI stays behind
`IMAGEGEN_BACKEND=comfyui`, without references.
**Rationale**: the shared ComfyUI adapter refuses references; `SdServer`
takes them and its defaults (euler, 4 steps, guidance 1) are klein's.
`black-forest-labs/FLUX.2-klein-4B` is `apache-2.0` and not gated (checked
2026-12-24).
**Still to check before shipping**: the licences of the exact files pinned,
including the text encoder and VAE, and of the packaged server. T003 records
them; a file that is not free for commercial use blocks FR-040.
**Alternatives**: klein 9B (non-commercial licence); references through a
ComfyUI workflow (would keep our own adapter, against FR-041).

## R2. What stays in `thunderforge-imagegen`

**Decision**: `protocol.rs`, `worker.rs` and the test painter stay.
`comfyui.rs`, `workflow.rs` and our port types go, replaced by the shared
ones.
**Rationale**: the shared crate leaves worker loops to consumers. Its
`MemGenerator` paints a fixed 1x1 picture and records no references, so it
cannot test sizes or FR-012. Ours becomes an implementation of the shared
port. The shared `Workflow` strips entries starting with `_` and exposes
them as metadata, so `_thunderforge.negativePrompt` keeps working.

## R3. Reporting the capability

**Decision**: an optional `references` in the hello, `supported` or
`unsupported`, decoded leniently as spec 116's field is. Silence is shown as
"has not said" and treated as no.
**Rationale**: old workers must keep working (FR-043), and a reference must
never be dropped (FR-013), so unknown cannot mean "try it".

## R4. Picture format for the worker

**Decision**: pictures stay stored as WebP. The worker route converts to PNG
when asked, longest side at most 1344, through `resilience::blocking`.
**Rationale**: `mbr-imagegen` takes PNG or JPEG only. A second stored copy
would need its own copying, deletion and takedown.

## R5. Who writes the wording, and when

**Decision**: the server, once, when the job is asked for, with
`mbr-storyboard`: `Library::painting` for pictures, `Character::sheet_prompt`
for sheets, `Place::view_prompt` for views. The result is kept on the job as
`painted_prompt` and is what the worker gets; `prompt` stays the person's own
words. `look` and `light` are empty.
**Rationale**: fixed at ask, a later rename cannot change a waiting job. The
library orders pictures as characters then view, which is the order of the
job's rows.
**Consequences**: the library needs a short description per character
(FR-007). It also has shared words per place (`Place.looks`); we leave those
empty, which neither function refuses, because each view has its own words.
`painted_prompt` is never returned by GraphQL.

## R6. New target kinds, not new roles

**Decision**: `actor_sheet` (id is the actor) and `place_view` (id is the
view) are `TargetKind`s of their own, with asset kind `reference`.
**Rationale**: `world_actor_images` rows and `actor` jobs are read by many
paths players can see. A new kind makes each Rust `match` decide; a new role
would pass through unnoticed.

## R7. Live updates

**Decision**: changes to references write no world event. Screens refetch
after their own changes.
**Rationale**: world events reach players, and FR-020 names live updates. A
second editor sees a change on their next load, which is enough here. The
audit columns and versions keep the history.

## R8. Copies

**Decision**: one function, `picture_references::copy`, called from
`copy_actor_pg` and `copy_lore_pg`. A rescue (`rescue_actors`) always
carries. Every other path carries only if the copying person may change the
original.
**Rationale**: there is no whole-world copy in the code; the real paths are
collections, shared characters and rescue. Copying unconditionally would
hand a hidden character's sheet to anyone with a share code.
**Detail**: a copy is a new version row naming the same stored object. An
object is deleted only when no version names it. Copies are recorded with
`record_adoption`, so a takedown reaches them.

## R9. Replaced and removed references

**Decision**: replacing marks the old version superseded; its object is swept
once no waiting or running job uses it. Removing deletes the object at once
and keeps the row, marked removed, until its owner is deleted.
**Rationale**: a waiting job uses the version it was asked with (Edge Cases),
and records must still name versions.

## R10. Starting a sheet from the portrait

**Decision**: the portrait is recorded as the job's one reference, of kind
`portrait`, naming its asset. It needs a generator that can use references,
the same as any other.

## R11. The hidden-reference notice

**Decision**: the job says so (`hiddenReferences`), and accepting without
`confirmHidden: true` is refused with `HIDDEN_REFERENCES`. World and scene
pictures count as visible to players; sheets and views never do.
**Rationale**: FR-023 says the person or assistant must be told before
accepting. A notice alone can be missed by an assistant; a refusal that names
the way forward cannot. It is a confirmation, not a block.

## R12. Existing suites

**Decision**: the compose file defaults to `sd-server`; the key, its
environment variable and the worker's address do not change. ComfyUI sits
behind a compose profile. Nothing deletes a model file (FR-044).
