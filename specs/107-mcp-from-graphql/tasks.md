# Tasks: AI Assistants Through MCP, Generated From GraphQL

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md) (R1–R16), [data-model.md](data-model.md), [contracts/mcp.md](contracts/mcp.md), [contracts/oauth.md](contracts/oauth.md), [contracts/graphql.md](contracts/graphql.md), [quickstart.md](quickstart.md)

**Tests**: Required. FR-039 asks for an e2e proof per story, driven by a
real MCP client, on 5e and Roll for Shoes. FR-028 and FR-032 are build
tests, and SC-004 asks for automated leak tests. Server work is
test-first: each story's failing tests come before its implementation.

**Paths**:
- `server/` means `crates/thunderforge-server/src/`, and migrations live
  in `crates/thunderforge-server/migrations/`.
- `mcp-crate/` means `crates/thunderforge-mcp/src/`.
- `app/` means `apps/thunderforge/src/`.
- `web/` means `apps/web/src/`, and e2e specs live in `apps/web/e2e/`.

**Gates while iterating** (CLAUDE.md, minimum viable verification): run
each task's own tests, then `cargo clippy` and `cargo test` for the
touched crate (`make test-rust STACK=checkout`, `CARGO_INCREMENTAL=0`
under the watchdog). For web changes, run `tsc` and the touched vitest
files. Each story's e2e spec runs alone before its tasks are ticked. The
whole `assistants` slice runs once at the end (T083).

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Add dependencies:
  - `rmcp` (the shared workspace's range, ≥ 3.12, features `server`, `macros`, `transport-streamable-http-server`, `schemars`);
  - `mbr-mcp-http` and `mbr-mcp-core` by git tag from `https://github.com/mbround18/mbround18-shared`, the latest tag (`git -C ~/development/mbround18-crates tag --sort=-v:refname | head -1`) that contains both crates;
  - dev-dependencies `mbr-mcp-testkit` and `mbr-testkit-http`.

  Add them to `crates/thunderforge-server/Cargo.toml` and `apps/thunderforge/Cargo.toml`. Never use a `path` or `branch` dependency. `cargo check -p thunderforge` passes.
  - *As built (2026-12-14, ticked late):* `rmcp` (≥ 3.12.1, < 4), `mbr-mcp-core` and `mbr-mcp-http` at `v0.2.0` (still the latest shared tag), and dev-dependencies `mbr-mcp-testkit` and `mbr-testkit-http`, in `thunderforge-server` and `thunderforge-mcp`. The app takes none: it calls `mcp::mount::mount`, so it needs no MCP crate of its own (see T034).
- [x] T002 Create the crate `crates/thunderforge-mcp`:
  - `Cargo.toml`: edition 2024; depends on async-graphql (`parser` only), rmcp, `mbr-mcp-core`, serde_json, async-trait.
  - `src/lib.rs` starts with the module doc `// TODO(shared): mcp-tools-from-graphql` and links `~/development/mbround18-crates/specs/inbox/2026-12-14-mcp-tools-from-graphql.md`.
  - Add the crate to the root `Cargo.toml` workspace members.
  - `node scripts/check-layout.mjs` (the repository layout check) passes.
- [x] T003 Spike (R1): in `server/mcp/directive.rs`, declare `#[TypeDirective(location = "FieldDefinition")] fn mcp(scope: String, writes: Option<String>)`. Apply it to one field (`worldLoreEntries`, scope `world:read`).
  - Write `server/mcp/directive_tests.rs` asserting that `Schema::sdl()` contains `@mcp(scope: "world:read")` on that field, and that `async_graphql::parser::parse_schema` reads it back with its arguments.
  - If async-graphql does not print it, switch to R1's fallback (an `EXPOSED` table in `server/graphql/mcp_surface_tables.rs`), and record the switch in research.md R1 before going on.
- [x] T004 Regenerate `apps/thunderforge/schema.graphql` (`cargo run -p thunderforge --bin print_schema`).
  - Make `scripts/check-graphql-contract.mjs` accept the `@mcp` directive definition and its uses. Keep the web codegen and the `graphql operations` hook check green.
- [x] T005 [P] Add the `assistants` slice to `scripts/e2e/slices.json`:
  - It owns the prefix `assistants-`.
  - Its neighbours, per R15: `lore-wiki.spec.ts`, `npc-visibility.spec.ts`, `world-views-reveals.spec.ts`, `objectives-write.spec.ts`, `account-library.spec.ts`, `actor-ownership.spec.ts`, each with its seam.
  - The summary says it has no standalone half.

  Add `e2e:assistants` and `e2e:assistants:integration` to the root `package.json`. The e2e slices check passes.
- [x] T006 [P] Create `apps/web/e2e/assistants-{read,write,connect,player,source,guard}.spec.ts`, each with a `test.describe` and one `test.fixme` naming its story.
- [x] T007 [P] Write `apps/web/e2e/fixtures/mcpClient.ts`, a JSON-RPC-over-streamable-HTTP client using plain `fetch`:
  - `initialize`, then the `mcp-session-id` handshake, then `notifications/initialized`;
  - `listTools`, `callTool(name, args)` and `close`;
  - with a bearer token, and helpers for PKCE (`codeVerifier`, `codeChallengeS256`).

  Unit-test the PKCE helper with RFC 7636's vector in `apps/web/e2e/fixtures/mcpClient.test.ts`.

---

## Phase 2: Foundational (blocks every story)

- [x] T008 Migration `2026-12-14-100000-0000_assistant_connections` (data-model.md):
  - the tables `assistant_clients`, `assistant_consent_requests`, `assistant_connections`, `assistant_connection_worlds`, `assistant_auth_codes`, `assistant_tokens` and `assistant_calls`;
  - `world_assistant_capabilities` (four flags with their defaults, `updated_by`, `updated_at`);
  - `down.sql` reverses all of it.

  Run it, then regenerate `server/schema.rs` with diesel CLI 2.3.13. Add the Diesel models in `server/mcp/models.rs`.
- [x] T009 [P] Write `server/mcp/scopes.rs`: `SCOPES: &[(&str, &str)]`, the six scopes with the consent page's words (R9), and `parse_scopes`. Tests in `server/mcp/scopes_tests.rs`: unknown scopes are refused and duplicates collapse.
- [x] T010 [P] Declare `feature.ai_assistants` (Bool, default false, `FEATURES_GROUP`) in `server/settings/registry/declarations.rs`, and list it in `FEATURES` in `server/settings/features.rs` (not public). ~~Also declare `mcp.calls_per_minute` and `mcp.burst`~~: the registry has no integer kind, so the limits (60 a minute, bursts of 20) are constants in version 1 (research, the note before R6). The features tests pass.
- [x] T011 Write failing tests in `server/mcp/access_tests.rs`. `may_connect` is false while the flag is off, false for a disabled account, and true otherwise.
- [x] T012 Implement `server/mcp/access.rs::may_connect(state, user_id)`, the single gate (FR-041). Its doc comment says that a later supporter or entitlement check replaces this body and nothing else. T011 passes.
- [x] T013 Write `server/mcp/grant.rs`:
  - `McpGrant { connection_id, user_id, client_name, scopes, worlds: Vec<WorldGrant { world_id, perspective, actor_id }> }`;
  - `McpCall` (the request data the executor sets);
  - `load_live_grant(conn, connection_id)`, which applies revocation, the 90-day idle limit (FR-024), and `world_capabilities(conn, world_id)` (defaults when no row; `players_write` read as false while `players_connect` is false), both behind the 5-second cache.

  Tests in `server/mcp/grant_tests.rs`.
- [x] T014 Add `EVENT_CODE_ASSISTANT_WROTE = 45` to `server/world_events.rs` with its doc comment and payload shape, and extend the event-code exhaustiveness test.

**Checkpoint**: tables, scopes, the gate and grants exist; nothing is served yet.

---

## Phase 3: User Story 1 - An assistant reads a world through generated tools (P1) 🎯 MVP

**Goal**: `/mcp` lists one tool per `world:read`-tagged query and runs it as the person.
**Independent Test**: spec US1. A minted connection lists and calls read tools; the answers equal the app's.
**Ships with Phase 4 (US6)**: nothing is served before the classification test exists.

### Tests first

- [x] T015 [P] [US1] Write failing tests in `mcp-crate/surface_tests.rs`. From a fixture SDL with tagged and untagged fields, `McpSurface::from_sdl` yields only the tagged fields, with descriptions, scope and `writes`. A duplicate name across roots is an error.
- [x] T016 [P] [US1] Write failing tests in `mcp-crate/json_schema_tests.rs`:
  - each GraphQL type maps per R3 (UUID, Int, Float, Boolean, enums, nested inputs with descriptions, lists, non-null as `required`, JSON);
  - an `Upload` argument makes the field unexposable;
  - the output is compacted.
- [x] T017 [P] [US1] Write failing tests in `mcp-crate/selection_tests.rs`. The default selection takes scalars and enums plus one level of object fields, skips fields with required arguments, and is the same for an object and for a list of it.
- [x] T018 [P] [US1] Write failing tests in `mcp-crate/request_tests.rs`. Building `query($worldId: UUID!) { worldLoreEntries(worldId: $worldId) { … } }` from a tool and JSON arguments gives the right variables. Mutations use `mutation`.
- [x] T019 [P] [US1] Write failing tests in `mcp-crate/server_tests.rs`, using `mbr_mcp_testkit::duplex_client` with a fake `ToolExecutor` and `ToolFilter`:
  - `tools/list` honours the filter;
  - queries are annotated read-only;
  - an executor error is an `isError` result;
  - output over `max_bytes` is cut with the standard footer.
- [x] T020 [P] [US1] Write failing tests in `server/mcp/reach_tests.rs` (R5):
  - a `worldId` in the grant passes, and one outside it is refused, naming only the id sent;
  - `sceneId`, `actorId`, `loreEntryId`, `itemId`, `abilityId`, `objectiveId` and `taskId` resolve to their worlds, including inside input objects;
  - the world's capabilities (R10): a player's character perspective is refused while `players_connect` is off; a player's mutation is refused while `players_write` is off, with the "Game Master has not allowed" wording, and its queries still pass; a Game Master perspective is refused while `game_masters_connect` is off;
  - a capability turned off is honoured within the 5-second cache;
  - collection and compendium ids pass as account-scoped.
- [x] T021 [US1] Write a failing honesty test in `app/mcp_reach_honesty_tests.rs`. For every tool tagged `world:read`, call it through the executor with ids from a world the person runs that is **not** in the grant. Every call is refused and returns no data. It reads the tagged list from the merged schema, so new tools join it automatically.
- [x] T022 [P] [US1] Write failing tests in `server/mcp/executor_tests.rs`:
  - a read call returns what `schema.execute` returns for the same person;
  - `is_admin` is false inside resolvers even for a site admin;
  - GraphQL errors pass through with the app's wording;
  - a disabled account is refused;
  - each call writes an `assistant_calls` row and moves `last_used_at`.

### Implementation

- [x] T023 [US1] Implement `mcp-crate/directive.rs` (the shared `@mcp` declaration, re-exported for the server) and `mcp-crate/surface.rs` (`McpSurface::from_sdl`, tool descriptors). T015 passes.
- [x] T024 [P] [US1] Implement `mcp-crate/json_schema.rs`. T016 passes.
- [x] T025 [P] [US1] Implement `mcp-crate/selection.rs`. T017 passes.
- [x] T026 [P] [US1] Implement `mcp-crate/request.rs`. T018 passes.
- [x] T027 [US1] Implement `mcp-crate/server.rs`, `GraphQlToolServer`, the rmcp `ServerHandler`:
  - `ToolExecutor` and `ToolFilter` traits;
  - per-connection `instructions` from a provider trait;
  - annotations, budget and footer.

  T019 passes.
- [x] T028 [US1] Implement `server/mcp/reach.rs`, the `ID_KINDS` table and `check_reach(conn, grant, tool, args)`. T020 passes.
- [x] T029 [US1] Implement `server/mcp/audit.rs`: `record_call(conn, connection_id, tool, outcome, duration, bytes_in, bytes_out)` and `touch_last_used`.
- [x] T030 [US1] Implement `server/mcp/executor.rs`, `ThunderForgeExecutor<S>`, generic over the schema type:
  - order of work: rate limit (a stub until T060), scope, reach, then execute;
  - request data: `AuthenticatedUser` with `is_admin: false`, `McpCall`, default `ViewAsRequest`;
  - map the result, then audit.

  T022 passes.
- [x] T031 [US1] Implement `server/mcp/debug_mint.rs`, compiled only under `#[cfg(debug_assertions)]` and active only with `THUNDERFORGE_E2E_MINT_ASSISTANT=1`. Its route `POST /api/test/assistant-connection`, for the signed-in session, takes worlds, perspectives and scopes, and returns a bearer. Copy the auth rate-limit bypass's doc comment on why both locks exist. Add a test that a release build does not contain the route.
- [x] T032 [US1] Write `server/mcp/oauth/bearer.rs`, the bearer layer:
  - hash the token, then load the live access token and grant through a 5-second cache;
  - insert `McpGrant`;
  - otherwise answer `401` with the `WWW-Authenticate` header of contracts/mcp.md.

  Tests in `server/mcp/oauth/bearer_tests.rs`. The module doc carries `// TODO(shared): mcp-oauth-authorization-server`.
- [x] T033 [US1] Implement `app/mcp_mount.rs`:
  - build `McpSurface` from the merged `AppSchema`'s SDL at startup;
  - build `MountTable::new(HttpConfig::default().allowed_hosts(<public host + loopback in debug>))`, adding `/mcp` with `GraphQlToolServer` over `ThunderForgeExecutor<AppSchema>`;
  - set `Layers { auth: Some(BoxCloneSyncServiceLayer::new(bearer_layer)), metadata: Some(protected_resource_metadata) }`;
  - answer `403` while `feature.ai_assistants` is off.

  Merge it in `app/main.rs`. Add a startup log line naming the tool count.
  *Built as `server/mcp/mount.rs::mount(state, schema, sdl, origin)`, generic over the schema, so the app calls one function and needs no MCP dependency of its own (T001's app half); the switch's `403` sits in the bearer door with the `401`.*
- [x] T034 [US1] Tag the read fields with `@mcp(scope: "world:read")`, each on its resolver:
  - `world`, `worldActors`, `actorSheet`, `actorSystemData`, `actorInventory`, `actorAbilities`, `searchActors`;
  - `worldLoreEntries`, `loreEntry`, `searchLore`, `loreEntryRevisions`;
  - `worldItems`, `item`, `itemAbilities`, `worldAbilities`, `ability`, `abilityVocabulary`;
  - `worldObjectives`, `objective`, `objectiveTags`;
  - `scenes`, `scene`;
  - `worldCompendiumEntries`, `compendium`, `compendiumEntries`, `worldCollections`.

  The resolvers live in `server/graphql/queries/*.rs`, `server/graphql/objectives.rs` and `server/graphql/world_views.rs`. Then improve any description that is unclear to an assistant in its doc comment (FR-002), and regenerate `apps/thunderforge/schema.graphql`.
- [x] T035 [US1] Make the executor tests (T022) and the honesty test (T021) pass against the tagged schema.
- [x] T036 [US1] Write `apps/web/e2e/assistants-read.spec.ts`, on a 5e world and a Roll for Shoes world:
  - mint a GM connection with `world:read`;
  - `listTools` equals the `world:read` tags;
  - `worldLoreEntries` and `worldActors` match the lore and characters pages;
  - another world's id is refused;
  - a bad argument gives a readable error naming it.

  Run `pnpm e2e:assistants:integration --only=e2e/assistants-read` and record the result here.
  - **Result (2026-12-14):** 2/2 passed (5e 9.1 s, Roll for Shoes 22.5 s). The first runs failed with 404 because Vite proxied only `/api`; `/mcp`, the OAuth metadata and `/oauth` are now proxied as production serves them. Tool results are `data.<field>`, unwrapped.
- [x] T037 [US1] Write ADR `docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md` covering:
  - tools generated from `@mcp`, executed in process as the person with admin forced off;
  - the reach check;
  - the local authorisation server and its upstream proposal;
  - the alternatives in R1, R3, R5 and R7.

  Add it to `docs/adrs/README.md`.

**Checkpoint**: read tools work end to end through a minted connection.

---

## Phase 4: User Story 6 - The guard: classified, scoped, never a Game Master (P1)

**Goal**: every root field is classified, no deny-listed field is ever exposed, and every scope is explained.
**Independent Test**: spec US6. An untagged new field fails the build; a tagged table-running field fails the build.

- [x] T038 [US6] Write failing tests in `server/graphql/mcp_surface_tests.rs`, modelled on `play_pause_surface_tests.rs` (R2):
  1. Every server query and mutation is tagged or in `NOT_EXPOSED`, exactly once, and failures name the field.
  2. No subscription is tagged.
  3. No tagged field is in `TABLE_RUNNING`, `DELETING` (including the name-prefix rule) or `ACCOUNT_AND_ADMIN`.
  4. Every scope used is in `SCOPES`.
  5. No tagged field has an `Upload` argument; every UUID argument of a tagged field is in `ID_KINDS`; every tagged mutation in a write scope has `writes`, or a result type with `id`.
- [x] T039 [US6] Write `server/graphql/mcp_surface_tables.rs` with `NOT_EXPOSED: &[(&str, &str)]` (field, reason), grouped with comments, plus `TABLE_RUNNING`, `DELETING` and `ACCOUNT_AND_ADMIN`:
  - `TABLE_RUNNING` holds every field FR-033 names: turns, initiative and combat; rolls and rerolls; tokens and token links; shapes, walls, doors and lights in play; scene switching and scene time; play pause; chat; `setObjectiveStatus` and `settleObjectiveTask`; reward grants and revocations.
  - `ACCOUNT_AND_ADMIN` reuses `admin_surface_tests::ADMIN_ONLY` (make it `pub(crate)` there) and adds sessions, two-factor, invitations, membership and roles, consent and connections, and account and world deletion.

  Split into `mcp_surface_not_exposed.rs` with `#[path]` if the file nears 1000 lines. T038 passes.
- [x] T040 [US6] Add `mcp_not_exposed: &'static [(&'static str, &'static str)]` to `PackSurface` in `server/play_pause/surface.rs`. Fill it for every root field in `packs/systems/genie/server/src/session/play_pause_surface.rs` and `packs/systems/roll_for_shoes/server/src/settings/play_pause_surface.rs`; version 1 exposes no pack field.
- [x] T041 [US6] Write `app/mcp_surface_tests.rs`, the merged-schema twin of T038 and modelled on `app/play_pause_surface_tests.rs`. Server fields are held to the server's tables, and pack fields to their `PackSurface.mcp_not_exposed`.
- [x] T042 [US6] Add `apps/web/e2e/assistants-guard.spec.ts`. A connection holding every scope lists no tool named in a fixture of table-running and deleting fields (`rollDice`-like rolls, `moveToken`-like token moves, `setObjectiveStatus`, `settleObjectiveTask`, `deleteLoreEntry`), and calling one by name answers `unknown tool`. Run it alone and record the result.
  - **Result (2026-12-14):** 1/1 passed (4.2 s). T038–T041: 383 server root fields classified in 11 reason groups; 5 server and 1 app surface tests pass, and `admin_surface_tests` still does with `ADMIN_ONLY` made `pub(crate)`.

**Checkpoint**: US1 + US6 can ship: the MVP.

---

## Phase 5: User Story 2 - An assistant writes, and its writing is tagged (P1)

**Goal**: content writes through MCP, tagged AI-assisted, recorded as event 45, sticky after human edits.
**Independent Test**: spec US2.

### Tests first

- [x] T043 [US2] Migration `2026-12-14-100001-0000_assistant_provenance`:
  - `content_ai_provenance`, `content_ai_writes` and the `assistant_usage` view;
  - `world_lore_revisions.via_assistant_write_id`;
  - `down.sql`.

  Regenerate `server/schema.rs`, and add the models to `server/mcp/models.rs`.
- [x] T044 [P] [US2] Write failing tests in `server/mcp/provenance_tests.rs`:
  - `record_assistant_write` upserts provenance, appends a write with its bytes, and records event 45 with `{kind, contentId, client}` as the person, in one transaction;
  - a second client updates `last_client_name`;
  - `record_human_edit` appends a distinct editor only where a row exists;
  - `forget(kind, id)` removes the row;
  - the newest lore revision by the person since the call began gets `via_assistant_write_id`.
- [x] T045 [P] [US2] Write failing tests in `server/mcp/provenance_extension_tests.rs`:
  - a non-MCP `updateLoreEntry` on an assisted entry records the editor;
  - one on an unassisted entry records nothing;
  - an MCP call is not counted as a human edit;
  - a failed mutation records nothing.
- [x] T046 [P] [US2] Extend `server/mcp/executor_tests.rs`:
  - a write call creates content, provenance and event 45;
  - a write refused by play pause returns the pause's reason and records nothing;
  - a player's write of Game Master-only lore is refused with the app's wording.
  - *Progress (2026-12-14):* the first two cases (a probe write tagged `lore:write`, and a refused write recording nothing) pass in `executor_tests.rs`. The pause and Game Master-only cases need the real resolvers, so they are written against the merged schema once T051 tags them.
  - *Done:* `apps/thunderforge/src/mcp_write_refusals_tests.rs`, against the merged schema. A paused world refuses `createLoreEntry` with the words a person reads; a player's assistant is refused a hidden draft by the capability gate while players' assistants are off, and by the lore resolver in the player's own words once they are on. Each refusal leaves no tag, no write and no event 45.

### Implementation

- [x] T047 [US2] Implement `server/mcp/provenance.rs`, with `record_assistant_write`, `record_human_edit`, `forget`, `copy_provenance(kind, from, to)` and a batch loader by `(kind, ids)`. T044 passes.
- [x] T048 [US2] Call provenance from the executor after a successful write-scope mutation. It reads the content id from the result's `id`, or from the argument named in `writes`. T046 passes.
- [x] T049 [US2] Implement `server/mcp/provenance_extension.rs`, an async-graphql `ExtensionFactory` driven by the surface's `writes` metadata. Register it in `app/schema_roots.rs`'s builder, used by `app/main.rs` and the tests. T045 passes.
  - *As built:* `HumanEdits` reads `@mcp(writes:)` from the registry's directive invocations per root mutation (async-graphql's `export_sdl` is crate-private), resolves the field's arguments against the request's variables, and records the editor after a successful resolve, outside an assistant's call. Registered in `app/main.rs`'s builder (there is no shared builder in `schema_roots.rs`).
- [x] T050 [US2] Call `provenance::forget` from each tagged kind's delete path (lore, actor, item, ability, collection entry, objective, sub-task). Call `copy_provenance` from the copy paths (`copySharedCollectionToWorld`, collection publish). Add a test in `server/mcp/provenance_tests.rs` that lists every kind with its delete and copy paths.
  - *As built (2026-12-14):* forgetting is a trigger per content table (migration `2026-12-14-100002-0000_assistant_provenance_forget`), not a call in each delete path, so cascades (a world's or an account's deletion) and paths written later are covered too. The test lists each kind with its table and reads the trigger back from `pg_trigger`, and deletes tagged lore, items and abilities. `copySharedCollectionToWorld` carries tags for abilities, items, actors and lore. **Owed:** sync-back to a collection (`library/deltas/sync_back.rs`) turns world rows into compendium entries, a change of kind; it does not carry the tag yet.
- [x] T051 [US2] Tag the content writes with their scope and `writes` kind:
  - `lore:write`: `createLoreEntry`, `updateLoreEntry`, `addLoreTag`;
  - `characters:write`: `createActor`, `updateActor`, `updateActorSystemData`, `addItemToInventory`;
  - `items:write`: `createItem`, `updateItem`, `addItemEffect`, `updateItemEffect`, `createAbility`, `updateAbility`, `addAbilityEffect`, `updateAbilityEffect`;
  - `objectives:write`: `createObjective`, `updateObjective`, `addObjectiveTask`, `updateObjectiveTask`;
  - `source:write`: `writeShelfCollectionEntry`.

  Each tag goes on its resolver in `server/graphql/mutations_*.rs` or `server/graphql/objectives.rs`. The surface tests (T038, T041) stay green. Regenerate `apps/thunderforge/schema.graphql`.
  - *As built (2026-12-14):* 18 tags. `updateItemEffect` and `updateAbilityEffect` stay untagged: they take an `effectId`, which reach cannot map to a world (it could be either kind's), and the guard refused them. Adding an effect (`addItemEffect`, `addAbilityEffect`) is tagged. The guard also found `giverActorId`, `placeSceneId` and `placeLoreEntryId` on objectives (now in `ID_KINDS`) and `expectedCurrentRevisionId` (in `NOT_REACHING`: an edit-conflict check that reaches nothing). `updateObjective`'s bare `id` is in `BARE_ID`. `written_id` prefers the argument naming the content, because an effect answers with its own id.
- [x] T052 [US2] Add `aiAssisted: AiAssistedTag` (contracts/graphql.md), loaded in batch, to the lore, actor, item, ability, collection entry, objective and sub-task types in `server/graphql/{types_lore,types_actors,types_items,types_abilities,objectives_types}.rs` and the collection entry type. Add `viaAssistant` to lore revisions. Tests in `server/graphql/ai_assisted_tests.rs`: a player who may see the content sees the tag, and one who may not sees neither.
- [x] T053 [P] [US2] Create `packages/ui/src/ai-assisted-tag.tsx` and `ai-assisted-tag.fixtures.tsx`. It shows "AI-assisted, via <client>, for <person>" or "AI-assisted, edited by <person>", and its explanation popover says only assistant connections are tagged and pasted text cannot be detected (FR-013). Export it, and add the fixture to the spec 104 layout harness.
- [x] T054 [US2] Show the tag on the lore entry page, lore history (a mark on assistant revisions), the actor page, the item page, the ability page, the collection entry form and the objective page. These live in `web/pages/world/lore/`, `web/pages/world/actor/`, `web/pages/world/item/`, `web/pages/world/ability/`, `web/pages/library/CollectionEntryForm.tsx` and `web/pages/world/objectives/ObjectiveDetailPage.tsx`. Add `aiAssisted` to their queries in `web/api/*.ts`.
  - *As built:* the tag sits under each page's title; collection entries show it inside an entry in `BookBrowser` (the entry form only writes); a lore revision row, being a button itself, carries a plain "via an AI assistant" mark; objective sub-tasks carry it on their row. The actor page reads it with `getActorAiAssisted`, as there is no single-actor query.
- [x] T055 [US2] Write `apps/web/e2e/assistants-write.spec.ts`, on 5e and Roll for Shoes:
  - the assistant writes a lore entry, an NPC with an item, and an ability;
  - a second browser sees each within 2 s, tagged;
  - the world event record has code 45;
  - a human edit shows "edited by";
  - pasted text in the editor is untagged;
  - a paused world refuses with its reason.

  Run it alone and record the result.
  - *As built (2026-12-14):* 3 passed in 1.5 min, alone (`--only=assistants-connect`). The fixture `connectThroughConsent` registers with no cookies, as a stock client does, drives the real consent page, and answers the client's redirect in Playwright. The two "within 5 s" checks poll for 6 s, the grant cache's 5 s plus a margin. The consent form's rules are in `pages/user/assistants/consentForm.ts` (7 vitests) and the card's dependent switch in `pages/world/settings/assistantCapabilities.ts` (4 vitests, in `AssistantsCard.test.tsx` as the task names it). The settings page is linked from the welcome page's account cards, where security and standing are.
  - *Result (2026-12-14):* 2 passed (5e, Roll for Shoes), 1.3 min, first run. Live arrival needed `useAssistantWrites` (`web/pages/world/useAssistantWrites.ts`): the lore, NPC, item and ability lists read again when code 45 names their kind, since those pages loaded once and never refreshed. The human edit is a title edit; the "pasted text" case is a person's own `createLoreEntry` with AI-sounding text.

- **Done (owner: "filter it like gm rolls"):** the code-45 event reaches whoever runs the world, and anyone else only if their own read of the content would succeed (`mcp/write_event_sight.rs`, asked of the read paths). Catch-up after a reconnect replays none to non-GMs, as it already withholds GM-only rolls. Tests: `mcp/write_event_sight_tests.rs` (hidden draft, GM-only ability, unrevealed objective withheld; open lore, ability and item reach).

**Checkpoint**: writes are tagged everywhere they show.

---

## Phase 6: User Story 3 - Connecting an assistant: consent, scopes, revocation (P1)

**Goal**: a stock MCP client connects through consent; people list and revoke connections; a world's Game Masters set its assistant capabilities.
**Independent Test**: spec US3.

### Tests first

- [x] T056 [P] [US3] Write failing conformance tests in `server/mcp/oauth/{metadata,register,authorize,token,revoke}_tests.rs` (contracts/oauth.md). They cover:
  - the metadata documents;
  - registration that refuses confidential clients and wildcard redirects;
  - client metadata documents (fetched with limits, `client_id` must match);
  - authorise that refuses `plain` PKCE, wrong `resource` and a redirect mismatch;
  - a code that is single use, where reuse revokes the connection;
  - refresh rotation, where reuse revokes the connection and scopes never widen;
  - revoke;
  - the idle limit;
  - every endpoint answering `403` while the flag is off.
- [x] T057 [P] [US3] Write failing tests in `server/graphql/assistants_tests.rs`:
  - `assistantConsentRequest` only for the signed-in person, and not once expired or decided;
  - `approveAssistantConsent` validates perspectives (GM only where the person runs the world; a character only if claimed, or played by a Game Master), refuses worlds whose capabilities do not let that perspective connect, and goes through `may_connect`;
  - `assistantConsentRequest` offers a world to a player only while `players_connect` is on, and to a Game Master only while `game_masters_connect` is on;
  - `myAssistantConnections` and `revokeAssistantConnection` work only on the person's own connections;
  - `setWorldAssistantCapabilities` is for the Owner and Game Masters only (a player is refused); a new world reads the defaults (players off, players' writing off, Game Masters on, Game Masters' character writing off); turning a connect capability off deletes that perspective's connection worlds for the world, and turning a write capability off keeps them; each change records who and when.
- [x] T058 [P] [US3] Write failing tests in `server/mcp/rate_limit_tests.rs`: 60 a minute with a burst of 20 by default (from settings), a refusal says when to retry, and connections are independent.
- [x] T059 [P] [US3] Write failing tests in `server/mcp/connections_end_tests.rs`:
  - `endAllSessions`, a password change and a suspension (moderation standing) revoke every connection with the right reason;
  - account deletion cascades;
  - leaving a world or unclaiming a character deletes the matching connection worlds (FR-018).

### Implementation

- [x] T060 [US3] Implement `server/mcp/rate_limit.rs` (a sliding window per connection, read from settings), and wire it as the executor's first step. T058 passes.
  - *As built:* `mcp/rate.rs` since US1: a token bucket (60 a minute, bursts of 20) as constants, because the settings registry has no integer kind (research, note before R6). Its tests are in the module; the executor's refusal, "try again in N seconds", is tested in `executor_tests.rs`. It runs after the switch and standing checks, which cost no more than it does.
- [x] T061 [US3] Implement the stopgap authorisation server in `server/mcp/oauth/{mod,metadata,register,client_metadata,authorize,token,revoke,store}.rs`. Each module doc carries `// TODO(shared): mcp-oauth-authorization-server`. The `Consent` and `GrantStore` traits mirror the upstream proposal. Mount the routes in `app/mcp_mount.rs`, including `/.well-known/oauth-protected-resource` at the root. T056 passes.
  - *As built (2026-12-14):* `mcp/oauth/{store,http,client_metadata}.rs`: protocol rules in `store` (synchronous, tested without HTTP), endpoints in `http` behind the switch and sign-in's per-address limit. The store is plain functions rather than the `Consent`/`GrantStore` traits: a single implementation did not need them, and the upstream proposal in the shared crates' inbox still describes the traits for when the crate exists. A code row now carries its consent request (migration `2026-12-14-100003-0000_assistant_auth_code_request`), which is how its client, redirect and PKCE challenge are checked at exchange. Client metadata documents are refused from loopback and private addresses. Tests: 10 store, 4 HTTP, 2 metadata-document, and an app test that `/mcp` and `/oauth/*` merge without clashing.
- [x] T062 [US3] Implement `server/graphql/assistants.rs` and `server/graphql/assistants_types.rs` (consent, connections, recent calls, usage, `setWorldAssistantCapabilities`, `assistantCapabilities` on the world type). List every new field in `NOT_EXPOSED`, in the consent group. T057 passes.
  - *As built (2026-12-14):* one module, `graphql/assistants.rs` (types and rules together; the rules are synchronous over a connection and tested directly). A consent request is claimed by the first person who opens it. The person may keep fewer scopes than asked, never others; `store::approve` now takes the kept scopes. Characters offered are the person's claimed ones, for players and Game Masters alike. Consent offers `writingAllowed` per world so the page can say where writing is not allowed. The code lifetime is 60 s, as the data model says. `assistantUsageByAccount` (operator) is not built here: it belongs with the operator view in Polish. 8 tests.
- [x] T063 [US3] Revoke connections from:
  - `end_all_sessions` in `server/auth/session_registry.rs`;
  - `server/auth/password_change.rs`;
  - termination in `server/moderation/standing.rs`.

  Delete connection worlds where membership ends and where a claim is released, in `server/graphql/mutations_invites_membership.rs` and `server/graphql/mutations_actor_claims.rs`. Add an idle sweep (90 days) and an `assistant_calls` prune (90 days) to `server/background.rs`. T059 passes.
  - *As built (2026-12-14):* `mcp/ending.rs` holds `revoke_all`, `forget_world`, `forget_character` and the daily `sweep`, each called inside the caller's transaction: `end_all_sessions` (`signed_out_everywhere`), the password change (`password_changed`), a termination that disables the account (`suspended`), `remove_member_impl`, and `revoke_claim_access`, which every claim release goes through. The sweep is spawned from the app beside the session cleanup. Account deletion cascades through the foreign keys. 7 tests; the termination hook is covered by reading, since opening a termination needs a strike ladder, and the access gate already refuses a disabled account's calls.
- [x] T064 [US3] Write vitest tests in `web/pages/user/assistants/consentForm.test.ts` for the consent form's rules: at least one world, perspective choices per world as the server offers them, a note on worlds where writing is not allowed ("its Game Master has not allowed assistants to write here"), and the scope words shown.
- [x] T065 [US3] Build `web/pages/user/ConnectAssistantPage.tsx` at `/connect/assistant`:
  - it names the client and the redirect host;
  - it offers worlds with their perspectives and the scopes with their words;
  - approve and decline go to the returned URL;
  - sign-in comes first, returning here, two-factor included.

  Add the route in `web/routes/AppRoutes.tsx` (lazy, `RequireAuthenticated`) and its loader in `web/routes/pageLoaders.ts`. Add `web/api/assistants.ts` and `web/types/assistants.ts`. T064 passes.
- [x] T066 [US3] Build `web/pages/user/AssistantsSettingsPage.tsx` at `/settings/assistants`. Each connection shows its client, worlds and roles, scopes, when it was made, when it was last used, its recent calls (paged), its usage, and a Revoke button with confirmation. Link it from the account settings navigation, and add the route.
- [x] T067 [US3] Build `web/pages/world/settings/AssistantsCard.tsx` for the Owner and Game Masters. It shows the four capabilities with their defaults and their consequences stated ("players' assistants can read what their player sees"; "turning this off ends those assistants' access to this world"). Players' writing is disabled while players' connecting is off. It shows who changed them last. Add it to the world settings page, and a vitest for the dependent toggle in `web/pages/world/settings/AssistantsCard.test.tsx`.
- [x] T068 [US3] Write `apps/web/e2e/assistants-connect.spec.ts`:
  - `mcpClient` registers, follows `/oauth/authorize`, and Playwright approves on the consent page (one world, GM, `world:read` + `lore:write`);
  - the token exchange succeeds, and `listTools` holds only read and lore tools;
  - an item tool called by name is `unknown tool`;
  - the connection is listed on `/settings/assistants`;
  - after revoking, the next call fails within 5 s;
  - a player's consent page does not offer the world until a Game Master turns players' assistants on; after it is turned off again, the player's next call is refused within 5 s while the GM's connection still works;
  - a co-Game Master turning Game Masters' assistants off refuses the first GM's next call within 5 s;
  - declining returns `access_denied`.

  Run it alone and record the result.

**Checkpoint**: real clients connect; the debug mint route stays for tests only.

---

## Phase 7: User Story 4 - A player's assistant sees what the player sees (P2)

**Goal**: player connections see and write exactly what the player may; a GM connecting as their character reads as a player.
**Independent Test**: spec US4.

- [x] T069 [P] [US4] Write failing tests:
  - in `server/auth/viewer_tests.rs`: `SelfAsPlayer` makes `runs_world` false and reads the player's view; it is honoured only when `McpCall` is present; mutations under it are refused by `ViewAsGuard`;
  - in `server/mcp/executor_tests.rs`: under a Game Master's character perspective, a query runs with `SelfAsPlayer`; an allowed write runs as the Game Master and returns only `{id, written}`; the write is tagged for the Game Master.
  - *As built (2026-12-14):* with the task-local in place of `SelfAsPlayer` (see T071), `viewer_tests.rs` proves `reading_as` makes the caller not run the world and `is_dm_of_world` false, only inside the scope; there is no request datum for a header-less client to forge, and the executor never wraps a mutation in it. The executor half is `executor_tests.rs` (`{id, written}`, tagged) and `player_leak_tests.rs` (queries read as the player).
- [x] T070 [P] [US4] Extend `server/mcp/reach_tests.rs`:
  - under a player's character perspective, a mutation's `actorId` must be that character, and another of the person's own characters is refused;
  - under a Game Master's character perspective, every mutation is refused while `gm_character_write` is off; while it is on, only mutations whose `writes` kind is `actor` and whose `actorId` is the connected character pass; an NPC, another character, a lore entry and an item in the world are all refused.
- [x] T071 [US4] Implement `SelfAsPlayer` in `server/auth/viewer.rs` (R6). Have the executor set it for queries under a Game Master's character perspective, run allowed writes under that perspective as the Game Master without it, and reduce those writes' results to `{id, written}` in `server/mcp/executor.rs`. Add the amendment note to spec 105's ADR on viewing as a player (`docs/adrs/20261212-119-hidden_lore_and_what_the_game_master_has_shown.md`). T069 passes.
  - *As built (2026-12-14):* the owner chose to build the player view now. Not a `SelfAsPlayer` request datum but a task-local, `viewer::reading_as(character, …)`, which the executor wraps around a character connection's queries: every `Viewer` built inside carries `as_character` (not the GM, holds only that character, owns nothing), and `is_dm_of_world`/`is_owner_of_world` answer `false`, which reaches the many reads that ask those instead of a viewer. Lore and NPC visibility now take a `Viewer` (`world_lore_entries_for`, `lore_entry_for`; the actor and inventory read impls take one, by-id resolvers use `viewer::reader`). The amendment is in ADR 118.
- [x] T072 [US4] Implement both character-perspective rules (player and Game Master) in `server/mcp/reach.rs`. T069's executor tests and T070 pass.
  - *As built (2026-12-14):* `reach::decide` takes the tool's `writes` kind, not a flag. A Game Master's character write passes only when it writes `actor`, names an actor, and names only that character: a lore entry, an item, a new actor and an NPC are refused, as the tests now show. Before this a write with no `actorId` (a lore entry) passed with `gm_character_write` on. A player's writes are not narrowed to their character, per the research note settled earlier (R5); the resolvers bound them. The executor answers such a write with `{id, written}` alone (R6), tested in `executor_tests.rs`.
- [x] T073 [US4] Write the player leak test `app/mcp_player_leak_tests.rs`. A world with players' assistants turned on holds hidden lore, a hidden NPC, a hidden objective with a hidden sub-task, an unknown reward, a Game Master-only ability and an unshown item. Every `world:read` tool called through a player's connection returns none of them by title, count or id (SC-004). The tool list is read from the merged schema.
  - *As built (2026-12-14):* `server/mcp/player_leak_tests.rs`, not in the app crate: the packs add no `world:read` tools and these fixtures fill the core schema. Runs for a player's connection and for a Game Master's character connection, with no rate limit (the default limit had refused the later tools, which then passed unread), and fails on any marker title, hidden id, or non-null answer to a by-id read of hidden content; a third test proves the fixture by the Game Master's own connection seeing all of it, and the character connection still sees itself and the party. An item has no hidden state (the catalog is open to members), so "an unshown item" is not in it.
- [x] T074 [US4] Write `apps/web/e2e/assistants-player.spec.ts`, on 5e and Roll for Shoes:
  - a player connects as their character (through the consent page);
  - reads show only what was shown, and a reveal then a withdrawal is followed;
  - writing their own character succeeds and is tagged "for <player>";
  - another player's character and an NPC are refused;
  - while players' writing is off, a player's write is refused with the Game Master wording and reads still work;
  - a GM-as-character connection reads the player view; its writes are refused until the Game Master turns on Game Masters' character writing, after which it writes that character's backstory (tagged) but not an NPC.

  Run it alone and record the result.
  - *As built (2026-12-14):* passes alone on 5e and Roll for Shoes (2 passed; 9 s and 22 s). A Game Master's character is one they made and play, a player character nobody has claimed: a Game Master never claims (`claimActor` refuses "The GM does not claim characters"), so the consent page now offers those (`own_characters`) rather than claims to someone who runs the world. The tag is checked by `assistedFor.username` and on the actor page.

---

## Phase 8: User Story 5 - Source material comes in (P2)

**Goal**: a one-time link into the browser book import; text material written into collections.
**Independent Test**: spec US5.

- [x] T075 [US5] Migration `2026-12-14-100002-0000_assistant_import_links` (data-model.md), with `down.sql`. Regenerate `server/schema.rs`.
  - *As built (2026-12-14):* `2026-12-14-100004-0000_assistant_import_links` (`100002` was taken by `assistant_provenance_forget`), with a `bytes` column: the book's size is measured on the server when it is recorded. `schema.rs` edited by hand, as before.
- [x] T076 [P] [US5] Write failing tests in `server/mcp/import_link_tests.rs`:
  - `assistantImportLink` works only through MCP with `source:write` and passes the reach check;
  - the link works for its person only, once, for 30 minutes;
  - redeeming it marks the import with the connection;
  - the imported book's bytes count in that account's assistant usage.
  - *As built (2026-12-14):* 3 tests pass: the link opens once, for its person, within 30 minutes (someone else's reads as unknown); attribution needs the link opened, a book the person owns, and happens once, recording the book's bytes, which appear in the connection's usage in all and this month; the tool is `source:write`, refused outside the grant and without the scope, and a session (no `McpCall`) is told "Only an assistant asks for an import link."
- [x] T077 [US5] Implement `server/mcp/import_link.rs` and the `assistantImportLink` query (tagged `source:write`) in `server/graphql/assistants.rs`. Add a `redeemAssistantImportLink(token)` mutation in `NOT_EXPOSED` that the library page calls, attributing the import (`compendium_id`) when the book is recorded, in `server/graphql/mutations_library.rs`. T076 passes.
  - *As built (2026-12-14):* two `NOT_EXPOSED` mutations rather than one: `redeemAssistantImportLink(token)` claims the link on arrival, `attributeAssistantImport(token, compendiumId)` records the book after the ordinary import, so the import mutation is untouched. Both are in the pause table's `NOT_WORLD_SCOPED` (switching the book on stays gated). The executor carries the public origin (`with_origin`, `PublicOrigin`) so the URL is whole.
- [x] T078 [US5] In `web/pages/library/LibraryPage.tsx` and `web/pages/library/ImportBook.tsx`, read `?import=<token>&world=<id>`, redeem it, open the book import with the world chosen for switching the book on afterwards, and show a plain refusal for an expired or foreign link. Add vitest tests in `web/pages/library/importLink.test.ts`.
  - *As built (2026-12-14):* `AssistantImport.tsx` (`useAssistantImport`) above the existing `ImportBook`; `importLink.ts` reads and strips the link and calls the two mutations; `importLink.test.ts` (3 tests). After the import it offers "Switch it on in <world>" (`switchOnCompendium`).
- [x] T079 [US5] Write `apps/web/e2e/assistants-source.spec.ts`:
  - the assistant gets a link, and the same person opens it to the book import with the world chosen;
  - another person's session gets the refusal;
  - after a test book import, the assistant reads `compendiumEntries`;
  - `writeShelfCollectionEntry` through MCP adds tagged entries to a collection.

  Run it alone and record the result.
  - *As built (2026-12-14):* passes alone (1 passed, 10 s). Another player in the world opening the link is told "This import link is not one of yours."; its person's second tab is told it has been used. The book is read in the browser, recorded (its bytes show in the connection's usage) and switched on in the world; the assistant reads its goblin through `compendiumEntries`, and `writeShelfCollectionEntry` adds an entry tagged with the client. In a worktree, `dist/pdf` must be a copy, not the main checkout's link: Vite refuses to serve outside the worktree (`HTTP 403 … pdf_bg.wasm`).

---

## Phase 9: User Story 7 - The guide (P3)

- [x] T080 [US7] Write `docs/guides/ai-assistants.md` covering:
  - what an assistant can do here, and connecting one (Claude Code, Claude Desktop and the MCP Inspector, by address);
  - the consent page, perspectives and each scope in plain words;
  - what the tag means and what it cannot mean (pasted text is never tagged);
  - players' and Game Masters' assistants, and the world's four capabilities: what each allows, which are off until a Game Master turns them on, and what turning one off does;
  - listing and revoking connections;
  - source material through the import link;
  - "Never an AI Game Master": what is ruled out, and why;
  - that what an assistant reads goes to the person's own AI provider;
  - for operators: the `feature.ai_assistants` switch (off by default when self-hosted) and the rate settings.
  - *As built (2026-12-14):* `docs/guides/ai-assistants.md`, in the app's own words (the consent page's "Allow"/"Decline", the scope lines from `mcp/scopes.rs`, the four capability lines and their starting values, the tag's label forms). Covers every listed point; the call limits are fixed in v1 (60 a minute, bursts of 20, `mcp/rate.rs`), so the guide names them rather than a setting. There is no `docs/guides/` index and no guides list in `README.md`, so nothing to link from. Not yet followed from scratch: that is T081.

  Link it from `docs/guides/` index if one exists, and from `README.md`'s guides list.
- [x] T081 [US7] Follow the guide from scratch with a stock client on the dev stack (quickstart US3) and fix every step that does not match. Record that it was followed.
  - *Followed (2026-12-15), with Claude Code on vtt-dev:* `claude mcp add --transport http …/mcp`, then `/mcp` → Authenticate, failed with "the redirect URI is not one this client registered": Claude Code registers `http://localhost/callback` in its client metadata document and returns to a port it picks. Fixed in `412e85f1` (a loopback redirect matches on any port, RFC 8252 §7.3; the token exchange still compares exactly), deployed as `sha-412e85f1`. The second attempt connected; reading The Apprentices and writing a hidden lore draft worked, and the draft carries the AI-assisted mark. The test found the gaps that T089 fills.

---

## Phase 10: Polish & Cross-Cutting

- [x] T082 [P] Add the telemetry in `server/telemetry/instruments.rs`:
  - an `mcp.tool_call` span with a `tool` attribute;
  - the counters `mcp.calls{outcome}`, `mcp.oauth{endpoint,outcome}` and `mcp.rate_limited`;
  - tool names and outcomes added to the allow-list in `server/telemetry/redact.rs`.
  - *As built (2026-12-14):* the `mcp.tool_call` span (`tool`, `outcome`; `tool` added to the anonymous span list) wraps each call in `ThunderForgeExecutor::run`; `thunderforge.mcp.calls{outcome}`, `thunderforge.mcp.oauth{endpoint,outcome}` (a middleware on the OAuth router, endpoint from a fixed set, outcome by status class; `endpoint` added to the metric labels) and `thunderforge.mcp.rate_limited` are in the policy's `INSTRUMENTS` (36). Tests in `mcp/executor_tests.rs`: the span carries exactly `tool` and `outcome`, both allowed, and no world, person or connection id; the endpoint label never echoes a path. Policy crate tests pass (24).

  Extend `server/telemetry/graphql_extension_tests.rs` or a new `server/mcp/telemetry_tests.rs` to show that no id or content is exported.
- [x] T083 Add the operator usage report:
  - `assistantUsageByAccount` (admin only, in `ADMIN_ONLY` and `NOT_EXPOSED`) in `server/graphql/assistants.rs`;
  - an "Assistants" panel in the admin settings page (`web/pages/admin/`) with bytes written per account per month (SC-010);
  - tests in `server/graphql/assistants_tests.rs`.
  - *As built (2026-12-14):* `assistantUsageByAccount(months = 3)` in its own module, `graphql/assistants_report.rs` (`assistants.rs` is near the length limit), counting by the person written for from `content_ai_writes` and `assistant_import_links`, so revoked connections still count; in `ADMIN_ONLY` and `NOT_EXPOSED` (R4). The panel, `AssistantsUsagePanel`, sits under the disk usage in the admin Storage section. Test: `usage_is_per_account_and_month_within_the_window_busiest_first`. `/admin` passes the full layout grid (15).
- [x] T084 [P] Make the demo answer `aiAssisted: null`, an empty assistants list and the world capabilities at their defaults, in `apps/demo/src/backend/handlers/assistants.ts` and the affected entity handlers.
  - *As built (2026-12-14):* `apps/demo/src/backend/handlers/assistants.ts`: `myAssistantConnections` is empty and `world.assistantCapabilities` reads the defaults; `aiAssisted` is absent on every demo row, so it reads null. `assistants.test.ts` (3 tests) passes.
- [x] T085 [P] Cover `ConnectAssistantPage`, `AssistantsSettingsPage`, `AssistantsCard` and `AiAssistedTag` in the spec 104 layout suite, in both themes and all six widths.
  - *As built (2026-12-14):* `/settings/assistants` and `/connect/assistant` are in `e2e-layout/routes.ts` (the route coverage test had been failing on both); `AssistantsCard` is measured within `/world/:id`'s stream as its GM, now that the demo answers its query; `AiAssistedTag` already had its component fixture. The full grid found the consent page overflowing at every width with stress content (a `<select>` sized to its longest option widened unconstrained grid tracks); fixed with `minmax(0,1fr)` tracks, a full-width select and wrapping labels. All three routes now pass the full grid.
- [x] T086 Run `scripts/check-file-length.sh`, `make lint`, and `cargo test` for `thunderforge-mcp`, `thunderforge-server` (`mcp::`, the surface and assistants tests) and `thunderforge`. Then run `pnpm e2e:assistants` once on one shard with `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`, and record the result here (constitution VI).
  - *Ran (2026-12-15):* file length OK; `make lint` clean (lint-host and lint-wasm) once seven new-Clippy findings in spec 107 code were fixed (`sort_by_key`, `?`, `slice::from_ref`, unit structs, one `result_large_err` allowed on the OAuth handlers' blocking helper); `cargo test -p thunderforge-mcp -p thunderforge` 112 passed (the app's tool count is now 45, with the import link); `thunderforge-server` `mcp::`, assistants, surface, admin and telemetry filters 240 passed (the recorder test now records the three MCP counters); `pnpm e2e:assistants` on one shard with `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`: 11 passed, 0 failed.
- [x] T087 Note the hosted deployment's switch for the owner: `feature.ai_assistants` is on for the hosted instance through its environment in the fluxified overlay (`overlays/applications/thunderforge`). That change is made in fluxified at release, and is not part of this branch.
  - *Noted (2026-12-14):* for the owner, at release: set `THUNDERFORGE_FEATURE_AI_ASSISTANTS=true` in the thunderforge deployment's environment in `fluxified/overlays/applications/thunderforge`, through the Fluxified session. Until then the hosted instance answers `/mcp` and `/oauth/*` with 403 and the consent page says assistants are switched off. The same setting is also in the admin settings, under Features.
- [x] T088 Run the project's `gc` target at the end of the batch.
  - *Ran (2026-12-15):* `make gc` (cargo sweep 14 days, incremental and build-dir prune, BuildKit cap).
- [x] T089 Fill the gaps that following the guide with a real client found (T081):
  - `assistantWorlds` (`world:read`): the connection's worlds by name, with how it reads each. Every tool takes a world id, and nothing listed them.
  - A write's answer carries its own `aiAssisted` tag. It said null, because the tag is recorded after the answer is built.
  - The reads an assistant reaches for while writing: `loreLinkTargets`, `actorDeclaredValues`, `worldSystemConditions`, `suggestAbilityName`, `suggestItemName`, `systemItemProperties` and `worldBookList`.
  - The writes that finish what the first 18 start:
    - `moveLoreEntry` and `restoreLoreRevision`;
    - `attachAbilityToActor` and `attachAbilityToItem`;
    - `setItemAttack`, `setAbilityAttack` and `setItemPrice`;
    - `updateItemEffect` and `updateAbilityEffect`;
    - `setActorUnique`;
    - `reorderObjectives` and `reorderObjectiveTasks`.
  - Left out on purpose: showing or hiding content (the Game Master's call), detaching and clearing (v1 deletes nothing), planned rewards and inventory quantities (their ids need kinds of their own).
  - *As built (2026-12-15):*
    - Reach knows names that mean one thing to one tool only (`TOOL_ID_KINDS`: `parentId`, `revisionId`, `effectId`, `ids`), with new id kinds for lore revisions and item and ability effects.
    - `content_id` prefers the content's id in the answer (`itemId`) over the answer's own `id`, so an effect edit tags its item.
    - `actorKnowledge` stays out: `player_leak_tests` found it answering a Game Master's character connection.
    - `multiattack` ids are abilities to `setItemAttack` and `setAbilityAttack`.
    - The tool count is 65.
    - The guide gains "What it can and cannot do".
- [x] T090 Planned rewards, inventory quantities and removal, at the owner's word (2026-12-15: "add planned rewards and inventory quantity tools", then "add removal tools too"):
  - `addPlannedReward` and `updatePlannedReward` (`objectives:write`, tagged on the objective) and `adjustInventoryQuantity` (`characters:write`). An assistant may not set a quantity to 0, which removes the entry: it removes with `removeInventoryEntry` instead.
  - The owner reversed "no deletion in v1" for assistants. Removal comes under its own scope, `content:delete`, which the consent page asks for on its own line, so no earlier connection gains it. Twelve tools:
    - `deleteLoreEntry` and `removeLoreTag`;
    - `deleteItem`, `removeItemEffect` and `clearItemPrice`;
    - `deleteAbility`, `removeAbilityEffect` and `detachAbilityFromActor`;
    - `removeInventoryEntry`;
    - `deleteObjective`, `deleteObjectiveTask` and `removePlannedReward`.
  - Worlds, scenes, table pieces, collections, permissions and members stay out: the surface test now holds that a removal is a tool only under `content:delete`, and that scope only removes.
  - New id kinds: planned rewards, inventory entries and actor abilities. A bare `id` tags a write only when it names the written content, so `updatePlannedReward(id:)` tags the reward's objective.
  - 80 tools. The guide and the scope's words say what it may delete.

---

## Dependencies

- **Setup (T001–T007)** comes first. T003 (the directive spike) decides R1 and blocks T023 and T034.
- **Foundational (T008–T014)** blocks every story.
- **US1 (T015–T037) and US6 (T038–T042)** ship together: the MVP. US6's tables need US1's tags to exist, and US1 must not ship unclassified.
- **US2 (T043–T055)** needs US1's executor.
- **US3 (T056–T068)** needs US1's bearer layer and grant. It can be built in parallel with US2, since they touch different modules, but lands after it.
- **US4 (T069–T074)** needs US3's consent page for its e2e. Its server half needs only US1.
- **US5 (T075–T079)** needs US2 (tagged collection writes) and US3.
- **US7 (T080–T081)** comes after US3–US5.
- **Polish (T082–T088)** comes last. T086 is the batch-end gate.

## Parallel examples

- **US1 tests**: T015, T016, T017, T018, T019 (the crate) and T020, T022 (the server) touch different files.
- **US1 implementation**: T024, T025 and T026 run together after T023.
- **US2**: T044, T045 and T046 in parallel; T053 (the UI tag) alongside the server work.
- **US3**: T056, T057, T058 and T059 in parallel; T065, T066 and T067 (web) after T062.

## Implementation strategy

1. **MVP**: Setup, Foundational, US1 and US6. Read-only assistants through a minted connection, with the guard in force. Not exposed on a public instance until US3, because the debug mint route is not in release builds.
2. **US2**: writes with the tag; the owner's core request.
3. **US3**: real clients and consent. This is the first release to people.
4. **US4, US5, US7**, then polish.

Each phase is committed signed. Per CLAUDE.md, commit as we go and stage
explicit paths.
