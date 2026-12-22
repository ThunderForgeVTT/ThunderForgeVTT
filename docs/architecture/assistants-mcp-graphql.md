# AI assistants: MCP, OAuth and the GraphQL bridge

**Written:** 2026-12-19
**Last verified against:** `32f326b8` (main), and spec 121 (2026-12-19) for the gaps it closed
**Decisions:** [ADR-121](../adrs/20261214-121-mcp_from_graphql_and_oauth.md) (tools from
GraphQL, run as the person, OAuth stopgap), [ADR-118](../adrs/20261212-118-reading_a_world_as_one_of_its_members.md)
and its amendment (a Game Master's assistant reads as their character),
[ADR-000](../adrs/20260501-000-durable_objects_with_graphql_event_driven_sync.md) (GraphQL is
the one write path), [ADR-001/005](../adrs/20260504-001-rest_auth_with_db_backed_cookie_sessions.md)
(cookie sessions), [ADR-125](../adrs/20261218-125-third_party_credentials.md) (tokens we
issue are hashed, never encrypted).

An AI assistant (Claude, or any MCP client) reaches ThunderForge through `/mcp`. It
does not get a second API. Each tool is a GraphQL root field tagged `@mcp`, and each
call runs that field through the same schema and resolvers the web app uses, as the
person who connected the assistant. What differs is how the caller proves who they
are, a gate that runs before the resolvers, and how the tool's query is shaped.

## 1. Context: two callers, one schema

```mermaid
flowchart LR
    Browser["Web app in a browser"]
    Client["MCP client"]
    subgraph Server["Axum server: apps/thunderforge"]
        Session["Cookie session and CSRF check"]
        GQL["/api/graphql and /api/ws"]
        OAuth["/oauth/* and /.well-known/*"]
        Door["/mcp bearer door"]
        Tools["GraphQlToolServer"]
        Exec["ThunderForgeExecutor"]
        Schema["AppSchema: one set of resolvers"]
        Listen["Listen task: cursor poll, woken by NOTIFY"]
    end
    PG[("PostgreSQL")]
    Browser -- "session cookie" --> Session --> GQL --> Schema
    Client -- "OAuth flow" --> OAuth
    Client -- "Authorization: Bearer" --> Door --> Tools --> Exec
    Exec -- "in process, as the person" --> Schema
    Schema --> PG
    OAuth --> PG
    PG -- "world_events row and NOTIFY" --> Listen
    Listen -- "worldEventCreated subscription" --> Browser
```

Where this lives:

- Cookie session: `crates/thunderforge-server/src/auth_middleware.rs`
  (`resolve_authenticated_user`, `require_authenticated_user`,
  `require_authenticated_user_even_if_disabled`, `require_csrf_for_session`). The
  session id lives in a private `session` cookie and is looked up in `user_sessions`.
- `/api/graphql`: `apps/thunderforge/src/main.rs` (`graphql_handler`, which puts the
  `AuthenticatedUser`, `LastEvent` and `ViewAsRequest` on the request). The schema is
  built in the same file with the `ViewAsGuard`, `HumanEdits` and telemetry
  extensions.
- `/mcp` and the OAuth routes: `apps/thunderforge/src/mcp_mount.rs` (`assistants`),
  which calls `crates/thunderforge-server/src/mcp/mount.rs` (`mount`) and merges
  `crates/thunderforge-server/src/mcp/oauth/http.rs` (`router`).
- Bearer door: `crates/thunderforge-server/src/mcp/oauth/bearer.rs` (`require_grant`).
- Tool server: `crates/thunderforge-mcp/src/server.rs` (`GraphQlToolServer`).
- Executor: `crates/thunderforge-server/src/mcp/executor.rs` (`ThunderForgeExecutor`).
- Event flow: resolvers record `world_events` rows
  (`crates/thunderforge-server/src/world_events.rs`, `record_world_event_inner_pg`, and the
  `world_events_notify_trigger`); `crates/thunderforge-server/src/network/listener.rs`
  (`spawn_listen_task`) reads them by cursor and fans them out per world; the
  subscription filter is in `crates/thunderforge-server/src/graphql/subscriptions.rs`.
  See AGENTS.md, section 6.

An assistant's write is an ordinary mutation, so it reaches other clients the same way
a person's write does. The executor adds one more event, code 45, that marks the write
as AI-assisted (section 4).

## 2. Connecting: OAuth

The instance is its own OAuth authorisation server (ADR-121, Decision 5). A person
signs in to ThunderForge with their cookie session and consents on a ThunderForge page;
the MCP client gets an opaque bearer token.

```mermaid
sequenceDiagram
    autonumber
    participant C as MCP client
    participant P as Person's browser
    participant S as ThunderForge
    C->>S: POST /mcp with no token
    S-->>C: 401 and WWW-Authenticate resource_metadata, or 403 if switched off
    C->>S: GET /.well-known/oauth-protected-resource
    C->>S: GET /.well-known/oauth-authorization-server
    C->>S: POST /oauth/register, or a client_id that is a metadata URL
    S-->>C: 201 client_id, public client, no secret
    C->>P: open /oauth/authorize with S256 challenge, resource, scope, state
    P->>S: GET /oauth/authorize
    S->>S: check redirect, S256, resource, scopes, then store consent request for 10 min
    S-->>P: 302 to /connect/assistant?request=id
    P->>S: approveAssistantConsent over /api/graphql, signed in by cookie
    S->>S: gate, kept scopes, chosen worlds, then store connection and a code for 60 s, hashed
    S-->>P: 302 to redirect_uri with code and state
    P->>C: code
    C->>S: POST /oauth/token with code, redirect_uri, client_id, code_verifier
    S->>S: gate, then code once only, then same client and redirect, then SHA-256 of verifier matches
    S-->>C: access token for 1 h and refresh token, stored as SHA-256 hashes
    C->>S: POST /mcp with Bearer token
    S->>S: switch, then token to live grant, each cached 5 s
```

Where this lives:

- Metadata: `crates/thunderforge-server/src/mcp/oauth/http.rs`
  (`authorization_server_metadata_for`, `resource_metadata`) and
  `crates/thunderforge-server/src/mcp/mount.rs` (`protected_resource_metadata`, also
  served by `mbr-mcp-http` at `/mcp/.well-known/oauth-protected-resource`, outside the
  door). Only `S256` and the `none` client auth method are advertised.
- Registration: `oauth/http.rs` (`register`) and `oauth/store_pg.rs` (`register_pg`).
  Client ID metadata documents: `oauth/client_metadata.rs` (`resolve`, `refuse_host`).
  Redirect rules: `oauth/store.rs` (`check_redirect`, `redirect_matches`): `https`,
  `http` only to loopback (any port), or a private-use scheme; no wildcard, no fragment.
- Authorise: `oauth/http.rs` (`authorize`), `oauth/store.rs` (`check_authorize`:
  `response_type=code`, `code_challenge_method=S256`, a challenge of 43+ characters,
  `resource` equal to this server's `/mcp`, scopes from `scopes::parse_scopes`, default
  `world:read`), `oauth/store_pg.rs` (`begin_pg`, `CONSENT_LIFETIME` = 10 minutes).
- Consent: the page `/connect/assistant` (`oauth/http.rs`, `CONSENT_PAGE`) decides through
  `crates/thunderforge-server/src/graphql/assistants.rs` (`approve_assistant_consent`:
  `gate`, `check_scopes`, `check_choices`) and `oauth/store_pg.rs` (`approve_pg`,
  `CODE_LIFETIME` = 60 seconds). `check_choices` offers a world as Game Master only to
  someone who runs it, and as a character only for the person's own characters (a
Game Master's unclaimed player characters, or a player's claimed ones), each only where
the world's capabilities allow (`offered_worlds`).
- Token: `oauth/http.rs` (`token`, which runs `access::may_connect_given` before the
  exchange) and `oauth/store_pg.rs` (`exchange_code`: a reused code revokes the
  connection; `refresh`: the refresh token rotates, a reused one revokes the
  connection, and scopes can never change). Secrets: `oauth/tokens.rs` (`new_secret`:
  32 random bytes; `hash_secret`: SHA-256; `ACCESS_LIFETIME` = 1 hour). The response
  carries `Cache-Control: no-store`.
