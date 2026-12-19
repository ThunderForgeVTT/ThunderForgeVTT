# ADR-121: Assistant Tools Generated From GraphQL, Run as the Person

**Date:** 2026-12-14
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 107 (research R1, R3–R7, R10–R11), ADR-000 (GraphQL is the one write path), spec 051 (the play-pause surface tables this guard is modelled on)

---

## Problem Statement

People want an AI assistant (Claude, or any MCP client) to read their worlds and, where the
Game Master allows it, write lore, items and characters into them. Three things had to hold.
There is one API: hand-written assistant tools would be a second surface that drifts from the
GraphQL schema. An assistant may never act with more authority than the person who connected
it, and never as an administrator. A world's Game Master decides whether assistants may be
there at all. ThunderForge never runs a game for anyone: assistants help a human Game Master
and never replace one.

## Decision

1. **A field opts in with one tag.** `@mcp(scope, writes)` is an async-graphql type directive
   declared in `crates/thunderforge-mcp` and applied on the resolver. It is printed into
   `apps/thunderforge/schema.graphql`, so the tag can be read where the operation is defined
   and in the committed schema. A field without the tag is not a tool.
2. **Tools are generated at startup from the served schema.** The server prints its own SDL,
   and `McpSurface::from_sdl` reads each tagged field. From it the server derives the tool's
   name, its description, a JSON Schema for its input, a default selection set for its
   result, and its read-only or destructive hint. The generic half (`thunderforge-mcp`)
   knows nothing of worlds; it calls a `ToolExecutor`. It is marked
   `TODO(shared): mcp-tools-from-graphql` and proposed upstream. An app test builds the tools
   from the merged schema, packs included, so a tag the generator cannot expose fails a test
   rather than startup.
3. **A call runs in process, through the same schema, as the person.** The executor builds a
   GraphQL request and runs it with the person's `AuthenticatedUser` and `is_admin` forced to
   `false`. Every resolver's own permission checks apply unchanged. The checks run in a fixed
   order: the instance switch and the account's standing, then the rate limit (a token bucket
   per connection: 60 a minute, burst 20), then the scope, then the reach check, then the
   schema. Every call is audited, refused or not.
4. **Reach is checked before anything runs.** Every id in the arguments, inputs included, is
   mapped to its world through a closed table of argument names (`ID_KINDS`, plus a per-tool
   table for a bare `id`). The call is refused when a world is outside the grant, when the
   world's Game Master has turned the capability off (players connecting, players writing,
   Game Masters connecting, a Game Master's character writing that character), when a
   character connection tries to write another actor, or when an id argument is of a kind
   the table does not know. An honesty test calls every read tool with another world's ids
   and expects every call refused. It was checked to fail when the grant is wrong.
5. **The instance is its own OAuth authorisation server, as a stopgap.** People sign in to
   ThunderForge, so ThunderForge issues the tokens. It serves protected-resource metadata
   (RFC 9728), dynamic client registration and PKCE (S256 only), and a consent page. Access
   tokens are opaque: 32 random bytes, stored as SHA-256 hashes, and valid for one hour.
   The bearer door answers `403` while assistants are switched off, and `401` with a
   `WWW-Authenticate` pointing at the metadata when there is no live token. The switch and
   each token's grant are cached for five seconds, so a revocation takes effect within five
   seconds. The server lives in `server/mcp/oauth/` behind small traits, marked
   `TODO(shared): mcp-oauth-authorization-server`, and is proposed upstream so moving it is a
   swap.
6. **Serving uses the shared crates.** `mbr-mcp-http` mounts `/mcp` with host checks, a body
   limit, our bearer layer and the metadata route. `mbr-mcp-core` provides the result
   budget and the schema compaction.

## Alternatives Considered

- **Hand-written MCP tools** (R3). Rejected by the owner: they are a second API that has to
  be kept in step with GraphQL.
- **One generic "run this GraphQL" tool** (R3). It bypasses opt-in and scopes, so an assistant
  could call anything the person can.
- **Generating the tools at build time into source** (R3). That is a second artefact to keep
  fresh, when the running schema already carries everything needed.
- **A const table of exposed fields** (R1). It works, but it is a second list beside the
  resolvers. It was kept as the fallback in case the SDL route failed, and it did not fail.
