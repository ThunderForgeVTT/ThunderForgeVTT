# Research: Lore Tools That Need No Database

Every decision below was read off the code on `main` at `8d4eb831`.

## R1. Light entries for writes and nested entries (C2, C3)

**Decision**: a new field directive, `@mcpBody`, declared in
`thunderforge-mcp` beside `@mcp`, marks a field as a body. It goes on
`LoreEntry.content` and `LoreEntry.renderedHtml`. The tool generator's
default selection (`thunderforge-mcp/src/selection.rs`) drops a body field
everywhere except on the type a **query** tool returns at its root (the
object itself, or each item of a root list). So:

| Tool                                                                   | Body before | Body after |
| ---------------------------------------------------------------------- | ----------- | ---------- |
| `loreEntry`, `loreImportSource`, `worldLoreEntries` (root query reads) | yes         | yes        |
| every lore write (C2: `createLoreEntry` … `restoreLoreRevision`)       | yes         | no         |
| `loreEntryRelationships.other`, `loreUnlinkedMentions.sourceEntry`     | yes         | no         |
| `loreUpkeep.orphans` / `.staleDrafts`, `importLorePage.entry`          | yes         | no         |
| the backlinks under `loreEntry`                                        | yes         | no         |

**Rationale**: the default selection is the single place every one of these
answers is shaped, and it only shapes assistant answers: the web app writes
its own selections, so it cannot change (FR-042, FR-043). A directive keeps
the knowledge on the field, where a new field gets it by review, rather
than in a list of tools that drifts.

**Alternatives**: a per-tool selection string on `@mcp` (drifts from the
schema, and `mcp::apply` has ~150 call sites); new light return types for
every write (ten resolvers changed, web app answers changed); dropping
`renderedHtml` from tools altogether (would leave `content` heavy in every
nested entry).

## R2. New light types, not reshaped old ones

**Decision**: the new reads return new GraphQL types: `LoreEntryText` (read
by id), `LoreEntrySummary` (search hit, index item, batch item) and their
pages. Each has only scalar fields, or objects one level down, so the
default selection takes all of them and nothing more.

**Rationale**: the existing `LoreEntry` type is the web app's; its fields
carry resolvers (`renderedHtml`, `backlinks`, `aiAssisted`) an assistant
does not need. A type made for the tool states its contract in the schema.

## R3. Ids confined to a world by the resolver

**Decision**: the new reads take `worldId`, and the entry and revision ids
they also take are confined to that world by the resolver instead of being
resolved by the reach check. A new table in `mcp/reach.rs`,
`TOOL_NOT_REACHING`, lists those (tool, argument) pairs; `walk` skips them
as it skips `NOT_REACHING`. The edit (a write) keeps `loreEntryId`
reaching, as every lore write does.

**Rationale**: reach refuses a call whose id leads nowhere or outside the
grant, before the resolver runs, while a hidden entry reaches its world and
is answered "nothing" by the resolver. Through reach, a player could tell a
hidden entry from a deleted one, and one bad id would refuse a whole batch
(FR-003, FR-071). With the world named and the ids confined in SQL
(`WHERE world_id = $1`), hidden, deleted, foreign and made-up ids are all
answered the same way: no entry, or listed as not found.