- The door: `oauth/bearer.rs` (`require_grant`). `403` with `SWITCHED_OFF_BODY` while
  `feature.ai_assistants` is off; `401` with `www_authenticate` when the header is
  missing or the token has no live grant (`tokens::grant_for_access_token`,
  `grant::load_live_grant`). Both answers are cached for `grant::CACHE_FOR` (5 seconds).
  A connection that ends is forgotten from that cache at once on every process (spec
  124 R1): the cache is the process's `grant::GrantCaches` (`AppState::assistant_grants`);
  triggers on `assistant_connections` and `assistant_connection_worlds` notify
  `assistant_connection_ended` (payload: the connection id) at commit, and the server's
  one wake listener (`network/listener.rs`) forgets that connection. The request that
  ends it also forgets it here at once, and a listener that reconnects forgets every
  grant. A connection unused for 90 days (`grant::IDLE_LIMIT`) is revoked when next
  presented.
- Every OAuth endpoint answers `403` while the switch is off (`oauth/http.rs`,
  `switched_off`) and is rate limited per address like sign-in
  (`auth_middleware::rate_limit_auth_requests`).
- Connections also end when the person's sessions, password, standing, membership or
  claim end: `crates/thunderforge-server/src/mcp/ending.rs`, tested in
  `mcp/connections_end_tests.rs`. That each ending is refused at the door within a
  second, here and on another process: `mcp/connection_paths_tests.rs`.
- The token endpoint checks the client before reuse detection (spec 124 R8): a used
  code or a replaced refresh token presented by another client is `invalid_grant` and
  ends nothing.
- Refusals of someone else's connection, or of anything belonging to one (another
  person's picture job or D&D Beyond import, another's connection's calls), are
  recorded in `connection_refusals` (who asked, kind, a fixed path name, when; never the
  target) and counted as `thunderforge.connections.refusals` by kind and path
  (`crates/thunderforge-server/src/connection_refusals.rs`). Past 30 in 10 minutes, a
  person gets the rate-limit answer on those paths until the window passes. On the
  assistant surface, a picture job or D&D Beyond import id reaches only among the
  caller's own (`reach::own_world_of`), so another person's reads, word for word, as an
  id that leads nowhere (spec 124 R4).