- **Passing the grant into `require_world_member` and `actor_in_world`** (R5). Those are sync
  functions that receive only a connection, so every caller would change.
- **Filtering results after execution** (R5). The data has already been read by then, and a
  filtered list still leaks counts.
- **JWT access tokens via `mbr-auth-jwt`** (R7). Revoking one needs a deny list or waits out
  its expiry.
- **An external identity provider** (R7). Self-hosted operators would have to run one.
- **Personal access tokens pasted by hand** (R7). There is no consent page and no standard
  client flow.

## Consequences

- Exposing a field is a one-line, reviewable change. The surface tables
  (`mcp_surface_tables.rs`) and their test make sure every root field is either tagged or
  listed with a reason. A field that runs the table, such as a dice roll for the Game Master,
  combat, or turn order, is denied outright and cannot be tagged.
- An assistant's write is an ordinary mutation and arrives through the normal event flow.
  The executor records it as AI-assisted, so it can be shown as such.
- Each call costs a schema execution and one cached token lookup. The rate limit is a
  constant, not a setting.
- While the authorisation server stays local, the instance carries OAuth code it would
  rather share. The upstream proposal is the way out.

## Note (2026-12-19): one fix, both surfaces, and where they still differ

The owner's intent in binding the two is that the web app and assistants share one API, so
a defect is fixed once. That holds for everything a resolver does: its reads, its writes,
its validation and its permission checks run unchanged for both, because an assistant's
call is a GraphQL request through the same schema (Decision 3). Spec 119's import fixes
(proficiency shape, re-import link matching, ritual casting times, hit dice) each changed
the reader, planner or apply step once, and the review page and the assistant tools both
had the fix.

What an assistant gets can still differ from the app in four places, all on the MCP side
and all deliberate. A defect in one of them is assistant-only, and its fix is MCP-only:

- **Exposure.** A field is a tool only when tagged (Decision 1). A query the app uses may
  have no tool yet: in spec 119 the assistant saw an imported character as empty until
  `actorStagedLinks` and `stagedContent` were tagged.
- **The default selection.** The app writes its own queries, while a tool selects the
  return type's leaves and its object fields one level down (`selection.rs`). Deeper fields
  are dropped unless marked: `@mcpBody` keeps a whole text out of lists and write answers,
  and `@mcpExpand` (spec 119 T085) selects one more level where an assistant needs it, as
  the import plan's per-row `link` (quantity, uses, choice).
- **The gate before the resolver.** The instance switch, the rate limit, the scope and the
  reach check (Decision 3 and 4) run only for assistants. They can refuse what the app
  allows, never allow what the resolver refuses.
- **What the tool says.** Its description and argument names come from the schema's doc
  comments, so wording written for developers reaches the assistant as written.

So a review of an assistant-visible defect first asks which side it is on: a resolver
fix, or one of these four.

## Note (2026-12-19, spec 121): a fifth place, and the order of the checks

The note above names four places where an assistant can get something different from the
app. There is a fifth:

- **Resolver branches.** Some resolvers check whether an assistant is calling (the
  `McpCall` marker the executor puts on the request), and some reads change when they run
  as a Game Master's character (`auth::viewer::reading_as`). Today each of them attributes
  a write to its assistant, hands out a link that only an assistant asks for, narrows what
  an assistant may do (an actor a player holds is not deleted, a quantity of zero is not
  set), or reads as the character's player. None of them widens access. They are listed,
  each with its reason, in `crates/thunderforge-server/src/mcp/branch_sites.rs`
  (`BRANCH_SITES`). `branch_sites_tests` fails on a branch that is not on the list, so a new
  one is a reviewed choice.

Decision 3 gives the order of the checks as the switch and the account's standing, then
the rate limit, then the scope. In the code the scope comes first. The tool server's
filter (`GrantedScopes` in `mcp/mount.rs`) answers `unknown tool` for a tool outside the
grant before the executor runs, so the switch, standing and rate checks never see that
call. Arguments that cannot be built into a request are refused at the same point. The
executor's own scope check is kept as a second line of defence. "Every call is audited,
refused or not" did not hold for these early refusals until spec 121. Since then the tool
server reports them to the executor (`ToolExecutor::refused_early`), which records them as
`refused`.
