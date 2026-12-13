# Research: A World You Can Find Your Way Around

Decisions behind the plan, from a survey of the code on 2026-12-12. Paths
are relative to the repository root; server paths to
`crates/thunderforge-server/src/`.

## What exists today (the facts the decisions rest on)

- **No world frame.** Every `/world/:id/*` route is a flat sibling under
  `MainLayout` (`apps/web/src/routes/AppRoutes.tsx:260-273`). Only the
  sections page and the scene page show world navigation; the scene page
  through `layouts/world-layout/WorldSectionShell.tsx` and a second,
  hard-coded `WorldSidebarNav.tsx`. `/world/:id` already has child routes
  (`index`, `scenes`, `players`, `compendium`, `settings/system`) with
  `element={null}`: scroll addresses for the stream.
- **The stream's nav is not separable.** `packages/ui/src/section-stream/
  SectionStream.tsx` renders the rail and phone strip inline (:428-492).
- **Lore has no hidden state.** Every member is at least Viewer on every
  entry (`auth/permissioned_entities.rs:38-45`); `worldLoreEntries`
  returns the whole world to any member (`graphql/queries/lore.rs:217`).
- **Session notes leak.** `GraphQLWorld.session_notes`
  (`graphql/types.rs:69`) is returned to every member; only the write is
  GM-only.
- **Links resolve as the GM.** `extract_and_resolve(.., viewer_is_dm=true)`
  on every save (`graphql/mutations_lore.rs:182,277,453`); readers are
  filtered at render (`render_lore_content`, `queries/lore.rs:27`), which
  hides hidden NPCs and GM-only abilities but never lore or items.
  Rendered links are plain anchors (`markdown/links.rs:243`), so following
  one reloads the app.
- **Lore is addressed by title slug** (`/world/:id/lore/:slug/view`),
  against spec 012 FR-012a.
- **One claim per member** (`myActorClaim`), but a player may *hold*
  several actors (`auth/npc_visibility.rs` `holds`: permission row, claim,
  token owner, `owned_by`).
- **Descriptions of actors and items are plain text**; scene summaries
  and lore are server-rendered Markdown.
- **No per-world HTML.** The server serves one static `index.html`
  (`static_files/mod.rs:56-106`); og tags are fixed at build time.
  `/invite` and `/join` alone get `X-Robots-Tag: noindex`.
- **Image pattern to copy:** actor images (`graphql/mutations_actor_images
  .rs:118`, `assets_serve/actor.rs`): transcode to WebP, RustFS write, a
  row per role, served through a permission-checked route.

## R1. The frame is a layout route, and the nav moves out of the stream

**Decision.** Nest every world page except `/world/:id/play` and
`/join/:code` under one layout route, `<Route path="/world/:id"
element={<WorldFrame/>}>`, whose element renders the header (icon, name,
Play), the navigation and an `<Outlet/>`. Extract the rail and phone strip
from `SectionStream` into `packages/ui/src/section-nav/SectionNav.tsx`.
`SectionStream` gains an `externalNav` mode: it renders no nav, reports
the section in view through `onActiveChange`, and accepts jumps through a
handle. The frame owns the one nav: on the home page its home entries jump
within the stream; elsewhere they are links back to the home's address.

**Why.** A layout route is what keeps the frame mounted between pages
(FR-003); React Router keeps the parent element when only the child
changes. One nav for the whole world means one place to mark the current
area (FR-002) and one component for the layout suite to prove at six
widths (FR-004).

**Rejected.** Rendering the frame inside each page (today's
`WorldSectionShell`): remounts on every navigation, and two navs have
already drifted. Making every area a stream section: lore with 500
entries is a destination, not a section.

## R2. Home sections become previews

**Decision.** The home keeps the stream. A section whose area has a
destination renders a preview (up to six items, a count the member may
see, "All lore →"). The GM home and player home are two section lists
built by `buildGmSections` and `buildPlayerSections`, chosen by role.

## R3. Lore destination

**Decision.** `/world/:id/lore` renders `LoreDestinationPage`: the world
map when set (US7), then a tree built by the existing `lore/loreTree.ts`
(one level open at a time), a tag filter from the tags of entries the
member may see, a search box backed by a new server query `searchLore`
(title and body, case-insensitive, visibility-filtered, 50 results with an
excerpt), and "Recently changed" (eight newest by `updatedAt`).

**Why server search.** Bodies are not in the list payload, and filtering
on the server is the only way FR-010 holds for excerpts.

**Scale.** The list query returns titles, ids, parents and tags only; 500
entries is ~60 KB, acceptable. Search is server-side, `ILIKE` on title
and content with a 50-row cap; no index is added (worlds hold hundreds of
entries, not millions).

## R4. Lore visibility and "shown"

**Decision.**
- `world_lore_entries.hidden BOOLEAN NOT NULL DEFAULT false`. Existing
  entries stay visible. A new entry defaults to hidden when the GM
  creates it from the GM home's "lore drafts", visible otherwise.
- One table, `world_reveals`, records what the GM has shown: target (an
  actor or a lore entry), and recipient (`to_actor_id`, NULL meaning the
  whole party).
- **May a player see a lore entry?** Not hidden; or revealed to the party;
  or revealed to an actor the player holds; or the player has an explicit
  `world_lore_permissions` row. The GM sees all.
- **May a player see an NPC?** The existing rule (`visible_to_players`,
  or held) plus: revealed to the party or to an actor they hold.
- One server function per kind decides it (`lore_visible_to`,
  `actor_visible_to`), used by every list, single read, search, link
  render, backlink and asset route. FR-027 is met by having no second
  path.
- A hidden thing answers "not found", the same as a missing one, as NPCs
  already do.

**Why one reveals table.** Party versus characters is one nullable column,
not two features; "what I know" and "who I've met" are one query each.

**Rejected.** A new permission level on lore: the module docs warn
against it, and spec 012's levels are about editing.

## R5. The players' recap and the GM's notes

**Decision.** `worlds.players_recap TEXT` and
`players_recap_updated_at`. The migration copies `session_notes` into
`players_recap` where set. From then on `GraphQLWorld.sessionNotes`
resolves to null for anyone who does not run the world. The recap is
server-rendered Markdown (`playersRecapHtml`), using the lore renderer so
its links follow R8.

## R6. Seeing the world as a player

**Decision.** A GraphQL request may carry `X-Tf-View-As: <userId>`. The
request context resolves a `Viewer` per world: if the caller runs that
world and the user is a member, reads in that world are answered as that
member; every mutation in that request is refused. The visibility
functions of R4 take a `Viewer`, not a user id, so the queries this spec
touches honour it. The client sets the header from a "See as …" control
on the GM home and shows a banner with "Back to my view".

**Scope.** It covers the pages this spec builds or changes (homes,
destinations, entry, actor, item, ability pages). The board is not
covered; the banner says so.

## R7. A player's several characters

**Decision.** The player home is about one actor the player holds and is a
player character: their claim if any, else the first held. If they hold
more than one, a switcher picks it, kept in `localStorage` per world.

## R8. Links that respect the writer and stay in the frame

**Decision.**
- **Save:** resolve each `[[link]]` as the *writer* sees the world. A
  target the writer may not see is stored `unresolved` with its raw
  words, so it reads as plain words for everyone (FR-023a) and the
  backlink index never names it.
- **Render:** keep resolving per reader. Lore and NPC visibility (R4)
  join the checks; a link to something the reader may not see renders
  the author's words as a plain span (FR-024). A dead link renders
  `lore-link-broken` for those who may edit the text, plain words for
  others (FR-025).
- **Sources:** `world_lore_links` gains nullable `source_actor_id`,
  `source_item_id`, `source_scene_id` (exactly one source set), and a
  `scene` target kind. Actor and item descriptions and scene summaries
  are parsed for links on save; actor and item descriptions gain a
  server-rendered `descriptionHtml`.
- **Backlinks:** each kind's `linkedFrom` returns sources of every kind,
  filtered by the reader's visibility.
- **Navigation:** `LoreMarkdownRenderer` intercepts clicks on
  `a.lore-link` and calls `navigate()`, so the frame stays (FR-003).
- **Suggestions:** `loreLinkTargets` filters by the writer's view (it
  already hides hidden NPCs; it gains hidden lore and scenes).

## R9. Opaque lore addresses

**Decision.** The route parameter keeps its place
(`/world/:id/lore/:entry/view`) and holds the entry's id. The server's
`loreEntry(worldId, slug)` accepts an id or a slug; rendered links use
the id. When the page is opened by a slug it replaces the address with
the id's (FR-011). Slugs stop being written into links; existing slugs
keep resolving.

## R10. The world's look

**Decision.**
- Table `world_images (id, world_id, role, uploaded_by, content_type,
  byte_size, created_at)`, unique per `(world_id, role)`. Roles: `icon`,
  `header`, `background`, `map`.
- Upload `uploadWorldImage(worldId, role, file)` and
  `removeWorldImage(worldId, role)`, both GM-only. Transcode with the lore
  pipeline: icon 512 px, header and background 2048 px, map 4096 px (the
  canvas limit), each with a 256 px thumbnail; 25 MiB upload cap. A
  refused file leaves the old image in place (FR-033).
- Serve at `/world-assets/{id}` and `/world-assets/{id}/thumb`, gated on
  membership, except as R11 allows.
- Readability (edge case): the background is drawn on a fixed layer under
  the frame with the theme's page surface at 88% opacity over it; text
  always sits on a surface. Checked by the layout suite in both themes.

## R11. Link previews and indexing

**Decision.**
- `worlds.link_previews BOOLEAN NOT NULL DEFAULT false`, set from the
  world's settings by the GM.
- The static handler, for an HTML request under `/world/{uuid}`, looks
  the world up. If `link_previews` is on it serves `index.html` with
  `og:title`, `og:description` (first 200 characters of the description)
  and `og:image` (the header, else the icon) rewritten, HTML-escaped. If
  off, unknown or not a world, it serves the plain `index.html`
  byte-for-byte, so a link reveals nothing, not even existence.
- The preview image is served without membership only when the world's
  previews are on and the image's role is `header` or `icon`.
- Every `/world/*` response carries `X-Robots-Tag: noindex, nofollow`
  (FR-036). `robots.txt` is not changed: a disallow would stop preview
  bots from reading the card at all.

**Why the server.** Chat unfurlers do not run JavaScript; the existing
`SEO.tsx` (react-helmet) is invisible to them.

## R12. Compendium destinations

**Decision.** `/world/:id/npcs`, `/items`, `/abilities`, `/books`, each a
thin page around the existing compendium tab component, with search and
kind filters, inside the frame. The stream's `/world/:id/compendium?tab=`
addresses redirect to them.

## R13. Proof

**Decision.**
- A new slice, `world-views`, owning specs prefixed `world-views-`.
  Neighbours: `lore-wiki` (lore pages and links), `world-navigation` and
  `world-overview` (the home), `players-section` and `actor-claim` (the
  player home), `session-notes` (the notes guard), `world-appearance`
  (the frame dresses the interface pack), and `world-compendium`
  (destinations).
- Standalone half: `SectionNav` is proved in `packages/ui`'s layout suite
  with a fixture, like `SectionStream`.
- The layout suite's `routes.ts` gains every new route, for GM and
  player, at six widths and both themes (FR-029).
- Server visibility gets Rust tests per kind and per path (list, single,
  search, backlinks, link render, asset), one per FR-010/FR-024/FR-027
  case. These are SC-004's audit.
- The routes, the frame and shared UI are cross-cutting under
  Constitution VI, so the batch ends with the full e2e suite.