Tests: `mcp/oauth/http_tests.rs`, `mcp/oauth/store_tests.rs`, `mcp/oauth/bearer_tests.rs`,
`mcp/grant_tests.rs` (`the_cache_serves_for_five_seconds_and_no_longer`),
`mcp/connection_paths_tests.rs`.

## 3. Tools are generated from the schema at startup

```mermaid
flowchart TD
    Tag["Resolver tagged @mcp with scope and writes"]
    Marks["Output fields marked @mcpBody or @mcpExpand"]
    SDL["AppSchema printed as SDL"]
    Parse["McpSurface::from_sdl"]
    Desc["ToolDescriptor per tagged root field"]
    Name["name: the field name"]
    Text["description: doc comment plus scope"]
    Input["input schema: field arguments plus max_bytes"]
    Sel["default selection set"]
    Hint["hints: query read-only; a removal or discard destructive"]
    Fail["Startup fails on a malformed or misplaced tag"]
    Tables["Surface tables test: tagged or NOT_EXPOSED, deny lists"]
    Tag --> SDL
    Marks --> SDL
    SDL --> Parse
    Parse --> Desc
    Parse --> Fail
    Desc --> Name
    Desc --> Text
    Desc --> Input
    Desc --> Sel
    Desc --> Hint
    SDL --> Tables
```

Where this lives:

- The directives: `crates/thunderforge-mcp/src/directive.rs` (`mcp`, `mcp_body`,
  `mcp_expand`, `read_mcp_directive`), re-exported for resolvers by
  `crates/thunderforge-server/src/mcp/directive.rs`.
- Generation: `crates/thunderforge-mcp/src/surface.rs` (`McpSurface::from_sdl`,
  `describe`, `ToolDescriptor::mcp_description`, `ToolDescriptor::annotations`,
  `McpSurface::mark_destructive`). The service says which mutations are destructive:
  `mount.rs` (`surface_from_sdl`, `is_destructive`) marks every `content:delete` tool and
  the writes in `DISCARDING` (spec 121). It
  returns a `SurfaceError` for a malformed tag, a duplicate name, a tag on a
  subscription or a non-root type, or an argument named `max_bytes`. Input schema:
  `crates/thunderforge-mcp/src/json_schema.rs` (`field_input_schema`).
- Default selection: `crates/thunderforge-mcp/src/selection.rs` (`default_selection_for`):
  every scalar and enum field of the return type with no required arguments, and each
  object field one level down with its own leaves. `@mcpBody` fields are kept only on the
  type a query returns. A field marked `@mcpExpand` one level down is selected with its
  own scalar leaves, and nothing deeper (`scalar_leaves`). Unions select
  `__typename` and each member's leaves.
- The request: `crates/thunderforge-mcp/src/request.rs` (`build_request`): the client sends
  arguments only, never a query. Unknown arguments are refused; `max_bytes` is dropped.
- Mounting: `crates/thunderforge-server/src/mcp/mount.rs` (`mount`), called from
  `apps/thunderforge/src/mcp_mount.rs` (`assistants`), which panics at startup if the
  SDL does not make a valid set of tools.
- Surface tables: `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`
  (`NOT_EXPOSED` with a reason per field; deny lists `TABLE_RUNNING`, `DELETING`,
  `DELETING_PREFIXES`, `ACCOUNT_AND_ADMIN`; `WRITES_UNTAGGED`), checked by
  `crates/thunderforge-server/src/graphql/mcp_surface_tests.rs` and, for the schema merged
  with packs, `apps/thunderforge/src/mcp_surface_tests.rs`.
- Tool count: `apps/thunderforge/src/mcp_mount.rs`,
  `the_merged_schema_makes_the_read_tools` asserts 181 tools: the two adopt decisions
  on staged content are tools (spec 121 US7), declining and revisiting are not;
  `rollBackActor` is a tool (spec 121 T039); and spec 123's eight Discord tools (below).

### Spec 123: a world's connections to Discord

Two scopes of their own, because they reach beyond the world, to a Discord server
and channel: `connections:read` (`worldDiscordConnection`) and `connections:write`
(`registerDiscordServer`, `unregisterDiscordServer`, `startWorldSession`,
`endWorldSession`, `setDiscordPostChoices`, `postRecapToDiscord`,
`setDiscordRoleLossChoice`). The named exceptions, each in its table with its
reason:

- `GAME_MASTER_ONLY` (`mcp/reach.rs`): all eight. A Trusted Player's assistant, or a
  Game Master's character connection, is refused; the refusal names what was asked.
- `WRITES_UNTAGGED` (`mcp_surface_tables.rs`): the seven writes. A registration, a
  session's start or end, a post choice, a recap posted as it stands and the
  role-loss choice are not content, so nothing is marked AI-assisted.
- `NOT_WORLD_SCOPED` (`play_pause_surface_tables.rs`): the same writes, and the
  invite and role-limit mutations, are the Game Master's setup and stay allowed in a
  paused world; `joinWithDiscordInvite` refuses a paused world in its own joining
  transaction.
