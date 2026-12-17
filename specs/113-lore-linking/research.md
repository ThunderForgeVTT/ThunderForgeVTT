# Research: Lore That Links Itself

Every unknown in the plan's Technical Context is settled here. Facts about
the code were read on `main` at `6657d98b`.

## R1. Lore changes reach other members as world events

**Finding.** Lore writes made in the app record no world event today. The
only lore-related event is spec 107's `EVENT_CODE_ASSISTANT_WROTE` (45),
which an assistant's write adds; an entry saved by a person reaches nobody
until they reload. `update_lore_entry_impl` and its siblings in
`graphql/mutations_lore.rs` call no `record_world_event_pg`.

**Decision.** Add `EVENT_CODE_LORE_CHANGED = 46` in `world_events.rs` and one
helper, `announce_lore_changed_pg(conn, world_id, change, caller)`, in a new
`lore_events.rs`, called after commit (best-effort, as every announcement
is). The payload is one of:

- `{"scope": "entry", "loreEntryId": <id>, "gmOnly": <bool>}`: an entry was
  created, saved (auto-links included), restored, moved, hidden or shown,
  deleted, or had its aliases, tags, imagery or kind changed. `gmOnly` is
  the entry's `hidden` at the time of the write.
- `{"scope": "relationship", "loreEntryIds": [<a>, <b>], "gmOnly": <bool>}`:
  a relationship was added, changed or removed. `gmOnly` is true when it is
  marked as the Game Master's or either end is hidden.
- `{"scope": "world", "gmOnly": <bool>}`: the world's relationship types
  changed (`false`), or its linking setting did (`true`).

No title, alias, note or text is ever in a payload (FR-030), so the 8 KB
NOTIFY limit is never near.

**Who receives it.** `graphql/subscriptions.rs` already filters two event
kinds per watcher (GM-only rolls, assistant writes). Code 46 joins them:
whoever runs the world receives every lore event; anyone else receives an
event whose `gmOnly` is false without a query (a non-hidden entry is seen by
every member, `auth/lore_visibility.rs`), and an event whose `gmOnly` is true
only when `is_lore_visible_pg` says they may see every entry it names (a
hidden entry shown to them). A deleted hidden entry therefore reaches only
whoever runs the world.

**Client.** The objectives pattern (spec 106 R4): `useLoreChanged(worldId,
match, onChanged)` subscribes through `subscribeToWorldEvents`, and the page
refetches through the ordinary reads, which the server filters. Lore is not
in the world store (AGENTS.md: reads the store does not hold are GraphQL
fetches with `refetch()`), so no store kind is added.

**Which writes announce.** Every write this feature adds, plus the existing
entry writes, so the gap closes for lore as a whole rather than for this
feature's paths only: create, update, delete, restore revision, move, set
hidden, alias add/remove, tag add/remove, `linkLoreMention`, imagery and
kind. Secrets, pins, calendars and recaps keep their current behaviour (out
of this spec's surfaces), listed as a follow-up.

**Alternatives.** One event per surface (entry, relationship, type): more
codes for the same refetch. Carrying titles to save a refetch: breaks
FR-030. Postgres trigger on `world_lore_entries`: cannot compute `gmOnly`
for relationships and would fire per row of a batch.

## R2. Where automatic linking runs

**Decision.** In the save path, on the server, inside the save's
transaction: `create_lore_entry_impl` and `update_lore_entry_impl` call
`autolink::apply(conn, world_id, entry_id, content)` before the revision is
written, so the links are part of that revision (FR-007) and the existing
link rebuild (`markdown/links_pg.rs`) sees them. Imports and assistant saves
go through the same functions, so they are linked the same way (US1 s8).

**The finder.** Spec 108's `unlinked_mentions`, `sentence_around` and
`link_mention` move from `graphql/lore_wiki.rs` to `markdown/mentions.rs`
unchanged, with one new function: `first_mentions(text, targets)` taking
every eligible target's names at once (one alternation, longest first, as
today) and returning, per target, its first unlinked mention. One scan per
entry, whatever the number of targets.

**Eligible targets** (FR-003, FR-004): every entry of the world except the
source, hidden entries, entries the source already links (from
`world_lore_links`), entries the source refuses (R4), and names (titles or
aliases) used by more than one entry or shorter than three characters.

**Words.** `[[words]]` with the author's words, as `link_mention` does; a
title or alias resolves, so no `|` display form is needed.

**Size.** If linking would take the text over spec 012's 25 MB limit, the
entry saves unlinked and the answer says so.

**Alternatives.** Linking in the editor before sending: a second source of
truth and skipped by assistants and imports. A background job after save: a
second revision and a second event for one save.

## R3. Knowing a link is automatic

