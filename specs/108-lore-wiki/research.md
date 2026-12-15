# Research: Lore as a Wiki, Read Like a Book

Each decision records what was chosen, why, and what else was weighed.
Paths are relative to the repository root; `S` is
`crates/thunderforge-server/src`.

## R1. Cover and lead images reuse lore image assets

**Decision**: An entry's cover and lead image are rows of the existing
`world_lore_image_assets` (uploaded with `uploadLoreImage`, transcoded to
WebP with a 256 px thumbnail, served at `/lore-assets/{id}` behind
`require_lore_visible`). New columns on `world_lore_entries` point at them:
`cover_asset_id`, `cover_focal_x`, `cover_focal_y` (0.0–1.0, default 0.5),
`lead_asset_id`, `lead_caption`, `drop_cap`. One mutation,
`setLoreEntryImagery`, sets them.

**Why**: Storage, limits (25 MiB), transcoding and the visibility check at
the serving route already exist, and an image belongs to the entry it is
uploaded for, so FR-008 holds with no new rule. The focal point is two
numbers the client applies as `object-position`, so every crop (banner at
any width, thumbnails) keeps it in frame without new renditions.

**Alternatives**: a separate imagery table (more joins for one row per
entry); server-side crops per width (more storage and work, no gain over
`object-position` on the WebP); reusing world images (those are world-wide,
with their own visibility).

The cover's thumbnail is the asset's existing 256 px thumbnail. An
assistant may set imagery from assets already uploaded (by the person),
never upload (spec 107 R3).

## R2. Document blocks and secret blocks are fenced directives

**Decision**: Both are written in the entry's Markdown as fenced blocks:

```
:::letter
Dear apprentices, …
:::

:::secret k3f9
Behind the door sleeps the Humming Order's last brother.
:::
```

Kinds: `letter`, `notice`, `handout` (documents) and `secret`. A secret
carries a short key; the server assigns one on save when it is missing
(`:::secret` → `:::secret <6 chars>`), so reveals have something stable to
point at. A new module, `S/markdown/blocks.rs`, splits content into
segments. Rendering strips secret segments the reader may not see
*before* anything else reads the text, then renders each kept segment
with the existing pipeline and wraps documents in
`<aside class="lore-doc lore-doc-{kind}" data-doc="{n}">` and secrets the
reader may see in `<div class="lore-secret">` (marked only for those who
run the world).

**Why**: The editor is plain CodeMirror Markdown; a fenced form needs no
editor schema and survives the repository sync byte for byte. Stripping
before rendering means every reader-facing path (rendered HTML, `content`,
excerpts, previews, revisions, link lists) can go through one function,
`content_for_reader`, which is what FR-028 needs to be provable.

**Alternatives**: separate secret rows (an entry's words would live in
two places, and revisions/sync would need both); HTML comments (invisible
in the editor, easy to leak); comrak extensions (comrak has no directive
syntax).

## R3. Secret visibility reuses reveals

**Decision**: `world_reveals` gains `target_kind = 'lore_secret'` with
`target_lore_entry_id` and a new `target_secret_key`. "To everyone" is
`to_actor_id IS NULL`, as for whole entries. Reveal and withdraw use the
existing `reveal` / `withdrawReveal` mutations, extended with the secret
key; the record is the existing reveal rows plus a new
`world_reveal_log` of reveals and withdrawals (who, to whom, when), since
withdrawing deletes the reveal row today.

