# Feature Specification: An Assistant Manages a World's Images

**Feature Branch**: `111-assistant-image-assets`

**Created**: 2026-12-17

**Status**: Draft

**Input**: "Upload and manage image assets for lore / chars / the works"
through the MCP.

## Overview

Spec 110 let an assistant put an image on a lore entry through an **upload
ticket**: a one-time URL the assistant `PUT`s the file's bytes to, so the
image never passes through the conversation. Every other picture in a world
is still out of an assistant's reach: a character's portrait and token art
(`uploadActorImage`), the world's own icon, header, background and map
(`uploadWorldImage`), and a scene's art (`uploadCanvasImage`). Nor can an
assistant see which images something already has, or take one away.

This feature generalises the ticket so one table and one route serve all
four, adds a request tool per target (so each tool's arguments are the ones
that target needs), and adds the reads, the set and the removals an
assistant needs to manage those images afterwards.

Out of scope: `applySheetImport` (a character sheet, not an image) and map
import from a `.dd2vtt` file (a scene with walls and lights, not an image).
Neither is a plain image asset; each stays an upload made in the app.

## Clarifications

### Session 2026-12-17

- Q: Should setting world and scene images be its own assistant permission? → A: Yes, a separate `scenery:write`; existing connections do not gain it.
- Q: Should a Game Master's character connection get upload links? → A: No; image uploads need the Game Master connection.
- Q: Does removing a lore or character image delete the stored file? → A: No; the record goes, the file stays, as actor images already do.
- Q: May scene images be deleted, and does a scene upload link check that the person can see the scene? → A: Scene images are only cleared as the background, and a scene link checks world membership and the pause, as the app's own scene upload does.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An assistant gives a character a portrait (Priority: P1)

A Game Master asks their assistant to use `ser-anwen.webp` as Ser Anwen's
portrait and `anwen-token.webp` as her token. The assistant asks for a
ticket per role, uploads each file, and the character has both pictures; a
second upload to the portrait role replaces it.

**Independent Test**: request an actor ticket for `portrait`, `PUT` a PNG;
the answer names the actor's portrait, and `actorImages` lists it.

**Acceptance Scenarios**:

1. **Given** an actor the caller may change the imagery of (spec 044 B6),
   **When** they request a ticket for `portrait` or `token`, **Then** they
   get a URL; any other role is refused at request.
2. **Given** a used actor ticket, **Then** the role holds the uploaded image,
   replacing any it had, exactly as `uploadActorImage` would.
3. **Given** a player whose world withdrew player art since the ticket was
   issued, **When** the ticket is used, **Then** `403` and nothing is stored.

### User Story 2 - An assistant dresses a world and its scenes (Priority: P1)

A Game Master asks their assistant to set the world's icon and header from
two files, and to put `crypt.webp` behind the Crypt scene. The assistant
asks for a world ticket per role and a scene ticket, uploads the files, and
sets the scene's background from the uploaded scene image.

**Independent Test**: request a world ticket for `ICON`, `PUT` a PNG,
`worldImages` lists the icon; request a scene ticket, `PUT` a PNG, call
`setSceneBackground` with the returned id, and the scene's background is it.

**Acceptance Scenarios**:

1. **Given** a world the caller runs, **When** they request a world ticket,
   **Then** they get a URL; anyone else is refused as `uploadWorldImage`
   refuses them.
2. **Given** a member of the scene's world, **When** they request a scene
   ticket, **Then** they get a URL, as `uploadCanvasImage` allows them.
3. **Given** a scene image of the same world, **When** the Game Master sets
   it as the scene's background, **Then** the scene's entry level shows it,
   with its edges walled as the app does by default.
4. **Given** the scene in play (the world's active scene while the world is
   in live play), **When** an assistant sets or clears its background,
   **Then** it is refused: a scene in play is the table's (spec 107
   FR-033).

### User Story 3 - An assistant tidies up images (Priority: P2)

With the delete permission, an assistant removes a character's token art, a
world's map image, a scene's background, or a lore image no longer used.

**Acceptance Scenarios**:

1. **Given** `content:delete`, **When** the assistant removes an actor's
   role or a world's role, **Then** it is gone, as in the app.
2. **Given** a lore image the entry's text still shows, **When** removal is
   asked for, **Then** it is refused, saying the text uses it.
3. **Given** a lore image used as the entry's cover or lead, **When** it is
   removed, **Then** the cover or lead is taken off with it.

### Edge Cases

- A ticket of any kind is refused at use exactly as its app upload would be
  at that moment: lost rights `403`, a paused world `409`, an unknown role
  `400`, too large `413` (25 MB for lore, actor and world images; 50 MB for
  scene images), not an image `415`, unreadable bytes `422`. None of these
  uses the ticket up.
