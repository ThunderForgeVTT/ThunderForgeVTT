# Research: An Assistant Manages a World's Images

## R1. One ticket table, or one per target

- **Decision**: Rename spec 110's `lore_image_upload_tickets` to
  `image_upload_tickets`; replace `lore_entry_id` (a foreign key) with
  `target_kind` + `target_id` + `role`; drop the foreign key on `asset_id`.
- **Rationale**: One claim, one release, one route and one set of refusals
  serve all four targets. The foreign key's cascade bought little: a ticket
  lives ten minutes, and its upload re-checks the target, refusing a deleted
  one (`403`).
- **Alternatives**: four tables (four copies of the same code); one nullable
  foreign key per target with a check that exactly one is set (keeps
  cascades, but every new target is a migration of the ticket table).

## R2. Which scope each target's tools sit under

- **Decision**: Lore stays `lore:write`, actor images `characters:write`.
  World images, scene images and `setSceneBackground` get a new scope,
  `scenery:write`. Removals are `content:delete`, whose words now name
  images. Reads are `world:read`.
- **Rationale**: No existing scope reached a world's or a scene's setup
  (spec 107 kept it the Game Master's, "not in version 1"). Widening
  `lore:write`'s meaning would hand the world's look to every connection
  that already holds it, whose person never ticked that: the reason spec
  107 made `content:delete` its own scope.
- **Alternatives**: put them under `lore:write` (silently widens existing
  grants); a `world:write` scope (sounds like renaming worlds and their
  settings, which stay out of reach).

## R3. One request tool, or one per target

- **Decision**: One per target: `requestActorImageUpload(actorId, role)`,
  `requestWorldImageUpload(worldId, role: WorldImageRole)`,
  `requestSceneImageUpload(sceneId, kind = BACKGROUND)`; lore keeps its own.
- **Rationale**: Each tool's arguments are exactly what its target needs,
  its scope can differ, and the reach check reads each id by its usual name.
  A single `requestImageUpload(target, targetId, role)` would need a
  `targetId` reach cannot map without knowing the target.

## R4. What "set" means per target

- **Decision**: An actor's and a world's upload replaces the role, so the
  upload is the set. A lore image is set with spec 108's
  `setLoreEntryImagery`. A scene image is set with a new thin
  `setSceneBackground(sceneId, assetId, wallEdges = true)` that updates the
  scene's entry level through `scene_levels::update_level`.
- **Rationale**: The scene's board is its entry level (spec 088), and the
  existing update already checks the image is the world's, walls its edges
  and announces the change. `updateSceneLevel` itself stays untagged: it
  also renames, hides and resizes levels.

## R5. A scene in play

- **Decision**: `setSceneBackground` and `clearSceneBackground` refuse
  (`SCENE_IN_PLAY`) when the scene is the world's active scene and the world
  is in live play (a heartbeat within 45 s, spec 051).
- **Rationale**: Spec 107 FR-033: no scope runs the table. The active scene
  alone is too broad (every world's first scene is active by backfill), so
  only a scene being played right now is held back.

## R6. What a removal removes

- **Decision**: `removeActorImage` and `removeWorldImage` as they are
  (tagged). `removeLoreImage` deletes the row (a cover or lead it was is
  cleared by the foreign key), refused while the entry's text contains the
  image's id; its bytes stay, as an actor image's do.
  `clearSceneBackground` takes the background off; scene images themselves
  are never deleted.
- **Rationale**: A canvas object may be shared by content hash
  (`storage::dedupe`) and referenced by pasted art on the board, so deleting
  one is not a safe single-row delete.

## R7. Nested connections

- **Decision**: Every `authorize_*` takes and drops its own connections and
  is called holding none; the ticket is issued on a fresh one afterwards.
  The background change holds one connection for the gate and
  `update_level`, which takes none of its own.
- **Rationale**: spec 109 ADR (`docs/adrs/20261215-122-sqlx_cutover.md`).

## R8. A Game Master's character connection

- **Decision**: Unchanged from spec 110: the request tools declare no
  `writes`, so the reach check refuses them on a Game Master's character
  connection (`NotThisCharacter`); a player's character connection reaches
  them, bounded by what the player may do.
- **Rationale**: That connection's writes answer `{ id, written }` only,
  which would drop the URL. Open question for the owner: let ticket answers
  through, since a URL carries nothing a Game Master alone sees.
