# Quickstart: proving spec 121

Run heavy steps one at a time, under the shared lock. Set `CARGO_INCREMENTAL=0
CARGO_BUILD_JOBS=4` and leave `CARGO_TARGET_DIR` unset.

1. Generic crate (G1 hint, G7 hook):
   `cargo test -p thunderforge-mcp`. Expect `mutations_are_destructive_only_when_marked`
   and `early_refusals_reach_the_executor_s_hook` to pass.
2. Server lib (G1 table, G2, G3, G5, G6 table, G7 HTTP, G8):
   `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib -- mcp:: graphql::mcp_surface"`.
   Expect these to pass:
   - `mcp::rate`
   - `mcp::mount_tests`
   - `mcp::mount_http_tests::a_call_outside_the_grant_leaves_a_refused_row`
   - `mcp::branch_sites_tests`
   - `mcp::player_leak_tests` (four tests)
   - `graphql::mcp_surface_tests` (destructive and JSON tables)
3. App bin (G4, G6, count):
   `make test-rust STACK=checkout ARGS="-p thunderforge --bin thunderforge mcp_"`. Expect
   `the_merged_schema_makes_the_read_tools` (172), the honesty tests and the merged surface
   tests to pass.
4. Lint and contract: `make lint-host`, `make lint-wasm`,
   `node scripts/check-graphql-contract.mjs --schema` (no SDL change expected).
5. e2e, one file at a time:
   `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=<name>`
   for each `assistants-*`, `dndbeyond-import-assistant` and
   `image-generation-assistant-link`.
6. `pnpm verify`.
