# Tasks: Assistant surface hardening

**Input**: Design documents from `/specs/121-assistant-surface-hardening/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/mcp-surface.md, quickstart.md

**Tests**: Required. The spec asks that each gap's guard test be written first and seen
failing before the fix, wherever the gap is a defect.

## Format: `[ID] [P?] [Story] Description`

## Phase 1: Setup

- [ ] T001 Fast-forward the worktree to main, `pnpm install --frozen-lockfile`, symlink `dist/{engine,pdf,combat,dice}` to the main checkout's `dist/`, and confirm the checkout e2e stack (`make e2e-stacks`) is available for `make test-rust STACK=checkout`

## Phase 2: Foundational

None. Each story touches its own files.

## Phase 3: User Story 1 - An assistant is told the truth about what it may do (P1)

**Goal**: G1 and G2. Removals are hinted destructive, and the greeting is worded from the
scopes.

**Independent Test**: `cargo test -p thunderforge-mcp`, and the server's
`graphql::mcp_surface` and `mcp::mount_tests` tests.

### Tests first

- [ ] T002 [P] [US1] Rewrite `annotations_follow_the_operation` in `crates/thunderforge-mcp/src/server_tests.rs` as `mutations_are_destructive_only_when_marked`: an unmarked mutation answers `destructive_hint == Some(false)`, and one marked through `McpSurface::mark_destructive` answers `Some(true)`. A query cannot be marked. See it fail to compile or fail
- [ ] T003 [P] [US1] Add `every_removal_is_destructive_and_nothing_else_is` to `crates/thunderforge-server/src/graphql/mcp_surface_tests.rs`. Build the surface as `mount` does, with `mcp::mount::surface_from_sdl`. Assert that every `content:delete` tool and every `DISCARDING` tool has `destructive_hint == Some(true)`, every other mutation `Some(false)`, and every query `read_only_hint == Some(true)`. Also assert that each `DISCARDING` entry is a tagged mutation outside `content:delete`. See it fail
- [ ] T004 [P] [US1] Add `a_connection_that_may_delete_is_not_told_it_cannot` to `crates/thunderforge-server/src/mcp/mount_tests.rs`. With `content:delete` the greeting must not contain "You cannot delete anything" and must contain "ask the person". Without it, the existing sentence stays. Change `the_instructions_say_where_and_as_whom` to pass scopes. See it fail

### Implementation

- [ ] T005 [US1] In `crates/thunderforge-mcp/src/surface.rs`, add `ToolDescriptor.destructive` (false by default), `McpSurface::mark_destructive(&mut self, rule: impl Fn(&ToolDescriptor) -> bool) -> &mut Self` (mutations only), and `annotations()` answering `destructive_hint: Some(self.destructive)` for mutations. Update the doc comment that claims no deleting field is exposed
- [ ] T006 [US1] In `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`, add `DISCARDING: &[(&str, &str)]` with `discardGeneratedImage` and `cancelImageGeneration` and their reasons
- [ ] T007 [US1] In `crates/thunderforge-server/src/mcp/mount.rs`, add `is_destructive(tool)` (`content:delete` or in `DISCARDING`) and `surface_from_sdl(sdl)`, and use the latter in `mount` and `tool_names`
- [ ] T008 [US1] In `crates/thunderforge-server/src/mcp/mount.rs`, change `instructions_text(person, client, scopes: &BTreeSet<String>, lines)` so that `writes` and the delete sentence come from the scopes (contracts/mcp-surface.md), and update its caller
- [ ] T009 [US1] Run `cargo test -p thunderforge-mcp` and the US1 server tests until they pass

**Checkpoint**: G1 and G2 closed.

## Phase 4: User Story 2 - Every call is accounted for (P1)

**Goal**: G7. Refusals before the executor are audited.

**Independent Test**: `mcp::mount_http_tests` over HTTP.

### Tests first

- [ ] T010 [P] [US2] In `crates/thunderforge-mcp/src/server_tests.rs`, add `early_refusals_reach_the_executor_s_hook`. A recording executor sees `refused_early` for a hidden tool, an unknown tool and a bad argument, and the answers are unchanged. See it fail
- [ ] T011 [US2] Create `crates/thunderforge-server/src/mcp/mount_http_tests.rs` with `a_call_outside_the_grant_leaves_a_refused_row`. A `world:read` connection with a real access token drives the mounted router with `initialize`, `notifications/initialized`, then `tools/call deleteLoreEntry`. Expect `unknown tool: deleteLoreEntry` and an `assistant_calls` row (`deleteLoreEntry`, `refused`). Add the same checks for a made-up tool name and an unknown argument to a granted tool. See it fail

### Implementation

- [ ] T012 [US2] In `crates/thunderforge-mcp/src/server.rs`, add the trait method `ToolExecutor::refused_early(&self, ctx, tool: &str, arguments: &JsonObject, reason: &str)` as a default no-op, and call it in `GraphQlToolServer::call` before each early `failed(...)`
- [ ] T013 [US2] In `crates/thunderforge-server/src/mcp/executor.rs`, implement `refused_early`: when the context carries a grant, write `record_call` with `Outcome::Refused`, the name cut to 100 characters, duration 0 and `bytes_in` from the arguments. Add the tracing span and metric as in `run`
- [ ] T014 [US2] In `crates/thunderforge-server/src/mcp/oauth/bearer.rs`, add a test-only switch override (`Bearer::with_switch`). In `crates/thunderforge-server/src/mcp/mount.rs`, add `mount_with_switch` (test-support) sharing `mount`'s body, and register `mount_http_tests` in `mount.rs`
- [ ] T015 [US2] Run `mcp::mount_http_tests` and `mcp::executor_tests` until they pass

**Checkpoint**: G7 closed.

## Phase 5: User Story 3 - The rate limit holds under failure and over time (P2)

**Goal**: G8.

### Tests first

- [ ] T016 [US3] In `crates/thunderforge-server/src/mcp/rate.rs` (inline tests), add `a_poisoned_lock_refuses_then_recovers` and `idle_buckets_are_forgotten_when_a_new_one_comes`, the latter using a test-only `len()`. See both fail

### Implementation

- [ ] T017 [US3] In `crates/thunderforge-server/src/mcp/rate.rs`, `RateLimiter::check_at` refuses on `PoisonError` (a one-second wait), calls `clear_poison`, and prunes buckets whose refill reaches `burst` before it inserts a new key. Update the module doc

**Checkpoint**: G8 closed.

## Phase 6: User Story 4 - No assistant reads what its person may not (P2)

**Goal**: G3.

- [ ] T018 [US4] In `crates/thunderforge-server/src/mcp/player_leak_tests.rs`, grant every scope, set all four capabilities on, sweep every query tool then every mutation, synthesise required input objects from the tool's input schema, and assert that the set of query tools called equals the set of query tools. Check write answers and errors for markers and hidden ids. See the coverage assertion fail before the sweep is widened. Record whether any leak was found
- [ ] T019 [US4] Fix any leak T018 finds in its resolver, never by hiding it in the MCP layer. If there are none, record "none found"

**Checkpoint**: G3 closed.

## Phase 7: User Story 5 - Ids outside a world, and ids that rely on the resolver, are proven confined (P2)

**Goal**: G4 and G6.

- [ ] T020 [P] [US5] In `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`, add `JSON_ARGUMENTS: &[(&str, &str, &str)]`. In `crates/thunderforge-server/src/graphql/mcp_surface_tests.rs`, add `every_json_argument_is_listed_with_a_reason`, walking arguments through input objects in both directions. See it fail before the table is filled
- [ ] T021 [P] [US5] In `apps/thunderforge/src/mcp_surface_tests.rs`, run the same JSON check on the merged schema
- [ ] T022 [US5] In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, add `account_scoped_ids_of_another_person_give_nothing`, covering `compendium`, `compendiumEntries`, `writeShelfCollectionEntry` (nothing written), `assistantWorlds` (only the granted world) and `stagedContent` with another player's `playerId`
- [ ] T023 [US5] In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, add `ids_that_reach_nothing_give_nothing_of_another_world`, with one case per `TOOL_NOT_REACHING` entry and `NOT_REACHING` name and a coverage check against both tables. See the coverage check fail before every case exists
- [ ] T024 [US5] Fix any confinement failure T022 or T023 finds in its resolver. If there are none, record "none found"

**Checkpoint**: G4 and G6 closed.

## Phase 8: User Story 6 - Assistant-only branches in resolvers are a closed, reasoned list (P3)

**Goal**: G5.

- [ ] T025 [US6] Create `crates/thunderforge-server/src/mcp/branch_sites.rs` (`BRANCH_SITES`) and `crates/thunderforge-server/src/mcp/branch_sites_tests.rs` (`every_assistant_branch_is_listed_with_a_reason`), and register them in `crates/thunderforge-server/src/mcp/mod.rs`. See the scan fail with an empty table, then fill it with reasons
- [ ] T026 [US6] Add a dated note to `docs/adrs/20261214-121-mcp_from_graphql_and_oauth.md`. It names the fifth difference (resolver branches, guarded by `BRANCH_SITES`) and corrects the order of checks (the scope filter runs before the executor's switch and rate checks; early refusals are now audited). The Decision text stays as it is

## Phase 9: Polish and proof

- [ ] T027 Update `docs/architecture/assistants-mcp-graphql.md`: the Gaps section marks G1 to G8 closed with their guarding tests, section 3's hint box, section 4's step 4 and audit wording, section 5's table row 5, and the "Last verified against" commit
- [ ] T028 Check that the tool count is still 170: `make test-rust STACK=checkout ARGS="-p thunderforge --bin thunderforge mcp_"`
- [ ] T029 Run `make lint-host`, `make lint-wasm` and `node scripts/check-graphql-contract.mjs --schema`, and update `.sqlx` if a query changed (`make sqlx-prepare`)
- [ ] T030 Run e2e one file at a time (slice `assistants`): `assistants-guard`, `assistants-connect`, `assistants-read`, `assistants-player`, `assistants-write`, `assistants-lore-tools`, `assistants-lore-linking`, `dndbeyond-import-assistant` and `image-generation-assistant-link`. Record each result
- [ ] T031 Run `pnpm verify`

## Dependencies

- US1 (T002 to T009) and US2 (T010 to T015) share `mount.rs` and `server_tests.rs`, so
  do them in sequence: US1 first.
- US3, US4, US5 and US6 are independent of each other and of US1 and US2.
- Phase 9 comes after every story.

## Parallel opportunities

- T002, T003 and T004 are in different files.
- T020 and T021.
- US3 and US6 can run beside US4 and US5. On this box, though, heavy test runs go one at
  a time under the shared lock.

## Implementation strategy

MVP is US1 and US2, the defects a client or an operator sees. Then US3 (a guard defect),
then the coverage stories US4, US5 and US6. Commit after each story.