- `NOT_EXPOSED` and `ACCOUNT_AND_ADMIN`: a person's own Discord link
  (`myDiscordLink`, `unlinkDiscord`), the companion's operator card
  (`discordCompanion`), and invites and role limits (`sendDiscordInvite`,
  `revokeDiscordInvite`, `joinWithDiscordInvite`, `discordInvites`,
  `discordGuildMembers`, `discordInvite`, `discordRoleLimits`, `setDiscordRoleLimit`,
  `clearDiscordRoleLimit`, `dismissDiscordRoleLoss`): account and membership
  administration, never a tool. The session and post reads (`worldSession`,
  `worldPostsToDiscord`) are not offered yet.
- `BRANCH_SITES` (`mcp/branch_sites.rs`): `graphql/mutations_roll.rs` labels a roll made through an
  assistant as from the assistant, so a Discord channel can say where it came from.
  Attribution only.

Requests from Discord itself are not MCP calls: the companion writes them to
Postgres and the server decides them with the linked person's identity through the
same functions the app uses (`discord::requests`).

## 4. A tool call

The order below is the order in the code. Steps 1 to 6 and 18 run outside the
executor; steps 7 to 17 run in `ThunderForgeExecutor::run`.

```mermaid
sequenceDiagram
    autonumber
    participant C as MCP client
    participant D as Bearer door
    participant T as GraphQlToolServer
    participant E as ThunderForgeExecutor
    participant G as AppSchema resolvers
    participant DB as PostgreSQL
    C->>D: tools/call with Bearer token
    D->>D: switch on (403), live grant (401), host and body checks
    D->>T: request with McpGrant attached
    T->>T: tool exists and its scope is granted, else "unknown tool"
    T->>T: build_request: arguments to query plus default selection
    T->>E: on either refusal, refused_early: audit row, then the refusal
    T->>E: execute
    E->>DB: switch and account standing, read on every call
    E->>E: rate limit per connection
    E->>E: scope in grant
    E->>DB: reach: every id to its world, capabilities, role
    E->>G: run query as the person, is_admin false
    G->>DB: resolver permission checks, reads and writes
    G-->>E: data or errors
    E->>DB: on a tagged write, AI-assisted tag and event 45
    E->>E: a GM's character write keeps only id and written
    E->>DB: audit row, refused or not
    E-->>T: data or the refusal
    T-->>C: JSON cut to max_bytes with a skipped footer
```

Where this lives:

- Step 2: `oauth/bearer.rs` (`require_grant`). Host check and the 1 MiB body limit come
  from `mbr-mcp-http` (`HttpConfig::allowed_hosts`, default body limit, checked after
  auth); the allowed hosts are `mount.rs` (`allowed_hosts`): the public host, plus
  loopback in a debug build.
- Step 4: `crates/thunderforge-mcp/src/server.rs` (`GraphQlToolServer::call`) with the
  filter `mount.rs` (`GrantedScopes`). `tools/list` uses the same filter, so a
  connection lists only the tools its scopes allow. A tool outside the grant, an
  unknown tool, or arguments `build_request` refuses are handed to
  `ToolExecutor::refused_early` (`executor.rs`), which records a `refused` audit row with
  the name cut to 100 characters (spec 121, G7).
- Step 5: `request.rs` (`build_request`).
- Step 7: `executor.rs` (`run_unaudited`) calling `crates/thunderforge-server/src/mcp/access.rs`
  (`may_connect_given`): the `feature.ai_assistants` switch, then
  `moderation::standing::standing_of`. Not cached.
- Step 8: `crates/thunderforge-server/src/mcp/rate.rs` (`ToolLimits::check`): 60 a minute,
  burst 20; the four wiki-import tools (`IMPORT_TOOLS`) have their own 300 a minute, burst
  50. Per process. A poisoned lock refuses the call it meets and is then cleared, and a
  bucket that has refilled is forgotten when a new one is made (spec 121, G8).
- Step 9: `executor.rs`, `grant.scopes.contains(&call.tool.scope)`. Scopes:
  `crates/thunderforge-server/src/mcp/scopes.rs` (`SCOPES`, nine of them).
- Step 10: `executor.rs` (`check_reach`) and `crates/thunderforge-server/src/mcp/reach.rs`:
  `collect_tool_ids` walks every argument, inputs and lists included, using `ID_KINDS`,
  `BARE_ID` (tools whose bare `id` names a kind) and `TOOL_ID_KINDS` (names that mean
  something to one tool only). `NOT_REACHING` and `TOOL_NOT_REACHING` list id-shaped
  arguments that reach nothing on their own. An id-shaped name the tables do not know,
  or a value that is not a UUID, refuses the call. `resolve` and `world_of` map each
  id to its world; an id leading nowhere reads as outside the grant. `decide` then
  refuses a world outside the grant, a capability the world's Game Master has turned
  off (`grant::WorldCapabilities`: players connecting, players writing, Game Masters
  connecting, a Game Master's character writing), a Game Master grant held by someone
  who no longer runs the world, and a Game Master's character connection writing
  anything but its own actor. `game_master_only` then refuses a `GAME_MASTER_ONLY` tool
  (the two adopt decisions and `rollBackActor`) unless every world it reaches is granted as Game Master to
  someone who runs it (spec 121 US7).
- Step 11: `executor.rs` (`execute`): an `AuthenticatedUser` with `is_admin: false`
  and `disabled: false` (step 7 already refused a disabled account), the `McpCall`
  marker, `ViewAsRequest::default()` (the `X-Tf-View-As` header never applies), and the
  public origin. A query under a Game Master's character connection runs inside
  `auth::viewer::reading_as` (ADR-118 amendment); a mutation never does.
- Step 12: the resolvers' own checks, unchanged. The schema extensions (`ViewAsGuard`,
  `HumanEdits`) run as for any request.