**Decision.** A table `world_lore_auto_links (lore_entry_id,
target_lore_entry_id, words, revision_id)`, one row per link a save made.
The save that rebuilds links drops rows whose `[[words]]` no longer resolve
to their target in the text (the author edited or removed it). The editor
reads `autoLinks` on the entry and marks those links with an undo control
(FR-006). Undo (`undoLoreAutoLink`) replaces the first `[[words]]` that
resolves to the target with `words`, saves a revision with
`expected_current_revision_id` (spec 012's conflict rule), and records a
refusal.

**Alternatives.** A marker in the Markdown (`[[Hesk]]{auto}`): leaks into
repository sync and exports. Diffing revisions to infer it: fragile.

## R4. Refusals

**Decision.** `world_lore_link_refusals (source_lore_entry_id,
target_lore_entry_id, created_by, created_at)`, primary key on the pair,
both cascading on entry delete. Undo and reject both insert (FR-005, FR-009).
Refusals only filter automatic linking and proposals; nothing checks them on
a typed link. Spec 108's per-entry `loreUnlinkedMentions` also leaves out
refused pairs (assumption in the spec).

## R5. Link the whole world

**Decision.** `loreLinkProposals(worldId)` (whoever runs the world;
`world:read`) runs R2's finder over every entry with R2's eligibility and
returns proposals grouped by source: `{sourceEntry, expectedRevisionId,
proposals: [{targetEntry, words, sentence}]}`. Nothing is stored (Key
Entities: derived). `applyLoreLinkProposals(worldId, accept, reject)`
(`lore:write`) takes, per source, its `expectedRevisionId` and the target
ids to accept or reject; per source it re-runs the finder on the current
text restricted to the accepted targets and writes one revision, or reports
`CHANGED_SINCE` when the revision moved (FR-010). One transaction per
source entry, never one connection held while acquiring another (spec 109).
Rejections are written even for a changed entry. One event per changed
entry.

**Scale.** A world of 500 entries of ~5 KB is ~2.5 MB of text and one regex
over each: well under a second. No pagination; the answer is grouped and
the UI collapses groups.

## R6. Relationship types

**Decision.** Built-in types are code constants in a new
`crates/thunderforge-core/src/lore_relationships.rs` (shared with the web
through the generated schema's enum of keys, as kinds are), each `{key,
forward, reverse, both_ways}`:

| key | forward | reverse | both ways |
|---|---|---|---|
| `member_of` | member of | has member | no |
| `ally_of` | ally of | — | yes |
| `enemy_of` | enemy of | — | yes |
| `located_in` | located in | location of | no |
| `parent_of` | parent of | child of | no |
| `rules` | rules | ruled by | no |
| `worships` | worships | worshipped by | no |
| `serves` | serves | served by | no |

"child of" is `parent_of` read backwards: the picker offers both wordings
and stores the pair in parent-to-child order, so the same relationship is
never stored both ways (FR-013). The wording is ThunderForge's own.

World types live in `world_lore_relationship_types`, modelled on
`world_lore_kinds`: `forward`, `reverse` (null when both ways), `both_ways`,
`retired_at`. Rules FR-035 to FR-039:

- Wording unique per world, case and outer space ignored, across forward
  and reverse of built-in and world types: checked in the write (as aliases
  are), backed by a unique index on `(world_id, lower(btrim(forward)))`.
- Rename: changes `forward`/`reverse`; relationships point at the type id.
- `both_ways` changes only while no relationship uses the type.
- Retire: sets `retired_at`; adding a relationship of a retired type is
  refused; reads, note edits and removals still work. Restore clears it.
- Move: `moveLoreRelationships(fromTypeId, toType)` rewrites each
  relationship's type in one transaction, skipping (and returning) those
  that would duplicate.
- Delete: only with no relationships, enforced by `ON DELETE RESTRICT`.

**Alternatives.** Free-text labels: no reverse wording (rejected by the
owner's answer). Types as kinds' fields: mixes facts and connections.

## R7. Relationships

**Decision.** `world_lore_relationships (id, world_id, source_lore_entry_id,
target_lore_entry_id, builtin_type, custom_type_id, note, gm_only,
created_by, updated_by, created_at, updated_at)`. Exactly one of the type
columns is set. A both-ways relationship is stored with the smaller entry id
as source, so `(source, target, type)` is unique for both kinds (FR-014),
and a check forbids source = target. Both entries cascade.

**Who.** Add, change, remove: Editor on the source entry
(`require_lore_permission`, as tags and aliases). Types: whoever runs the
world.

**Visibility** (FR-016): a relationship is returned to a reader when both
entries pass `retain_visible_pg` and, unless the reader runs the world,
`gm_only` is false. Reads: `loreEntryRelationships(loreEntryId)` (both
directions, reader's wording) and `worldLoreGraph(worldId)` (nodes: visible
entries with kind and cover thumbnail; edges: visible relationships; types
used by those edges only, FR-039).

**The lore tree is separate** (FR-020): `parent_id` is filing;
`parent_of` is kinship. Neither writes the other.

## R8. The graph view

**Decision.** A lazily loaded route `/world/:worldId/lore/graph`
(`React.lazy` through `pageLoaders`, as the timeline). Layout is computed
in the browser by a small deterministic force layout in
`apps/web/src/pages/world/lore/loreGraphLayout.ts` (seeded initial
positions from entry ids, fixed iteration count), drawn as SVG with
pan and zoom. Deterministic so the layout suite and e2e see the same
picture every run. A list view beside it lists the same edges as text
(US3 s7), and is what a screen reader is pointed to.

**Alternatives.** `d3-force` or a graph library: a new dependency for a few
hundred lines; the owner's rule is to ask before adding one, and the in-house
layout is enough at the scale in SC-005 (300 entries). Drawing it in the
Bevy engine: lore is page chrome, not the board (constitution I).

## R9. Import

**Finding.** The tools exist for every piece except four:

1. **One call per page** (FR-021). `createLoreEntry` takes title, content
   and hidden; tree, tags, aliases and kind are four more tools per page.
2. **Source references** (FR-022, FR-027). Nothing records where an entry
   came from.
3. **Links by path** (FR-023). Wiki.js links are page paths
   (`/en/factions/humming-order`, `/factions/humming-order#history`), not
   titles.
4. **Re-run rules** (FR-027).

Images need nothing new (FR-024): an upload ticket's answer
(`image_upload_tickets.rs`) already returns the image's `url`, and the
editor itself inserts pasted images as `![name](url)`. The guide says to
replace each source image reference with that URL. A test proves it.

Recaps need only a source reference (FR-025): `createSessionRecap` already
takes `title`, `body` and `playedOn`, and recap bodies' `[[links]]` already
count (spec 108).

**Decision.**

- `importLorePage(input)` (`lore:write`, whoever runs the world): `{worldId,
  source, path, title, content, parentPath, hidden, tags, aliases, kind}`.
  Creates, or on a re-run updates, one entry with everything at once and
  returns `{entry, outcome}` where outcome is `CREATED`, `UPDATED`,
  `SKIPPED_EDITED` (with who edited last), `TITLE_CLASH` or `UNCHANGED`.
  `parentPath` resolves through the source references, so pages can be
  sent parents first. Aliases and tags are added, never removed. Aliases
  that clash are reported in the answer, not fatal.
- `world_lore_import_sources (world_id, source, path, lore_entry_id,
  session_recap_id, imported_revision_id, imported_at)`, unique `(world_id,
  source, path)`. `source` is a label the assistant chooses (e.g. the wiki's
  host name), so two wikis do not collide.
- Re-run (FR-027): update only when the entry's `current_revision_id` equals
  `imported_revision_id` (nobody has saved since, auto-links and Story 2
  included, since both write revisions); for a recap, when `updated_at`
  equals `imported_at`. Otherwise `SKIPPED_EDITED`. A clash with an entry
  the import did not make is `TITLE_CLASH` and nothing is written.
- `resolveImportedLoreLinks(worldId, source)` rewrites, in every entry and
  recap that source imported, Markdown links whose target is a source path
  (with or without a locale prefix or `#anchor`) into `[[Title|text]]`, and
  links to unknown paths into `[[last path segment as a title|text]]` so
  they join the wanted list. One revision per changed entry (marked
  AI-assisted when an assistant calls it), and a report of the paths it
  could not place. After it, the entries' `imported_revision_id` moves to
  the new revision, so a re-run still recognises them as the import's own.
- `importSessionRecap(input)`: `createSessionRecap`'s fields plus `source`
  and `path`, with the same outcomes.
- Relationships: the guide tells the assistant to call
  `addLoreRelationship` only for relationships the source states (front
  matter keys such as `relations:`, or a "Relations"/"Relationships"
  section of `Type: [[Page]]` lines), mapping wording to a built-in type or
  creating a world type, and never from prose (FR-026).

**Calls per page** (SC-007): one `importLorePage`, one ticket plus one PUT
per image, one `addLoreRelationship` per stated relationship, and one
`resolveImportedLoreLinks` per world: under 5 per page on average for a
wiki with a picture on every other page.

**Alternatives.** A server-side Wiki.js importer taking a zip: an upload
path for whole wikis that the owner did not ask for and spec 110 avoided.
Stretching `createLoreEntry`: its answer cannot carry an outcome, and the
app's form does not want import fields.

## R10. The setting

**Decision.** `worlds.lore_auto_link BOOLEAN NOT NULL DEFAULT true`, read
on every save in the save's transaction, set by `setLoreAutoLink(worldId,
on)` (whoever runs the world, `lore:write`). It governs saves only; Story 2
ignores it (US2 s8). Shown as a switch on the lore upkeep page beside "Link
the whole world", where a Game Master looks after links.

## R11. Assistants

All new reads are `world:read`; writes `lore:write`; whoever-runs-the-world
rules apply as in `linkLoreMention`, so a character connection is refused
(FR-011). New id argument names join `mcp/reach.rs`: `relationshipId`
(`LoreRelationship`), `typeId`/`fromTypeId`/`toTypeId` (`LoreRelationshipType`,
via `TOOL_ID_KINDS`), and the import tools' `worldId` already maps. Each
write marks its revision or row AI-assisted through `mcp/provenance.rs`, as
existing lore writes do; relationship rows gain `via_assistant_write_id`.
`mcp_surface_tables.rs` and `play_pause_surface_gated.rs` list every new
field.
