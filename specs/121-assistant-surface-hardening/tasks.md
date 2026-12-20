# Tasks: Assistant surface hardening

**Input**: Design documents from `/specs/121-assistant-surface-hardening/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/mcp-surface.md, quickstart.md

**Tests**: Required. The spec asks that each gap's guard test be written first and seen
failing before the fix, wherever the gap is a defect.

## Format: `[ID] [P?] [Story] Description`

## Phase 1: Setup

- [X] T001 Fast-forward the worktree to main, `pnpm install --frozen-lockfile`, symlink `dist/{engine,pdf,combat,dice}` to the main checkout's `dist/`, and confirm the checkout e2e stack (`make e2e-stacks`) is available for `make test-rust STACK=checkout`

## Phase 2: Foundational

None. Each story touches its own files.

## Phase 3: User Story 1 - An assistant is told the truth about what it may do (P1)

**Goal**: G1 and G2. Removals are hinted destructive, and the greeting is worded from the
scopes.

**Independent Test**: `cargo test -p thunderforge-mcp`, and the server's
`graphql::mcp_surface` and `mcp::mount_tests` tests.

### Tests first

- [X] T002 [P] [US1] Rewrite `annotations_follow_the_operation` in `crates/thunderforge-mcp/src/server_tests.rs` as `mutations_are_destructive_only_when_marked`: an unmarked mutation answers `destructive_hint == Some(false)`, and one marked through `McpSurface::mark_destructive` answers `Some(true)`. A query cannot be marked. See it fail to compile or fail
- [X] T003 [P] [US1] Add `every_removal_is_destructive_and_nothing_else_is` to `crates/thunderforge-server/src/graphql/mcp_surface_tests.rs`. Build the surface as `mount` does, with `mcp::mount::surface_from_sdl`. Assert that every `content:delete` tool and every `DISCARDING` tool has `destructive_hint == Some(true)`, every other mutation `Some(false)`, and every query `read_only_hint == Some(true)`. Also assert that each `DISCARDING` entry is a tagged mutation outside `content:delete`. See it fail
- [X] T004 [P] [US1] Add `a_connection_that_may_delete_is_not_told_it_cannot` to `crates/thunderforge-server/src/mcp/mount_tests.rs`. With `content:delete` the greeting must not contain "You cannot delete anything" and must contain "ask the person". Without it, the existing sentence stays. Change `the_instructions_say_where_and_as_whom` to pass scopes. See it fail

### Implementation

- [X] T005 [US1] In `crates/thunderforge-mcp/src/surface.rs`, add `ToolDescriptor.destructive` (false by default), `McpSurface::mark_destructive(&mut self, rule: impl Fn(&ToolDescriptor) -> bool) -> &mut Self` (mutations only), and `annotations()` answering `destructive_hint: Some(self.destructive)` for mutations. Update the doc comment that claims no deleting field is exposed
- [X] T006 [US1] In `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`, add `DISCARDING: &[(&str, &str)]` with `discardGeneratedImage` and `cancelImageGeneration` and their reasons (built: `DISCARDING` lives in `mcp/mount.rs` beside `is_destructive`, since the surface tables are test-only and the mount needs it at run time)
- [X] T007 [US1] In `crates/thunderforge-server/src/mcp/mount.rs`, add `is_destructive(tool)` (`content:delete` or in `DISCARDING`) and `surface_from_sdl(sdl)`, and use the latter in `mount` and `tool_names`
- [X] T008 [US1] In `crates/thunderforge-server/src/mcp/mount.rs`, change `instructions_text(person, client, scopes: &BTreeSet<String>, lines)` so that `writes` and the delete sentence come from the scopes (contracts/mcp-surface.md), and update its caller
- [X] T009 [US1] Run `cargo test -p thunderforge-mcp` and the US1 server tests until they pass

**Checkpoint**: G1 and G2 closed.

## Phase 4: User Story 2 - Every call is accounted for (P1)

**Goal**: G7. Refusals before the executor are audited.

**Independent Test**: `mcp::mount_http_tests` over HTTP.

### Tests first

- [X] T010 [P] [US2] In `crates/thunderforge-mcp/src/server_tests.rs`, add `early_refusals_reach_the_executor_s_hook`. A recording executor sees `refused_early` for a hidden tool, an unknown tool and a bad argument, and the answers are unchanged. See it fail
- [X] T011 [US2] Create `crates/thunderforge-server/src/mcp/mount_http_tests.rs` with `a_call_outside_the_grant_leaves_a_refused_row`. A `world:read` connection with a real access token drives the mounted router with `initialize`, `notifications/initialized`, then `tools/call deleteLoreEntry`. Expect `unknown tool: deleteLoreEntry` and an `assistant_calls` row (`deleteLoreEntry`, `refused`). Add the same checks for a made-up tool name and an unknown argument to a granted tool. See it fail

### Implementation

- [X] T012 [US2] In `crates/thunderforge-mcp/src/server.rs`, add the trait method `ToolExecutor::refused_early(&self, ctx, tool: &str, arguments: &JsonObject, reason: &str)` as a default no-op, and call it in `GraphQlToolServer::call` before each early `failed(...)`
- [X] T013 [US2] In `crates/thunderforge-server/src/mcp/executor.rs`, implement `refused_early`: when the context carries a grant, write `record_call` with `Outcome::Refused`, the name cut to 100 characters, duration 0 and `bytes_in` from the arguments. Add the tracing span and metric as in `run`
- [X] T014 [US2] In `crates/thunderforge-server/src/mcp/oauth/bearer.rs`, add a test-only switch override (`Bearer::with_switch`). In `crates/thunderforge-server/src/mcp/mount.rs`, add `mount_with_switch` (test-support) sharing `mount`'s body, and register `mount_http_tests` in `mount.rs`
- [X] T015 [US2] Run `mcp::mount_http_tests` and `mcp::executor_tests` until they pass

**Checkpoint**: G7 closed.

## Phase 5: User Story 3 - The rate limit holds under failure and over time (P2)

**Goal**: G8.

### Tests first

- [X] T016 [US3] In `crates/thunderforge-server/src/mcp/rate.rs` (inline tests), add `a_poisoned_lock_refuses_then_recovers` and `idle_buckets_are_forgotten_when_a_new_one_comes`, the latter using a test-only `len()`. See both fail

### Implementation

- [X] T017 [US3] In `crates/thunderforge-server/src/mcp/rate.rs`, `RateLimiter::check_at` refuses on `PoisonError` (a one-second wait), calls `clear_poison`, and prunes buckets whose refill reaches `burst` before it inserts a new key. Update the module doc

**Checkpoint**: G8 closed.

## Phase 6: User Story 4 - No assistant reads what its person may not (P2)

**Goal**: G3.

- [X] T018 [US4] In `crates/thunderforge-server/src/mcp/player_leak_tests.rs`, grant every scope, set all four capabilities on, sweep every query tool then every mutation, synthesise required input objects from the tool's input schema, and assert that the set of query tools called equals the set of query tools. Check write answers and errors for markers and hidden ids. See the coverage assertion fail before the sweep is widened. Record whether any leak was found
- [X] T019 [US4] Fix any leak T018 finds in its resolver, never by hiding it in the MCP layer. If there are none, record "none found" — none found: with every scope, every capability, every query and then every write, no marker leaked

**Checkpoint**: G3 closed.

## Phase 7: User Story 5 - Ids outside a world, and ids that rely on the resolver, are proven confined (P2)

**Goal**: G4 and G6.

- [X] T020 [P] [US5] In `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`, add `JSON_ARGUMENTS: &[(&str, &str, &str)]`. In `crates/thunderforge-server/src/graphql/mcp_surface_tests.rs`, add `every_json_argument_is_listed_with_a_reason`, walking arguments through input objects in both directions. See it fail before the table is filled
- [X] T021 [P] [US5] In `apps/thunderforge/src/mcp_surface_tests.rs`, run the same JSON check on the merged schema
- [X] T022 [US5] In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, add `account_scoped_ids_of_another_person_give_nothing`, covering `compendium`, `compendiumEntries`, `writeShelfCollectionEntry` (nothing written), `assistantWorlds` (only the granted world) and `stagedContent` with another player's `playerId` (built in `crates/thunderforge-server/src/mcp/confinement_tests.rs` on the service schema, which holds every tool covered; `assistantWorlds` uses a real connection, since it reads the connection's own worlds; `stagedContent` is `another_players_staged_pieces_stay_theirs`)
- [X] T023 [US5] In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, add `ids_that_reach_nothing_give_nothing_of_another_world`, with one case per `TOOL_NOT_REACHING` entry and `NOT_REACHING` name and a coverage check against both tables. See the coverage check fail before every case exists (built in `crates/thunderforge-server/src/mcp/confinement_tests.rs`; `gameSystemId` is excluded with its reason: a system's name, never a row of a world)
- [X] T024 [US5] Fix any confinement failure T022 or T023 finds in its resolver. If there are none, record "none found" — none found

**Checkpoint**: G4 and G6 closed.

## Phase 8: User Story 6 - Assistant-only branches in resolvers are a closed, reasoned list (P3)

**Goal**: G5.

- [X] T025 [US6] Create `crates/thunderforge-server/src/mcp/branch_sites.rs` (`BRANCH_SITES`) and `crates/thunderforge-server/src/mcp/branch_sites_tests.rs` (`every_assistant_branch_is_listed_with_a_reason`), and register them in `crates/thunderforge-server/src/mcp/mod.rs`. See the scan fail with an empty table, then fill it with reasons
- [X] T026 [US6] Add a dated note to `docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md`. It names the fifth difference (resolver branches, guarded by `BRANCH_SITES`) and corrects the order of checks (the scope filter runs before the executor's switch and rate checks; early refusals are now audited). The Decision text stays as it is

## Phase 9: User Story 7 - The Game Master's assistant adopts staged content when asked (P2)

**Goal**: FR-016 to FR-020. Added by the owner's decision after implementation began.

**Independent Test**: `mcp::staged_adopt_tests` through the executor, the honesty test,
and `dndbeyond-import-assistant.spec.ts`.

### Tests first

- [X] T032 [US7] Create `crates/thunderforge-server/src/mcp/staged_adopt_tests.rs`. A Game Master's own connection (`items:write`) adopts one piece, then adopts all of one player's pieces. Each adopted piece becomes an ability or item, the bringing actor's link points at the world row, there is an `ok` audit row, and there is a `content_ai_writes` row for each adopted piece. Adopt-all leaves a declined piece, another player's piece and a piece staged afterwards as they were. Refusals: a player's connection, a Trusted Player's connection, a Game Master as character, a Game Master without `items:write`, a Game Master of another world, and a world with Game Masters' assistants switched off. Nothing is adopted in any refused case. See it fail (the tools are not tagged yet)
- [X] T033 [P] [US7] In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, add `IdKind::StagedContent` to `ungranted_ids` (a real staged piece in the other world), so both adopt tools join `no_tool_reaches_a_world_outside_the_grant`. Found on the way: `ungranted_ids` had no entry for `ImageJob`, `DndBeyondJob`, `ImageTarget`, `LoreRelationship` or `LoreRelationshipType` (kinds added by specs 112, 113 and 118), so `no_tool_reaches_a_world_outside_the_grant` panicked on a missing key before checking anything; all five are filled in and it passes
- [X] T034 [P] [US7] In `apps/thunderforge/src/mcp_mount.rs`, raise the count in `the_merged_schema_makes_the_read_tools` to 172, and assert that the two adopt tools are tools while decline and revisit are not

### Implementation

- [X] T035 [US7] In `crates/thunderforge-server/src/mcp/reach.rs`, add `IdKind::StagedContent` (`world_of` via `world_staged_content`), `BARE_ID` for `adoptStagedContent`, `TOOL_ID_KINDS` for `adoptAllStagedContent.playerId`, and `GAME_MASTER_ONLY`. In `crates/thunderforge-server/src/mcp/executor.rs`, refuse a `GAME_MASTER_ONLY` tool unless every reached world is granted as Game Master and run by the person
- [X] T036 [US7] In `crates/thunderforge-server/src/graphql/mutations_staged_content.rs`, tag both adopt mutations `@mcp(scope: "items:write")`, word their descriptions as adopting what the Game Master asks for, correct `stagedContent`'s description, and mark each adopted piece AI-assisted when `McpCall` is present. Remove both from `NOT_EXPOSED` in `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`, and list the new branch lines in `crates/thunderforge-server/src/mcp/branch_sites.rs`
- [X] T037 [US7] Regenerate `apps/thunderforge/schema.graphql` and `.sqlx` (`make sqlx-prepare`), and check `reach_tests.rs` still covers every `IdKind`
- [X] T038 [US7] Docs: `docs/guides/dndbeyond-import.md` (the Game Master can ask their assistant to adopt), the architecture document's exposure section and tool count, and every reference to 170 tools

**Checkpoint**: US7 done. 172 tools.

### Follow-up (owner's request, 2026-12-19)

- [X] T039 [US7] rollBackActor exposed, Game Master only: `rollBackActor` is a tool under `characters:write` (writes `actor`, as `acceptDndBeyondImport`), listed in `GAME_MASTER_ONLY`, so the Game Master's own assistant can undo a bad import and import again without the app. `IdKind::ActorImport` (`toImportId`, its actor's world through `world_actors`) in `TOOL_ID_KINDS`; the resolver already refused an import that is not the named actor's. The refusal names what is refused (`Refused::GameMasterOnly { doing }`). `actorImports` was a tool already (spec 118). Tests: `graphql::…::rollback::mcp` (rolls back with play kept, the three refused connections, another world's and another actor's import), `reach_tests::a_rollback_import_id_reaches_its_actors_world`, the honesty map, and the count in `the_merged_schema_makes_the_read_tools`. 173 tools

## Phase 10: Polish and proof

- [X] T027 Update `docs/architecture/assistants-mcp-graphql.md`: the Gaps section marks G1 to G8 closed with their guarding tests, section 3's hint box, section 4's step 4 and audit wording, section 5's table row 5, and the "Last verified against" commit
- [X] T028 Check the tool count (172 after US7): `make test-rust STACK=checkout ARGS="-p thunderforge --bin thunderforge mcp_"`
- [X] T029 Run `make lint-host`, `make lint-wasm` and `node scripts/check-graphql-contract.mjs --schema`, and update `.sqlx` if a query changed (`make sqlx-prepare`)
- [X] T030 Run e2e one file at a time (slice `assistants`): `assistants-guard`, `assistants-connect`, `assistants-read`, `assistants-player`, `assistants-write`, `assistants-lore-tools`, `assistants-lore-linking`, `dndbeyond-import-assistant` and `image-generation-assistant-link`. Record each result. Results, 2026-12-19, one file at a time on one shard: `assistants-guard` 1, `assistants-connect` 3, `assistants-read` 2 (after its read-tool list learned `actorImports`, `actorStagedLinks` and `stagedContent` from specs 118 and 119; it failed on those names first), `assistants-player` 2, `assistants-write` 2, `assistants-lore-tools` 1, `assistants-lore-linking` 1, `assistants-source` 1 (after `dist/pdf` was copied in place of a symlink Vite would not serve), `dndbeyond-import-assistant` 1: all passed. `image-generation-assistant-link` (1) and `image-generation-assistant` (2) skipped themselves: the local image worker is not built here
- [X] T031 Run `pnpm verify`: all 22 checks passed

## Dependencies

- US1 (T002 to T009) and US2 (T010 to T015) share `mount.rs` and `server_tests.rs`, so
  do them in sequence: US1 first.
- US3, US4, US5 and US6 are independent of each other and of US1 and US2.
- US7 comes after US5 (it extends the honesty test) and US6 (it adds branch sites), and
  before Phase 10.
- Phase 10 comes after every story.

## Parallel opportunities

- T002, T003 and T004 are in different files.
- T020 and T021.
- US3 and US6 can run beside US4 and US5. On this box, though, heavy test runs go one at
  a time under the shared lock.

## Implementation strategy

MVP is US1 and US2, the defects a client or an operator sees. Then US3 (a guard defect),
then the coverage stories US4, US5 and US6. Commit after each story.
