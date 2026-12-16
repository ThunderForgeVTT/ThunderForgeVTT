# Contributor proof: dynamic queries (T033) and US3 (T040)

## T033: every branch of the dynamic queries (R3)

Of the 39 `into_boxed` queries, three are still built at run time with
`sqlx::QueryBuilder`; the rest became checked macros. No production query
builds SQL with `format!` and `AssertSqlSafe`: the four uses are all in
test code (`db_parity_tests.rs`, `mcp/provenance_tests.rs`,
`db/baseline_tests.rs`, `test_support.rs`'s `CREATE DATABASE`).
`db/baseline.rs` runs unchecked `sqlx::query` on fixed text, because the
tables it reads may not exist yet; its text never varies.

All paths are under `crates/thunderforge-server/src/`.

| Query | Branch | Test |
|---|---|---|
| `graphql/reveals.rs` `reveals_of` | column `target_actor_id` (Actor) | `graphql/reveals_tests.rs` `reveals_of_reads_each_kind_of_target_by_its_own_column` |
| | column `target_lore_entry_id` (LoreEntry) | same test; also `the_party_sees_what_it_was_shown_and_a_secret_stays_with_its_character` |
| | column `target_objective_id` (Objective) | same test |
| | column `target_objective_task_id` (ObjectiveTask) | same test |
| `graphql/queries/play_pause.rs` `playPauses` | `active` absent | `graphql/queries/play_pause_tests.rs` `play_pauses_lists_the_record_for_an_operator` |
| | `active: true` (`lifted_at IS NULL`) | same test |
| | `active: false` (`lifted_at IS NOT NULL`) | `play_pauses_reads_every_world_or_the_lifted_alone`; `play_pause/record_tests.rs` `the_record_pages_newest_first` |
| | `worldId` given | `play_pauses_lists_the_record_for_an_operator` |
| | `worldId` absent | `play_pauses_reads_every_world_or_the_lifted_alone` |
| | `after` absent | `play_pauses_lists_the_record_for_an_operator` |
| | `after` given | same test (second page) |
| `graphql/queries/play_pause.rs` `playPauseRequests` | `state` given | `play_pause/record_tests.rs` `the_record_pages_newest_first` (`state: DECLINED`) |
| | `state: null` | same test; `a_request_page_after_a_cursor_starts_past_it` |
| | `after` absent | `the_record_pages_newest_first` |
| | `after` given | `a_request_page_after_a_cursor_starts_past_it` (with and without `state`) |

`the_record_pages_newest_first` reaches `playPauseRequests`' `after` only
when other tests' requests fill its first page of 50, so the cursor branch
gets a test of its own that makes two requests and pages by one.

## T040: the contributor proof (US3 scenarios 1–5)

Run on 2026-12-16 from `109-sqlx-cutover` at `f1e7585b`. Scenarios 1–4
ran in a throwaway worktree on a scratch branch
(`109-contributor-proof-scratch`); nothing from them was committed, and
the worktree, the branch and its dev database were removed afterwards.
Each breakage was reverted before the next one. Scenario 5 ran in the
spec-109 worktree itself.

| # | Scenario | Command | Result | Key line |
|---|---|---|---|---|
| 3 | No `DATABASE_URL`, no `.env`, no database: builds from `.sqlx/` | `unset DATABASE_URL SQLX_OFFLINE; make check-sqlx` | passes | `check-sqlx: 2243 queries, metadata complete and current` |
| 1 | A misspelt column fails the build, naming it | in `graphql/lore_secrets.rs`, `user_id` → `user_idd` in a `query!`; `eval "$(node scripts/sqlx-dev-db.mjs)"; cargo check -p thunderforge-server --lib` | fails (exit 101) | `error: error returned from database: column "user_idd" does not exist` at `lore_secrets.rs:377` |
| 2 | A nullable column read as non-null fails the build | `query_as!` of `lore_repository_connections.state_reason` (nullable) into a `String` field; same check | fails (exit 101) | ``error[E0277]: the trait bound `String: From<Option<String>>` is not satisfied`` |
| 4 | A query edited without `make sqlx-prepare` fails `make check-sqlx` | `AND user_id = $2` → `AND $2 = user_id` in the same `query!`; `unset DATABASE_URL SQLX_OFFLINE; make check-sqlx` | fails (make exit 2) | ``error: `SQLX_OFFLINE=true` but there is no cached data for this query, run `cargo sqlx prepare` to update the query cache`` |
| 5 | An e2e run leaves `git status` clean | `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 pnpm e2e:book-import` (one shard, `--workers=1`), then `git status --short` | 17 passed, 0 failed, 0 skipped; `git status` empty | `migrations: applied 173`, then the backend's `migrations: up to date` |

Scenario 4's failure comes from the offline compile in
`scripts/check-sqlx-offline.mjs`, which runs before its stale-file pass. A
query that is deleted, rather than edited, leaves its metadata file behind.
The stale-file pass catches that case: `check-sqlx: <n> stale file(s) in
.sqlx/; run make sqlx-prepare`.
