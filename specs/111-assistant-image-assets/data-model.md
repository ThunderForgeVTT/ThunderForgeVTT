# Data Model: An Assistant Manages a World's Images

## Image upload ticket (`image_upload_tickets`)

Spec 110's `lore_image_upload_tickets`, renamed and widened by migration
`202612171000010000_image_upload_tickets`.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID PK | The ticket's own id; never the secret. |
| `token_hash` | BYTEA UNIQUE | SHA-256 of the 32-byte secret in the URL. |
| `user_id` | UUID → `users` (cascade) | Whose rights the upload runs with. |
| `target_kind` | TEXT, check `lore`/`actor`/`world`/`scene` | Spec 110's rows are `lore`. |
| `target_id` | UUID | Was `lore_entry_id`; no foreign key (one column names four tables). |
| `role` | TEXT NULL | Actor: `portrait`/`token`. World: `icon`/`header`/`background`/`map`. Scene: `background`/`pasted`. Lore: NULL. |
| `as_admin` | BOOLEAN | Issued with administrator rights; honoured only while still one. |
| `connection_id` | UUID NULL → `assistant_connections` (cascade) | Ending it ends the ticket. |
| `expires_at` | TIMESTAMPTZ | Issued + 10 minutes. |
| `used_at` | TIMESTAMPTZ NULL | Set by a claim; cleared by a refused upload. |
| `asset_id` | UUID NULL | The image stored (lore asset, actor image asset, world image, canvas asset); no foreign key. |
| `created_at` | TIMESTAMPTZ | |

### States

```text
issued ──claim──▶ claimed ──stored──▶ used (asset_id set)
   ▲                 │
   └────refused──────┘   (release: used_at cleared)
issued ──10 min / connection ended──▶ dead (410)
```

## Existing entities read or changed

- `world_lore_image_assets`: listed by `loreEntryImages`; a row is deleted
  by `removeLoreImage` (entry `cover_asset_id`/`lead_asset_id` are set
  NULL by their foreign keys).
- `world_actor_images`: listed by `actorImages`; upserted by an actor
  ticket; deleted by `removeActorImage`.
- `world_images`: read by `worldImages`; replaced by a world ticket; deleted
  by `removeWorldImage` (with its objects).
- `canvas_image_assets`: listed by `sceneImages`; inserted by a scene ticket;
  never deleted here.
- `scene_levels` / `scenes`: the entry level's `background_asset_id` set or
  cleared by `setSceneBackground` / `clearSceneBackground`.
