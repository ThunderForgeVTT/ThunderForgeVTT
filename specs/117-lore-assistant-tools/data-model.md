# Data Model: Lore Tools That Need No Database

One new table. Everything else is read from tables that exist
(`world_lore_entries`, `world_lore_revisions`, `world_lore_aliases`,
`world_lore_tags`, `image_generation_jobs`) and returned as new GraphQL
types (see [contracts/graphql.md](contracts/graphql.md)).

## `image_candidate_links` (new, US4)

A one-fetch link to a generated picture waiting to be used.

| Column          | Type           | Notes                                                     |
| --------------- | -------------- | --------------------------------------------------------- |
| `id`            | `UUID` PK      | `now_v7()`                                                |
| `token_hash`    | `BYTEA` UNIQUE | SHA-256 of the secret in the URL; the secret is not kept  |
| `job_id`        | `UUID`         | FK `image_generation_jobs(id)` `ON DELETE CASCADE`        |
| `user_id`       | `UUID`         | FK `users(id)` `ON DELETE CASCADE`; the job's requester   |
| `connection_id` | `UUID` NULL    | FK `assistant_connections(id)` `ON DELETE CASCADE`        |
| `expires_at`    | `TIMESTAMPTZ`  | issue time + 10 minutes                                   |
| `used_at`       | `TIMESTAMPTZ`  | set by the fetch that claims it; cleared if serving fails |
| `created_at`    | `TIMESTAMPTZ`  |                                                           |
| `created_by`    | `UUID`         | = `user_id` (constitution III)                            |
| `updated_by`    | `UUID`         | = `user_id`                                               |

Index on `job_id`. Rows outlive their use only as long as the job: the
job's own sweep deletes the job after its retention, and the cascade takes
the links. A link's state:

```text
issued ──fetch claims──▶ used ──serving fails──▶ issued (released)
   │                       │
   └─ 10 min ─▶ expired    └─ (final)
job leaves FINISHED (accepted, discarded, expired) ⇒ every fetch refused
connection revoked ⇒ every fetch refused
```

## Light lore item (`LoreEntrySummary`)

Read from `world_lore_entries` (+ a count from `world_lore_aliases`):
`id`, `worldId`, `slug`, `title`, `kind`, `parentId`, `hidden`,
`updatedAt`, `currentRevisionId`, `hasCover` (`cover_asset_id IS NOT
NULL`), `hasLead` (`lead_asset_id IS NOT NULL`), `hasLeadCaption`
(`lead_caption` non-blank), `coverAssetId`, `leadAssetId`, `aliasCount`,
and, on a search hit only, `excerpt`.

## Imagery state filter (`LoreImageryGap`)

| Value                  | Predicate                                                             |
| ---------------------- | --------------------------------------------------------------------- |
| `NO_COVER`             | `cover_asset_id IS NULL`                                              |
| `NO_LEAD`              | `lead_asset_id IS NULL`                                               |
| `LEAD_WITHOUT_CAPTION` | `lead_asset_id IS NOT NULL AND coalesce(trim(lead_caption), '') = ''` |

## Lore entry as a reader sees it (`LoreEntryText`)

`LoreEntrySummary`'s fields without `excerpt`, plus `content` (the Markdown
through `SecretSight::content`), `aliases`, `tags`, `leadCaption`,
`coverFocalX`, `coverFocalY`, `fieldValues` (JSON), `dateStart`, `dateEnd`
(existing `LoreDate`), `mapPin` (existing `LoreMapPin`, if any).

## Replacement and edit

- `LoreReplacementInput { oldText: String!, newText: String! }`
- `EditLoreEntryInput { loreEntryId, baseRevisionId, replacements: [..]!,
dryRun: Boolean = false }`
- Validation, in order: at least one replacement; scope, permission
  (Editor), pause; base revision equals current (else `CONFLICT`, as the ordinary update, with
  the current revision id in the message); each replacement in order:
  `oldText` non-empty (`LORE_EDIT_EMPTY`), found once
  (`LORE_EDIT_NOT_FOUND` / `LORE_EDIT_AMBIGUOUS`, naming its position,
  1-based); result within the 25 MB content cap.
- `LoreEditResult { loreEntryId, currentRevisionId, updatedAt, applied,
saved, diff, addedLinks: [LoreEditLink!]! }`; `diff` and `addedLinks`
  are filled on a dry run and on a save alike; `saved` is false on a dry run
  and on an edit that changes nothing.

## Section (`LoreEntrySection`)

`loreEntryId`, `currentRevisionId`, `found`, `heading`, `level`, `anchor`,
`markdown` (null when not found), `headings: [LoreHeading!]!` (text, level,
anchor; filled when not found, empty otherwise).

## Revision comparison (`LoreRevisionDiff`)

`loreEntryId`, `fromRevisionId`, `toRevisionId` (null = current),
`diff` (unified, empty when equal).