- A target deleted after its ticket was issued: the upload is refused
  (`403`); nothing is stored.
- Spec 110's tickets and URLs keep working: `requestLoreImageUpload` is
  unchanged, and `/api/lore-image-uploads/{ticket}` takes any ticket.
- A Game Master's *character* connection is refused a ticket, as in spec
  110: its writes answer `{ id, written }` only, so the URL could not reach
  it. Game Masters use their Game Master connection.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: One ticket table, `image_upload_tickets` (spec 110's table,
  renamed), records a target kind (`lore`, `actor`, `world`, `scene`), the
  target's id and, for actor, world and scene tickets, the role or kind.
  Spec 110's rows stay valid as `lore` tickets.
- **FR-002**: Request tools, each returning `ImageUploadTicket { id, target,
  targetId, role, url, expiresAt }`, each refusing exactly as its upload
  mutation does (same permission, the pause):
  - `requestActorImageUpload(actorId, role)` (`characters:write`): `role` is
    `portrait` or `token`.
  - `requestWorldImageUpload(worldId, role: WorldImageRole)`
    (`scenery:write`).
  - `requestSceneImageUpload(sceneId, kind = BACKGROUND)`
    (`scenery:write`); the world is the scene's own.
  - `requestLoreImageUpload(loreEntryId)` (`lore:write`) is unchanged and
    issues a `lore` ticket in the same table.
- **FR-003**: `PUT /api/image-uploads/{ticket}` (and spec 110's path) takes
  the raw bytes with an `image/*` `Content-Type` and runs the target's own
  upload (`upload_lore_image_impl`, `upload_actor_image_impl`, the world
  image upload, `upload_canvas_image_impl`) as the person who asked, so
  rights, the pause, size and transcoding are re-checked at use. Success is
  `201` with `{ kind, id, url, ... }` naming the target; spec 110's lore
  answer keeps its fields.
- **FR-004**: Reads (`world:read`), each refusing what the caller may not
  see: `loreEntryImages(loreEntryId)`, `actorImages(actorId)`,
  `worldImages(worldId)`, `sceneImages(sceneId)` (each image's id, URLs,
  size, kind and whether it is the scene's background).
- **FR-005**: Set: `setSceneBackground(sceneId, assetId, wallEdges = true)`
  (`scenery:write`), the Game Master only, through the scene levels' own
  update. Lore covers and leads are set with `setLoreEntryImagery` (spec
  108); actor and world images are set by their upload, which replaces the
  role.
- **FR-006**: Removals, under `content:delete`: `removeActorImage` and
  `removeWorldImage` (existing mutations, now tools),
  `removeLoreImage(loreImageId)` and `clearSceneBackground(sceneId)` (new).
  Scene images themselves are not deleted: the same stored bytes may back
  pasted art on the board and other worlds' copies.
- **FR-007**: One new scope, `scenery:write`: "set your worlds' own images,
  and add art and backgrounds to scenes (never a scene in play)". No scope
  reached the world's or a scene's setup before; folding it into an
  existing one would hand it to connections whose people never ticked it.
  `content:delete`'s words add images.
- **FR-008**: Every request tool's description tells an assistant the whole
  flow: request, `curl -X PUT --data-binary @file -H 'Content-Type:
  image/webp' '<url>'`, then what to do with the returned id.
- **FR-009**: No resolver or route takes a second pool connection while
  holding one (spec 109 ADR).

### Key Entities

- **Image upload ticket** (`image_upload_tickets`): `id`, `token_hash`,
  `user_id`, `target_kind`, `target_id`, `role` (nullable), `as_admin`,
  `connection_id` (nullable), `expires_at`, `used_at`, `asset_id`,
  `created_at`.

## Success Criteria *(mandatory)*

- **SC-001**: An assistant gives a character a portrait in two calls, and a
  scene a background in three, none carrying the image's bytes.
- **SC-002**: Each kind's ticket is covered by a server test that stores an
  image through the route, and one that is refused at use.

## Assumptions

- The ticket's target has no foreign key: one column names four tables. A
  ticket lives ten minutes, and its upload re-checks the target anyway.
- `setSceneBackground` acts on the scene's entry level, which is the
  scene's board (spec 088); other levels' backgrounds stay in the app.
- A ticket upload is not tagged AI-assisted, as in spec 110: the request
  wrote nothing, and the route has no assistant call to tag.
- Removing a lore image leaves its stored bytes, as removing an actor image
  does; a world image's bytes are deleted, as the app already does.
