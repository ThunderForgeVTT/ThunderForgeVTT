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