**Alternatives**: special-casing reach for batches (reach would have to
know about visibility, which is the resolver's).

## R4. Paging search and the index

**Decision**: keyset cursors, opaque to the assistant (base64 of the sort
key and the id). Search orders by `updated_at DESC, id DESC`, as
`search_lore_impl` does; the index by `lower(title), id`. Because
visibility and secrets are filtered after SQL (moderation,
`retain_visible_lore`, `SecretSight`), a page is filled by reading
candidates in key order in chunks of 100 until the page is full or rows
run out. `nextCursor` is the key of the last item returned, so nothing is
repeated or skipped.

**Rationale**: matches the cursor convention of `compendiumEntries`
(`first`, `after`, `nextCursor`), and keyset paging is stable while entries
change (edge case: an old cursor stays valid).

## R5. The edit reuses the ordinary save

**Decision**: `editLoreEntry` reads the entry as the caller sees it
(`SecretSight::content`), applies the replacements in order (each `old_text`
non-empty and found exactly once in the running text), then saves through
`update_lore_entry_impl` with `expected_current_revision_id = baseRevisionId`
and the new text. Before applying, the base revision is compared with the
current one, so a stale base is refused as a conflict naming the current
revision even when no save would happen.

**Rationale**: `update_lore_entry_linking` already keeps unseen secrets
(`keep_unseen_secrets`), assigns secret keys, auto-links, reindexes links,
writes one revision, checks permission and the pause, and announces the
event (FR-023, FR-024, FR-025). Calling it means the edit cannot drift from
it.

**Provenance**: the tool is tagged `@mcp(scope: "lore:write")` with no
`writes`, and the resolver records the assistant write itself when it saved
(as `lore_relationships.rs` does), so a dry run or a no-op edit is never
tagged. It joins `WRITES_UNTAGGED` with that reason.

## R6. Dry run

**Decision**: `dryRun: true` runs the same checks without the save:
`require_lore_permission` (Editor), the entry in a granted world, the pause
(`refuse_if_paused_pg`, read only), the base revision, each replacement.
It answers the diff (R7) and the links the change adds, resolved with the
same link reader a save uses (`markdown::links`), as id and title, or as
broken. No revision, event, provenance or tag.

## R7. Diffs

**Decision**: the `similar` crate, already in `Cargo.lock` (3.3.0) through
another dependency, added as a direct dependency of `thunderforge-server`,
so the build gains no new code. `TextDiff::from_lines(old, new)
.unified_diff().context_radius(3)` with headers naming the revisions
(`revision <id>`, `current`, `edited`).

**Alternatives**: a hand-written LCS diff (more code to prove); a
structured span list (the owner chose a unified diff, Q4).

## R8. Revision comparison

**Decision**: `loreRevisionDiff(worldId, fromRevisionId, toRevisionId)`;
`toRevisionId` omitted means the current text. Both revisions must belong
to the same entry, in that world, readable by the caller; each side is
shown as the caller would see it (`SecretSight::content` on the revision's
Markdown).

## R9. Sections

**Decision**: parse the caller's Markdown with comrak (the renderer's
options, `header_id_prefix = "h-"`), walk top-level and nested heading
nodes in document order, and compute anchors with comrak's `Anchorizer`
over the whole document, as rendering does, so an anchor matches the
rendered page. A section is the source lines from its heading to the line
before the next heading of the same or a higher level (Q5), or the end.
Code blocks are not headings by construction.

## R10. The candidate picture link

**Decision**: a new table `image_candidate_links` (token hash, job, user,
connection, expiry, used), a new module
`image_generation/candidate_link.rs`, a mutation
`imageCandidateLink(jobId)` under `images:generate`, and an unauthenticated
route `GET /api/image-candidate-links/{token}` merged beside the upload
ticket route in `apps/thunderforge/src/main.rs`.

- Issue: only when the job is the caller's (`requested_by`), `FINISHED`,
  with an unexpired candidate; otherwise `JOB_UNKNOWN`, as `accept` answers.
  Lifetime 10 minutes, the secret from `mcp::oauth::tokens::new_secret`,
  stored as its hash.
- Fetch: one conditional `UPDATE … SET used_at` (unused, unexpired, the
  connection not revoked) claims it; the job is then re-checked (still the
  same requester's, still a waiting candidate) and the bytes served with
  `Cache-Control: private, no-store` by `candidate::read`. A failure after
  the claim releases it, so the link is good for one **successful** fetch.
  Every refusal is a bare 404.
- Accepting, discarding or expiry change the job's state, which the fetch
  re-checks, so they end every link (FR-054).
- Traces record the matched route, never the path (as for upload tickets).
- Play-pause: not world-scoped, beside `cancelImageGeneration` and
  `discardGeneratedImage` (a person's own job; it changes no world).

**Why a new file and table**: specs 114 and 116 are changing
`image_generation/`; a new module touches only `mod.rs` (one line) and
`main.rs` (one merge), so the branches meet cleanly.

## R11. `searchLore` leaves the assistant surface

**Decision**: its `@mcp` tag is removed and it joins `NOT_EXPOSED` with a
new reason: "Replaced for assistants by a lighter tool (spec 117)". The web
app's use is unchanged (Q1).

## R12. Surfaces and counts

- New queries (6, `world:read`): `loreEntryById`, `searchLoreEntries`,
  `loreEntryIndex`, `loreEntriesByIds`, `loreRevisionDiff`,
  `loreEntrySection`.
- New mutations (2): `editLoreEntry` (`lore:write`, gated by the pause,
  in `GATED_LORE` with its request), `imageCandidateLink`
  (`images:generate`, not world-scoped).
- `searchLore` untagged. The merged tool count goes from 145 to 152.
- Descriptions are the fields' doc comments, written for an assistant
  (FR-030), and the descriptions named in FR-032 gain a pointer.
- The reach table learns the new arguments: `TOOL_NOT_REACHING` for the
  confined ids, `jobId` is already an `ImageJob`.

## R13. Rate limits

Nothing to do: every tool outside `IMPORT_TOOLS` draws on the ordinary
allowance (FR-033). The picture fetch is an HTTP route, not a tool call.
