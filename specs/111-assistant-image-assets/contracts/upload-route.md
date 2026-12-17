# Contract: `PUT /api/image-uploads/{ticket}`

Also served at spec 110's `PUT /api/lore-image-uploads/{ticket}`, for any
ticket. New tickets' URLs use `/api/image-uploads/`.

**Request**: the image's raw bytes; `Content-Type: image/*`; no other
credential.

**Success** `201`, JSON, `kind` naming the target:

| `kind` | Fields |
|---|---|
| `lore` | `id`, `loreEntryId`, `url`, `thumbnailUrl`, `byteSize` (spec 110's, unchanged) |
| `actor` | `id` (the role's row), `actorId`, `role`, `assetId`, `url`, `thumbnailUrl` |
| `world` | `id`, `worldId`, `role`, `url`, `thumbUrl`, `width`, `height` |
| `scene` | `id` (use as `setSceneBackground`'s `assetId`), `sceneId`, `worldId`, `imageKind`, `url`, `width`, `height`, `byteSize` |

**Refusals** `{ code, message }`. The first three are about the ticket
itself; the rest leave it usable until it expires:

| Status | Code | When |
|---|---|---|
| 404 | `TICKET_UNKNOWN` | not a ticket (or someone else's: indistinguishable) |
| 410 | `TICKET_USED` | already stored an image |
| 410 | `TICKET_EXPIRED` | over 10 minutes, or its assistant connection ended |
| 400 | `BAD_REQUEST` | the target refuses what was asked (an unknown actor role) |
| 403 | `FORBIDDEN` | the person may no longer make this upload, or the target is gone |
| 409 | `WORLD_PLAY_PAUSED` | the world's play is paused |
| 413 | `TOO_LARGE` | over 25 MB (lore, actor, world) or 50 MB (scene) |
| 415 | `NOT_AN_IMAGE` | no `image/*` `Content-Type` |
| 422 | `UNREADABLE_IMAGE` | the bytes do not decode as an image |
