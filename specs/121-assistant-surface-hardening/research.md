# Research: Assistant surface hardening

## R1 (G1): Where the destructive rule is declared

- **Decision**: `ToolDescriptor` gains `destructive: bool`, false by default.
  `McpSurface::mark_destructive(rule)` sets it from a predicate, and only mutations can
  be marked. The service calls it in `mount` (and in `tool_names`, the app's count test)
  with `mcp::mount::is_destructive`. That is true for scope `content:delete`, or for a name
  in `mcp_surface_tables::DISCARDING`.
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
  `async fn refused_early(&self, ctx, tool: &str, reason: &str)`, a default no-op.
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