**Why**: Reveals already follow characters (the spec's assumption), are
Game-Master-only, refuse while play is paused, and are read by
`S/auth/reveals.rs`. Secrets are one more target kind.

## R4. Links inside secrets are tagged with the secret

**Decision**: `world_lore_links` gains `secret_key` (nullable). Link
extraction runs per segment and records the key of the secret a link sits
in. Backlinks, `linkedFrom`, the wanted list and orphans drop rows whose
secret the reader may not see.

**Why**: FR-028 and US4 scenario 5. Without the key, a link only inside a
secret would show the target's backlink to players.

## R5. Wiki structure: what is server work and what is not

| Feature | Where |
|---|---|
| Table of contents | Server gives headings ids (comrak `header_ids`); client builds the list from the rendered headings and scroll-spies it. |
| Breadcrumbs, siblings, children | Client, from `worldLoreEntries` (already filtered for the reader) with `loreTree.ts`. |
| A–Z, tag and kind indexes, random | Client, from the same list. |
| Red links | Server renders an unresolved link as `<a class="lore-link-missing" data-title=…>` for readers who may create entries, plain words otherwise. Client creates the entry on click. |
| Wanted list, orphans, stale drafts, duplicates | Server query `loreUpkeep(worldId)`, Game Master only. |
| Aliases | New table `world_lore_aliases`; `resolve_title` tries aliases after lore titles. |
| Unlinked mentions | Server query `loreUnlinkedMentions(loreEntryId)` (Game Master only), mutation `linkLoreMention`. |
| Hover previews | Server query `loreLinkPreview(worldId, loreEntryId)`. |

**Why**: The reader-filtered list already reaches the client, so
structure computed from it cannot leak. Anything that reads other
entries' words (mentions, previews, upkeep) stays on the server, behind
`content_for_reader`.

Unresolved links are retried at read time today, so an alias or a new
entry turns a red link blue at once; the wanted list re-resolves titles
when it is asked for, so it never lists a title that now has an entry.

## R6. Infobox kinds: built-ins in code, custom kinds per world

**Decision**: Built-in kinds (`location`, `person`, `faction`, `item`,
`event`) and their fields are constants in `S/lore_kinds.rs`. Custom kinds
are rows of `world_lore_kinds` (id, world_id, name, fields JSONB: ordered
`{key, label, gmOnly}`). An entry has `kind` (a built-in key or a custom
kind's id) and `field_values` JSONB (`{key: text}`). The type
`GraphQLLoreEntry.infobox` returns the kind's name and its fields with
values rendered as HTML, Game-Master-only fields dropped for players.
Links in field values are extracted on save with the text's links.

**Why**: Built-ins need no migration per world and can be reworded in
code. JSONB keeps removed fields' values until cleared (FR-025).

## R7. Player notes

**Decision**: `world_lore_player_notes` (lore_entry_id, user_id, body,
updated_at; primary key on both ids). `myLoreNote` and `setMyLoreNote`,
answering only for the caller.

## R8. Calendar, dates and timeline

**Decision**: `world_calendars` (world_id primary key, months JSONB
`[{name, days}]`, eras JSONB `[{name, startYear}]`). With no row, the
calendar is twelve months of 30 days named by number. Entries gain
`date_start_year/month/day` and `date_end_year/month/day` (integers,
nullable). The timeline is built on the client from the reader's entry
list and formatted with the calendar.

**Why**: Integers sort and range without a calendar library; renaming
months never changes stored dates (US5 scenario 5).

## R9. Map pins on the world map

**Decision**: `world_lore_map_pins` (lore_entry_id primary key, x, y as
fractions of the world map image). Pins come with the entry list, so a
player sees only pins of entries they may see. `WorldMapViewer` draws
them as markers.

**Why**: The world map (spec 105 US7) is drawn by React with CSS
transforms; scene maps are drawn by the Bevy engine, where spec 030's map
objects (`lore.open`) already open lore. Fractions survive a replaced map
image of another size.

## R10. Session recaps

**Decision**: `world_session_recaps` (id, world_id, number, title,
played_on, body Markdown, created_by, timestamps). Links in a recap's body
are saved to `world_lore_links` with a new `source_session_recap_id`.
`GraphQLLoreEntry.lastCameUpIn` returns the newest recap linking the entry
that the reader may see. Recaps are visible to every member, rendered per
reader; the existing single players' recap is left as it is.

## R11. Assistants

Every new non-upload write is tagged as a tool (spec 107):

| Tool | Scope | Writes |
|---|---|---|
| `setLoreEntryImagery`, `setLoreEntryKind`, `linkLoreMention`, `setLoreEntryDate`, `setLoreMapPin` | `lore:write` | `lore_entry` |
| `addLoreAlias`, `createLoreKind`, `updateLoreKind`, `setWorldCalendar`, `createSessionRecap`, `updateSessionRecap`, `setMyLoreNote` | `lore:write` | none (each returns an object with an id) |
| `removeLoreAlias`, `deleteLoreKind`, `removeLoreMapPin`, `deleteSessionRecap` | `content:delete` | none |
| `loreUpkeep`, `loreUnlinkedMentions`, `loreLinkPreview`, `worldCalendar`, `worldSessionRecaps`, `worldLoreKinds`, `myLoreNote` | `world:read` | n/a |

Revealing a secret stays out (showing and hiding is the Game Master's
call, spec 107 T089). Uploading stays out (R3 of spec 107).

## R12. Demo backend and layout suite

The demo backend (`apps/demo/src/backend/handlers/lore.ts`) answers the
new fields with nulls and empty lists, and the lore fixture
(`the-grassy-path`) gains a cover, a lead image, a document, a secret and
a kind, so the layout suite measures the new parts at all six widths in
both themes. New routes (indexes, upkeep, timeline, recaps) join
`apps/web/e2e-layout/routes.ts`.