- Step 14: an adoption is marked by its resolver instead, since the tool answers with
  the staged piece rather than the row it became
  (`graphql/mutations_staged_content.rs`, `mark_assistant_adoptions`).
- Step 14: `executor.rs` (`record_provenance`, `refresh_tag`) calling
  `crates/thunderforge-server/src/mcp/provenance.rs` (`record_assistant_write_pg`): the tag,
  the write and event 45, in one transaction, after the resolver's own transaction. Who
  hears event 45: `crates/thunderforge-server/src/mcp/write_event_sight.rs`
  (`reaches_player`), used by `graphql/subscriptions.rs`.
- Step 15: `executor.rs` (`written_only`): the full answer could carry what only the
  Game Master sees about that character.
- Step 16: `executor.rs` (`audit`) calling `crates/thunderforge-server/src/mcp/audit.rs`
  (`record_call`): connection, tool, outcome, duration and byte counts; never the
  arguments or the result. One tracing span per call names the tool and the outcome.
- Step 18: `server.rs` (`render_within`, `footer`) with `mbr_mcp_core::budget::Budget`.
  The default budget is `DEFAULT_MAX_BYTES` (40 000) in
  `crates/thunderforge-mcp/src/lib.rs`.

Tests: `mcp/executor_tests.rs` (`a_site_administrator_is_a_member_here`,
`a_world_outside_the_grant_is_refused_before_it_runs`, `nothing_runs_while_the_switch_is_off`,
`a_scope_not_granted_is_refused`, `too_many_calls_are_refused`,
`every_call_is_audited_and_keeps_the_connection_alive`, `a_write_is_tagged_recorded_and_announced`,
`a_game_masters_character_write_answers_its_id_alone_and_is_tagged`), `mcp/reach_tests.rs`,
`mcp/rate.rs` (inline tests), `apps/thunderforge/src/mcp_reach_honesty_tests.rs`,
`apps/thunderforge/src/mcp_write_refusals_tests.rs`, `mcp/mount_http_tests.rs`
(`a_call_outside_the_grant_leaves_a_refused_row`), `mcp/confinement_tests.rs`,
`mcp/staged_adopt_tests.rs`.

## 5. Where an assistant can differ from the web app

A resolver's reads, writes, validation and permission checks are the same for both
callers, so a resolver fix fixes both. ADR-121's note of 2026-12-19 names four places
where an assistant can still see something different, all on the MCP side. The code
has a fifth: resolvers that check for the `McpCall` marker.

```mermaid
flowchart LR
    App["Web app query"] --> Resolver
    Tool["Assistant tool call"] --> Exposure
    Exposure["1 Exposure: only @mcp fields are tools"] --> Wording
    Wording["4 Wording: doc comments become tool text"] --> Gate
    Gate["3 Gate: switch, rate, scope, reach"] --> Selection
    Selection["2 Default selection, @mcpBody, @mcpExpand"] --> Resolver
    Resolver["Same resolvers and permission checks"]
    Marker["5 Resolver branches on McpCall or reading_as"] -.-> Resolver
```

Where this lives: exposure in `surface.rs` (`McpSurface::from_sdl`); wording in
`surface.rs` (`ToolDescriptor::mcp_description`, `annotations`) and `mount.rs`
(`instructions_text`); the gate in `executor.rs` (`run_unaudited`) and `server.rs`
(`call`, filter); selection in `selection.rs`; the marker in the resolvers listed in
the table below.

