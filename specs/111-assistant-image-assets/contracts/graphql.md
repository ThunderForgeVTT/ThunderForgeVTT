# Contract: Tools (GraphQL fields tagged `@mcp`)

The source of truth is `apps/thunderforge/schema.graphql`; this lists what
spec 111 adds or tags.

## Types

```graphql
enum ImageUploadTarget { LORE_ENTRY ACTOR WORLD SCENE }

type ImageUploadTicket {
  id: UUID!                 # the ticket's id, not its secret
  target: ImageUploadTarget!
  targetId: UUID!
  role: String              # actor/world role, or scene image kind
  url: String!              # PUT the bytes here; whole on an assistant's call
  expiresAt: DateTime!
}

type SceneImage {
  id: UUID! sceneId: UUID! worldId: UUID!
  kind: GraphQLCanvasImageAssetKind!
  url: String! width: Int! height: Int! byteSize: Int! createdAt: NaiveDateTime!
  background: Boolean!      # the scene's background now
}
```

## Requests (each refuses as its upload mutation)

| Tool | Scope | Refuses as |
|---|---|---|
| `requestLoreImageUpload(loreEntryId)` → `LoreImageUploadTicket` | `lore:write` | `uploadLoreImage` (unchanged) |
| `requestActorImageUpload(actorId, role: String!)` → `ImageUploadTicket` | `characters:write` | `uploadActorImage` (role, spec 044 B6, pause) |
| `requestWorldImageUpload(worldId, role: WorldImageRole!)` → `ImageUploadTicket` | `scenery:write` | `uploadWorldImage` (runs the world, pause) |
| `requestSceneImageUpload(sceneId, kind = BACKGROUND)` → `ImageUploadTicket` | `scenery:write` | `uploadCanvasImage` for the scene's world (member, pause) |

## Reads (`world:read`)

| Tool | Refuses |
|---|---|
| `loreEntryImages(loreEntryId)` → `[GraphQLLoreImageAsset!]!` | an entry the caller may not see (hidden, no Viewer) |
| `actorImages(actorId)` → `[GraphQLActorImage!]!` | an actor the caller may not see |
| `worldImages(worldId)` → `WorldImages!` | a world the caller may not see |
| `sceneImages(sceneId)` → `[SceneImage!]!` | a scene the caller may not see |

## Set

| Tool | Scope | Rule |
|---|---|---|
| `setSceneBackground(sceneId, assetId, wallEdges = true)` → `SceneImage!` | `scenery:write` | runs the world; not paused; not the scene in play (`SCENE_IN_PLAY`); image of the same world |

Lore covers and leads: `setLoreEntryImagery` (spec 108, unchanged).

## Removals (`content:delete`)

| Tool | Rule |
|---|---|
| `removeActorImage(actorId, role)` → `Boolean!` | existing mutation, now a tool |
| `removeWorldImage(worldId, role)` → `Boolean!` | existing mutation, now a tool |
| `removeLoreImage(loreImageId)` → `Boolean!` | may edit the entry; not paused; refused (`IMAGE_IN_USE`) while the entry's text shows it |
| `clearSceneBackground(sceneId)` → `Boolean!` | as `setSceneBackground`; `false` if none |

## Reach

`loreImageId` maps to its entry's world; `setSceneBackground`'s `assetId`
to its canvas asset's world. Every other id is a name reach already knew.
