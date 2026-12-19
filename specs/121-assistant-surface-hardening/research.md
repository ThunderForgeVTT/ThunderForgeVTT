# Research: Assistant surface hardening

## R1 (G1): Where the destructive rule is declared

- **Decision**: `ToolDescriptor` gains `destructive: bool`, false by default.
  `McpSurface::mark_destructive(rule)` sets it from a predicate, and only mutations can
  be marked. The service calls it in `mount` (and in `tool_names`, the app's count test)
  with `mcp::mount::is_destructive`. That is true for scope `content:delete`, or for a name
  in `mcp::mount::DISCARDING` (first planned in the test-only surface tables).
- **Rationale**: The generic crate stays free of scope names (FR-001). No resolver tag
  changes. A scope rule cannot drift from the surface tables, because
  `no_tag_sits_on_the_table_on_a_deletion_or_on_administration` already pins `content:delete`
  to removals.
- **Alternatives**: A `destructive` argument on `@mcp` would change about 100 resolver tags
  and the printed SDL, and a forgotten flag fails open. A rule in `annotations()` that
  reads `scope == "content:delete"` would put ThunderForge's vocabulary into the generic
  crate.

## R2 (G1): What counts as destructive

- **Decision**: All `content:delete` tools (removals, a background or price cleared, an
  ability detached), plus `discardGeneratedImage` and `cancelImageGeneration`.
- **Rationale**: The MCP hint means "may perform destructive updates" as opposed to
  additive ones. A finished picture that is discarded, or one stopped while it is being
  made, cannot be got back. A cancelled D&D Beyond import can be run again for the same
  result. Lore edits keep their revisions.
- **Alternatives**: Marking every update destructive, which the MCP spec permits. Clients
  would then ask before every edit, and an assistant that writes lore is a normal case.

## R3 (G2): Greeting wording

- **Decision**: `instructions_text` takes the granted scopes. The last paragraph says
  "You cannot delete anything" without `content:delete`. With it, it says "You may remove
  lore, items, abilities, objectives, inventory entries and images you may delete; ask the
  person first." The table sentence is kept.
- **Alternatives**: Listing every scope in the greeting. That duplicates the tool list,
  which is already filtered by scope.

## R4 (G7): Where early refusals are audited

- **Decision**: The `ToolExecutor` trait gains
  `async fn refused_early(&self, ctx, tool: &str, arguments: &JsonObject, reason: &str)`, a
  default no-op.
  `GraphQlToolServer::call` calls it before it answers "unknown tool" or a
  `build_request` error. `ThunderForgeExecutor` implements it with `record_call`
  (outcome `refused`, the name cut to 100 characters, duration 0, `bytes_in` the length of
  the arguments as sent).
- **Rationale**: One hook covers every early exit. Other users of the crate are not
  affected, and the answers stay byte for byte the same.
- **Alternatives**: Moving the scope filter into the executor would change who answers
  "unknown tool" and spread the filter across two places. Auditing in the HTTP layer would
  mean the layer has to parse JSON-RPC.
- **The order of checks**: ADR-121 Decision 3 says the switch and standing, then the rate
  limit, then the scope. In the code, `GrantedScopes` (scope) runs in `call` before the
  executor's switch, standing and rate checks. The executor's own scope check is
  unreachable over HTTP. This is recorded as a dated note in ADR-121.

## R5 (G7): An HTTP-level test without a live switch

- **Decision**: The `mount` internals take `switch: Option<bool>`.
  `#[cfg(any(test, feature = "test-support"))] mount_with_switch` passes `Some(true)` to the
  bearer door (`Bearer::with_switch`) and to the executor (`with_switch`). The test drives
  the router with `tower::ServiceExt::oneshot`: `initialize`, then
  `notifications/initialized`, then `tools/call`, using the `mcp-session-id` it is given.
- **Rationale**: The switch is instance-wide. A test that flipped it would race every
  other test, which is why the executor already has `with_switch`.

## R6 (G8): Poisoned lock and pruning

- **Decision**: On `PoisonError`, refuse with a one-second wait and clear the poison
  (`Mutex::clear_poison`). Later calls work on the kept buckets. When a new key is
  inserted, first drop every bucket whose refilled level would be at `burst`.
- **Rationale**: Failing closed for one call meets FR-006, and recovering avoids turning
  one panic into a permanent outage. A full bucket behaves the same as a missing one, so
  pruning changes no answer.

## R7 (G3): Sweeping write scopes and write answers

- **Decision**: In `leaks_for`, the grant holds every scope, and the capabilities are
  players connect, players write, Game Masters connect and a Game Master's character
  write. All query tools are swept first, then every mutation. Arguments come from the
  existing candidate table. A required input object is synthesised from the tool's JSON
  input schema (required fields only, with names matched to the candidates, an `*Id`
  name given a fresh UUID, the first enum value, and so on). The test asserts that the set
  of query tools called equals the set of query tools.
- **Rationale**: New tools join automatically, and the queries-equal-called assertion is
  the self-check that fails on today's test, which called only `world:read` tools.

## R8 (G4, G6): Tests for ids that reach nothing

- **Decision**: In `apps/thunderforge/src/mcp_reach_honesty_tests.rs`, two tests:
  - `account_scoped_ids_of_another_person_give_nothing`: `compendium`,
    `compendiumEntries`, `writeShelfCollectionEntry`, `assistantWorlds`, and
    `stagedContent` with `playerId`.
  - `ids_that_reach_nothing_give_nothing_of_another_world`: one case per
    `TOOL_NOT_REACHING` entry and per `NOT_REACHING` name. `gameSystemId` is a name, not a
    row id, so its case checks that another system's name changes nothing. A table of cases
    is compared with `TOOL_NOT_REACHING` and `NOT_REACHING`, and a missing case fails.
- **As built (2026-12-19)**: both tests are in
  `crates/thunderforge-server/src/mcp/confinement_tests.rs`, on the service schema, which
  holds every tool they cover; the app's twin adds no such tool. `stagedContent`'s
  `playerId` is its own test (`another_players_staged_pieces_stay_theirs`).
  `assistantWorlds` takes no argument, so its case uses a real connection and checks that
  only the connection's own world is named. `gameSystemId` has no case: it is a system's
  name, never a row of any world, so there is no "other world's value" to send; the
  coverage check names that exclusion.
- **JSON table**: `mcp_surface_tables::JSON_ARGUMENTS: &[(tool, path, reason)]`. A test
  walks every tagged field's arguments, through input objects, collects every `JSON` path,
  and compares it with the table both ways. The app's twin test runs the same check on the
  merged schema.

## R9 (G5): Closed list of branch sites

- **Decision**: `mcp::branch_sites::BRANCH_SITES: &[(path, lines, reason)]`. A test walks
  `crates/`, `apps/` and `packs/` (skipping `target`, `node_modules`, `*_tests.rs` and
  `tests/` directories). It counts the non-comment lines that contain `McpCall`,
  `reading_as(`, `reading_as_character(` or `is_reading_as_player(`. The test fails on a
  file or count that is not listed, and on a stale entry.
- **Rationale**: Counting per file catches a new branch in a file that is already listed.
  The reason column is the review record the gap asks for.

## R10 (US7): Adopting staged content through an assistant

- **Scope**: `items:write`. Adopted pieces become world abilities or items, which is
  exactly what that scope writes. `characters:write` was rejected, because the actor
  itself does not change. A new scope was rejected, because existing grants would never
  gain it and the consent page would need new words for little benefit.
- **Decline and revisit**: they stay app-only (`NOT_EXPOSED`, R8). The owner asked only
  for adopt. Declining is a judgement about a player's contribution. Revisit can move a
  piece straight to accepted, so it would be a second way to adopt with a different
  audit story.
- **Game Master only**: the resolvers allow a world's Game Master and a Trusted Player
  (`manages_content`). The owner asked for the Game Master's connection. So
  `reach::GAME_MASTER_ONLY` lists both tools, and the executor refuses them after the
  reach decision unless every world reached is granted with the Game Master perspective
  and run by the person. A Game Master's character connection is refused earlier anyway,
  by `decide` (`NotThisCharacter`: it writes no actor). The world's "Game Masters
  connecting" switch is applied by `decide` as for any Game Master's call.
- **Reach**: `IdKind::StagedContent`, mapped through `world_staged_content.world_id`.
  `adoptStagedContent`'s bare `id` goes in `BARE_ID`. `adoptAllStagedContent`'s
  `playerId` is `AccountScoped` (a person, as for `stagedContent`); its `worldId` reaches.
- **AI-assisted mark**: the tools declare no `writes` kind, because a piece becomes either
  an ability or an item. `adopt_staged_content` and `adopt_all_staged_content` call
  `record_assistant_write_pg` for each adopted piece (kind `ability` or `item`, the
  adopted id, the world) when `McpCall` is on the request. This is the same pattern as
  `lore_relationships::mark_assistant_relationship`, and both new lines are listed in
  `BRANCH_SITES`.
- **Wording (ADR-051)**: each description starts "Adopt, as the Game Master asks, …".
  The `stagedContent` description stops saying that every decision is made in the app.