| # | What differs | Why | Hazard if wrong | Guard today |
|---|---|---|---|---|
| 1 | **Exposure.** A field is a tool only when tagged `@mcp`. | Opt in, one reviewable line (ADR-121, Decision 1). | Security: a tag on a table-running, admin or GM-only field. Correctness: a query the app uses has no tool, so an assistant sees less (spec 119's empty character). | `mcp_surface_tests.rs`: `every_root_field_is_a_tool_or_says_why_not_exactly_once`, `no_tag_sits_on_the_table_on_a_deletion_or_on_administration`, `the_deny_lists_name_real_fields`, `every_scope_used_is_declared`; the app twin `apps/thunderforge/src/mcp_surface_tests.rs`; the count in `mcp_mount.rs` (`the_merged_schema_makes_the_read_tools`). Nothing checks that a query the web app uses has a tool. |
| 2 | **Default selection.** The tool picks fields; the app writes its own queries. | The client sends arguments only, so the server must choose a selection. | Security: a selected or expanded field shows a player something hidden. Correctness: a needed field is two levels down and dropped. | Field visibility is in resolvers (see Hazards, H2). `player_leak_tests.rs` runs every tool, reads under every scope and then every write, through its real selection, and checks that none was missed. `mcp_expand_changes_no_other_tool_s_selection`, `the_dnd_beyond_plan_answers_each_content_row_s_link`, `lore_bodies_are_answered_only_by_root_reads`; `crates/thunderforge-mcp/src/selection_tests.rs`. |
| 3 | **The gate.** Switch, standing, rate limit, scope and reach run for assistants only. | An assistant must never hold more than the person, and the Game Master decides whether assistants are there (ADR-121, Decision 3 and 4). | Security: reach misses an id, so a call touches a world outside the grant. Correctness: the gate refuses what the app allows. | It runs before the resolvers and never skips them, so it can only refuse more. `reach_tests.rs`, `executor_tests.rs`, `mcp_reach_honesty_tests.rs` (`no_tool_reaches_a_world_outside_the_grant`), `tagged_arguments_are_ones_reach_can_check`, `scopes_tests.rs`, `access_tests.rs`. |
| 4 | **Wording.** Tool description and argument names come from doc comments; the server greets each connection with instructions. | One source for the schema and the tools. | Correctness: developer wording, or a wrong hint, misleads the assistant or its client. | `surface_tests.rs` (`tools_carry_description_scope_and_writes`, `the_tool_description_names_its_scope`), `mount_tests.rs` (`the_instructions_say_where_and_as_whom`, `a_connection_that_may_delete_is_not_told_it_cannot`), `mcp_surface_tests.rs` (`every_removal_is_destructive_and_nothing_else_is`), `server_tests.rs` (`mutations_are_destructive_only_when_marked`). |
| 5 | **Resolver branches.** Some resolvers check `ctx.data_opt::<McpCall>()`, and reads under a GM's character run inside `reading_as`. | Attribution of assistant writes, links only an assistant asks for, two narrower rules, and the character view (ADR-118 amendment). | Security: a branch that widens what an assistant may do. Correctness: an assistant-only refusal the app never shows. | `player_leak_tests.rs` for `reading_as`. Narrowing branches have their own tests (`mutations_actor_delete_tests.rs`). Every branch is listed with its reason in `mcp/branch_sites.rs` (`BRANCH_SITES`); `branch_sites_tests.rs` (`every_assistant_branch_is_listed_with_a_reason`) fails on one unlisted or miscounted. |

The closed list is `BRANCH_SITES` in `crates/thunderforge-server/src/mcp/branch_sites.rs`
(spec 121). At `32f326b8` the sites that branched on `McpCall` were: `graphql/assistants.rs` (`assistant_import_link`,
`assistant_worlds`: assistant only), `graphql/sheet_import_link.rs` (assistant only),
`graphql/mutations_actor_delete.rs` (`delete_actor`: an assistant may delete only a
character no player holds or claims), `graphql/mutations_inventory.rs` (a quantity of
zero is refused for an assistant), `dndbeyond/graphql.rs`, `image_generation/graphql.rs`,
`image_generation/candidate_link.rs`, `graphql/image_assets.rs`,
`graphql/mutations_lore_images.rs`, `graphql/lore_assistant_edit.rs`,
`graphql/lore_relationships.rs`, `lore_events.rs` (attribution and links), and
`mcp/provenance_extension.rs` (skips assistant calls). `auth/viewer.rs`
(`reading_as_character`) changes `viewer_for`, `Viewer` and the Game Master checks
inside `reading_as`. Spec 121 adds `graphql/mutations_staged_content.rs` (an adoption
through an assistant marks what it made AI-assisted).

## Hazards and guards

### H1. A tool exposes something a player's assistant should not reach

A tag on a field is a tool for every connection that holds its scope. `GrantedScopes`
filters by scope, not by role, so a player's assistant with `lore:write` lists
`setWorldCalendar`, which only whoever runs the world may call. That is safe because
the resolver still runs as the player and refuses (`graphql/lore_time_place.rs`).
The gate adds no permission: it only refuses. Table-running, administration and
deletion outside `content:delete` cannot be tagged at all
(`no_tag_sits_on_the_table_on_a_deletion_or_on_administration`). A field with no tag and
no `NOT_EXPOSED` entry fails `every_root_field_is_a_tool_or_says_why_not_exactly_once`,
so there is no untagged path that an assistant can reach: `build_request` only builds the
one tagged field, and the client cannot send a query. `actorKnowledge` shows the guard
working: `player_leak_tests` found it answering a GM's character what only the Game
Master sees, and it is now in `NOT_EXPOSED`.

### H2. The selection or `@mcpExpand` pulls a hidden field

The assistant cannot choose its selection; `build_request` uses the tool's own. Every
field in it is one the person could also ask for in a hand-written query to
`/api/graphql` with their cookie, because the web API accepts any query. So for a
connection that reads as the person, field visibility must already be enforced in the
resolvers, and a selection cannot show more than the app's API does. Nothing in the MCP
code relies on the selection to hide data: `@mcpBody` exists to keep answers small, and
`@mcpExpand` to show what an assistant needs.

The exception is a Game Master's character connection. There the person could see
everything in the app, but the assistant must see only the player's view. That view
comes from `reading_as`, which every `Viewer`, `is_dm_of_world` and
`is_owner_of_world` honour. A nested field resolver that decides visibility some other
way (by `created_by`, say) would leak through any selection that reaches it.
`player_leak_tests.rs` is the guard: it runs every `world:read` tool with its real
selection, under a player's connection and a GM's character connection, against hidden
lore, a hidden NPC, a hidden objective, a hidden sub-task, an untold reward and a
GM-only ability. Since spec 121 it covers every tool under every scope, writes
included, and fails if a tool was never called.

The one `@mcpExpand` today is `SheetContentChange.link` (type `SheetContentLink`),
selected by `dndBeyondImportPlan`. That tool is a query under `characters:write`. Reach
treats every tool under a write scope as a write, so a GM's character connection is
refused it unless it names that character's actor, and a player needs the world's
players-write capability. The resolver checks the job is the caller's.

### H3. Reach misses an id

Reach fails closed on names: any argument named `id`, `*Id` or `*Ids` that the tables
do not know refuses the call. `tagged_arguments_are_ones_reach_can_check` makes the same
check on the schema, for UUID-typed arguments as well as id-shaped names, inside input
objects too, so a new argument fails a test before it ships. The honesty test
`no_tool_reaches_a_world_outside_the_grant` calls every tool that takes a world-reaching
id with ids from a world outside the grant, under every scope, and accepts only reach's
own refusal. What it cannot see is tested at the MCP level since spec 121
(`confinement_tests.rs`): tools that reach no world give nothing of another person's,
and every id the tables say "reaches nothing" gives nothing of another world. Every
`JSON` argument is listed with why it carries no reaching id (`JSON_ARGUMENTS`).

### H4. The gate allows what a resolver refuses

It cannot. The gate only returns refusals and then hands the call to the same schema
with the same `AuthenticatedUser`, minus admin. `a_site_administrator_is_a_member_here`
proves `is_admin` is false; `a_players_assistant_is_refused_a_hidden_draft_as_the_player_is`
(`apps/thunderforge/src/mcp_write_refusals_tests.rs`) proves a resolver refusal comes
through in its own words.

### H5. A description leaks GM-only information

Descriptions are static schema text, the same for every connection, so they hold no
world's data. The per-connection `instructions` text names only the granted worlds, the
perspective and the character (`mount.rs`, `Instructions`). The risk is wording that
is wrong, not secret; gaps G1 and G2 were that, and are closed.

### H6. A revoked connection keeps working

The door caches a token's grant for five seconds, and world capabilities are read fresh
on every call (`check_reach` calls `world_capabilities_pg`). `may_connect_given` reads
the switch and the account's standing on every call. A revocation, a disabled account
or a capability turned off therefore holds within five seconds at most.

## Gaps

Each gap was unguarded or weaker than it should have been when this document was
written. Spec 121 (`specs/121-assistant-surface-hardening`) closed all eight; each entry
names the test that now guards it, seen failing before the fix.

- **G1. Removal tools say they are not destructive.**
  **Closed (spec 121).** The service marks them: every `content:delete` tool and the
  writes in `DISCARDING` (`mount.rs`). Guards: `mcp_surface_tests.rs`
  (`every_removal_is_destructive_and_nothing_else_is`), `server_tests.rs`
  (`mutations_are_destructive_only_when_marked`).
  `crates/thunderforge-mcp/src/surface.rs`, `ToolDescriptor::annotations`, sets
  `destructive_hint: false` on every mutation, on the stated basis that "a service
  exposes no deleting field". `content:delete` now exposes removals (`deleteActor`,
  `deleteObjective`, `removeLoreImage` and others). MCP clients use the hint to decide
  whether to ask the person first. `server_tests.rs` asserts `Some(false)`.
  Proposed guard: let the service mark destructive tools (an `@mcp` argument, or a
  rule on `content:delete` in `GrantedScopes`'s crate), and a test in
  `mcp_surface_tests.rs` that every `content:delete` tool has `destructive_hint ==
  Some(true)` and no other tool does.
- **G2. The instructions say "You cannot delete anything".**
  **Closed (spec 121).** Worded from the granted scopes. Guard: `mount_tests.rs`
  (`a_connection_that_may_delete_is_not_told_it_cannot`).
  `crates/thunderforge-server/src/mcp/mount.rs`, `instructions_text`, says it to every
  connection, including one granted `content:delete`; `mount_tests.rs`
  (`the_instructions_say_where_and_as_whom`) asserts the sentence. Proposed guard: word
  it from the granted scopes, and a test that a connection with `content:delete` is not
  told it cannot delete.
- **G3. Reads under write scopes are not leak-tested.**
  **Closed (spec 121).** `leaks_for` runs every query, then every write, with every scope
  and capability, and asserts every tool was called. Guard: the three
  `player_leak_tests.rs` tests.
  `crates/thunderforge-server/src/mcp/player_leak_tests.rs` (`leaks_for`) calls only tools
  with scope `world:read`. Queries under write scopes, such as `dndBeyondImportPlan`
  (the only `@mcpExpand` user), `dndBeyondImportReview`, `dndBeyondImportJob`,
  `actorDndBeyondImportJobs`, `imageGenerationJob` and `imageGenerationStatus`, are not
  called. Write answers for a player's connection are not checked either.
  Proposed guard: run `leaks_for` over every query tool with every scope granted and
  the players-write capability on, and check the answers of write tools with the same
  markers.
- **G4. Tools that reach no world skip the honesty test.**
  **Closed (spec 121).** Guards: `confinement_tests.rs`
  (`account_scoped_ids_of_another_person_give_nothing`,
  `another_players_staged_pieces_stay_theirs`).
  `apps/thunderforge/src/mcp_reach_honesty_tests.rs` (`arguments` returns `None`) skips
  `assistantWorlds`, `compendium`, `compendiumEntries` and `writeShelfCollectionEntry`,
  and reach skips `AccountScoped` ids (`collectionId`, `compendiumId`, `stagedContent`'s
  `playerId`). They rely on their resolvers confining them to the person. Proposed
  guard: an MCP-level test that calls each such tool with another person's collection,
  compendium or player id and expects nothing back.
- **G5. No list of resolver branches on `McpCall`.**
  **Closed (spec 121).** `BRANCH_SITES` (`mcp/branch_sites.rs`) lists each file with its
  line count and reason; ADR-121's note of 2026-12-19 names this fifth place. Guard:
  `branch_sites_tests.rs` (`every_assistant_branch_is_listed_with_a_reason`).
  The sites named in section 5 change behaviour for assistants inside the resolver,
  outside the four places ADR-121's note names. All narrow or attribute today; nothing
  stops one from widening. Proposed guard: a closed-list test, in the style of the
  surface tables, that greps `data_opt::<McpCall>` and `reading_as_character` in
  `crates/thunderforge-server/src` and fails on a site not listed with its reason, and
  a line in ADR-121's note naming this fifth place.
- **G6. Ids that reach nothing, and ids inside JSON, rest on the resolver.**
  **Closed (spec 121).** Guards: `confinement_tests.rs`
  (`ids_that_reach_nothing_give_nothing_of_another_world`, which also fails on a table
  entry with no case) and `mcp_surface_tests.rs`
  (`every_json_argument_is_listed_with_a_reason`, over `JSON_ARGUMENTS`).
  `reach.rs`: `TOOL_NOT_REACHING` (`loreEntryById`, `loreEntryIndex`, `loreEntriesByIds`,
  `loreRevisionDiff`, `loreEntrySection`, `setPlayerCharacterBinding`) and
  `NOT_REACHING` are trusted to be confined by the resolver's SQL. `loreEntryById` has a
  test (`graphql/lore_assistant_tests.rs`,
  `hidden_deleted_foreign_and_made_up_ids_are_answered_alike`); the others have none at
  the MCP level. Values inside `JSON` arguments (`dndBeyondImportPlan`'s `corrections`,
  `writeShelfCollectionEntry`'s `fieldValues`) are walked by name only, so a UUID under
  a key not shaped like an id is not checked. Proposed guard: extend the honesty test to
  send another world's id in each `TOOL_NOT_REACHING` argument (with the granted
  `worldId`) and expect an empty answer, and list `JSON` arguments of tagged fields in
  the surface tables with why they cannot carry a reaching id.
- **G7. Refusals before the executor are not audited.**
  **Closed (spec 121).** `ToolExecutor::refused_early`. Guards: `mount_http_tests.rs`
  (`a_call_outside_the_grant_leaves_a_refused_row`), `server_tests.rs`
  (`early_refusals_reach_the_executor_s_hook`).
  ADR-121 says every call is audited, refused or not. `server.rs`
  (`GraphQlToolServer::call`) answers "unknown tool" for a tool outside the granted
  scopes, and refuses missing or unknown arguments in `build_request`, before the
  executor runs, so these leave no audit row. The executor's own scope check is
  unreachable over HTTP; `a_scope_not_granted_is_refused` calls `executor.run`
  directly. Proposed guard: record these refusals in the audit (through the executor or a
  hook in `GraphQlToolServer`), with a test that drives `/mcp` with a tool outside the
  grant and finds a `refused` row.
- **G8. The rate limiter fails open and never forgets.**
  **Closed (spec 121).** Guards: `rate.rs` (`a_poisoned_lock_refuses_then_recovers`,
  `idle_buckets_are_forgotten_when_a_new_one_comes`).
  `crates/thunderforge-server/src/mcp/rate.rs` (`RateLimiter::check_at`) returns `Ok`
  when its mutex is poisoned, and its `buckets` map keeps an entry per connection for
  the life of the process (`TtlCache` in `grant.rs` prunes; this does not). Proposed
  guard: refuse on a poisoned lock, prune full buckets on insert, and a unit test for
  each.

## Shared crates

`mbr-mcp-http` mounts `/mcp` (`MountTable`, `HttpConfig`, `Layers`: host check, body
limit, our bearer layer, the metadata route outside it). `mbr-mcp-core` provides the
result budget (`budget::Budget`), schema compaction (`schema::compact_value`, used in
`json_schema.rs`) and the read-only annotation (`guard::annotations`). The
generic half, `crates/thunderforge-mcp`, is marked `TODO(shared): mcp-tools-from-graphql`,
and the OAuth server `TODO(shared): mcp-oauth-authorization-server`; both are proposed
upstream (ADR-121).
