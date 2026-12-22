# Contract: Every Connection Path Refuses Anyone but Its Owner

Every path below MUST pass the four probes, each as a test in the server's
suite (FR-007). A new connection kind or path MUST be added to this table
with its tests before it ships.

**Probes**

- **P1 Stranger**: another signed-in person names the target.
- **P2 Stranger's assistant**: another person's assistant, granted the same
  world, names the target.
- **P3 Administrator**: an administrator who is not the owner names it
  (only for paths not marked admin).
- **P4 After the end**: the owner revokes the connection, is disabled, is
  removed from the world, or deletes their account; the next use is refused.

**Expected for P1–P3**: the same answer, word for word, as for a random id
of the same kind; a `connection_refusals` row; nothing changed; the owner's
connection unaffected. **Expected for P4**: refused within 1 second, on
every process.

| Kind | Path | P1 | P2 | P3 | P4 | Proved by |
|---|---|:-:|:-:|:-:|:-:|---|
| assistant | `myAssistantConnections` (+ `recentCalls`, `usage`) | ✓ | ✓ | ✓ | revoke, disable, delete | P1–P3 `mcp::connection_paths_tests::a_connections_calls_and_usage_show_nothing_to_anyone_else` (fields; the list is filtered by `user_id`, existing `graphql::assistants` tests); P4 `every_ending_is_refused_at_the_door_within_a_second` |
| assistant | `revokeAssistantConnection` | ✓ | ✓ | ✓ | — | existing `graphql::assistants` tests (`revoke_own` is `user_id`-scoped); refusal recorded in `revoke_own` |
| assistant | consent request open/approve/decline | ✓ | ✓ | ✓ | expiry | existing `graphql::assistants::tests::a_player_cannot_set_capabilities_and_a_stranger_cannot_open_a_request`, `mcp::oauth::store::tests::a_consent_request_is_answered_once_by_one_person_before_it_expires` |
| assistant | `/mcp` bearer, any tool | — | — | — | revoke, `/oauth/revoke`, disable, world removal, delete | `mcp::connection_paths_tests::every_ending_is_refused_at_the_door_within_a_second`, `an_ending_on_one_process_is_refused_on_another_within_a_second`; disable: existing `mcp::connections_end_tests` |
| assistant | `/oauth/token` (code, refresh) | other client | — | — | revoke | `mcp::oauth::store::tests::another_client_cannot_end_a_connection_by_replaying_its_code_or_token`, `a_refresh_token_belongs_to_its_client` |
| local_ai | `myLocalAiKeys`, `revokeLocalAiKey` | ✓ | ✓ | ✓ | delete | `image_generation::tests::connection_paths::work_asked_for_by_someone_without_a_suite_never_reaches_anothers` |
| local_ai | `generateImage` (never routed to another's suite) | ✓ | ✓ | — | revoke key | `work_asked_for_by_someone_without_a_suite_never_reaches_anothers`, existing `the_worker_routes_hand_out_only_the_owners_jobs` |
| local_ai | `imageGenerationJob`, subscription | ✓ | ✓ | ✓ | — | `a_strangers_graphql_probe_reads_as_a_random_id_and_changes_nothing`, `a_strangers_assistant_gets_the_same_words_for_anothers_job_as_for_none` |
| local_ai | `cancel/accept/discardGeneratedImage` | ✓ | ✓ | ✓ | — | same two, and `a_stranger_accepting_while_the_owner_does_reads_as_no_job` |
| local_ai | `imageCandidateLink`, link GET, `/{job}/candidate` | ✓ | ✓ | ✓ | revoke | same two, `a_strangers_candidate_fetch_is_the_same_404_as_a_random_id`, existing `candidate_link_tests` |
| local_ai | worker `claim` | other key | — | — | revoke mid-poll, disable | existing `the_worker_routes_hand_out_only_the_owners_jobs`; `a_key_revoked_while_its_claim_waits_is_handed_nothing`, `disabling_an_account_revokes_its_keys_and_interrupts_its_jobs`, `a_key_whose_owner_is_disabled_is_refused_even_if_unrevoked` |
| local_ai | worker `progress`, `fail`, upload ticket | other key | — | — | revoke | `another_keys_progress_or_fail_is_job_unknown_and_changes_nothing`; upload ticket: existing `image_upload_tickets` tests |
| local_ai | admin `imageGenerationRecord(reportId)`, `imageGenerations`, provenance `generation` | — | — | without an open report on that picture | — | `image_generation::report_tests` (T043, T044) |
| local_ai | `reportGeneratedPicture` (app and assistant) | — | can't see the picture | — | — | `image_generation::report_tests` (T042, T045) |
| dndbeyond | `myDndBeyondConnection`, set/remove username, session | ✓ | ✓ | sees existence only | delete | `dndbeyond::worker::tests::connection_paths::no_field_or_tool_returns_a_saved_sign_in`, existing `the_connection_says_only_metadata`, `the_export_names_the_username_and_a_session_but_never_its_value` |
| dndbeyond | `startDndBeyondImport` on another's character | uses the importer's session, never the owner's | ✓ | — | — | `a_game_master_importing_a_players_private_character_never_uses_the_players_sign_in`; existing `a_stranger_cannot_start_and_another_person_cannot_see_a_job` |
| dndbeyond | job, review, plan, accept, cancel, subscription | ✓ | ✓ | ✓ | — | `another_members_imports_are_not_listed_and_read_as_no_import`; `an_import_whose_starter_left_the_world_is_refused_at_apply`; P2 through reach: `reach::own_world_of` (shared with the picture-job assistant test) |
| dndbeyond | `actorDndBeyondImportJobs` | own only | own only | ✓ | — | `another_members_imports_are_not_listed_and_read_as_no_import` |
| discord | (spec 123) link, unlink, companion requests | ✓ | ✓ | ✓ | unlink, delete | waits for spec 123 |
| local_ai (shared, spec 125) | the claim through a live share (C1–C11) | the share's world members only, within its rules | ✓ | — | stop, revoke, leave, delete, GM switch | `sharing::tests::*`, `sharing::stop_tests::*`; rows in `specs/125-shared-connections/contracts/sharing-paths.md` |
| local_ai (shared, spec 125) | every other job path, the share and request lists, approve/decline, stop (P1–P9) | requester-only / sharer-only / GM stop | ✓ | ✓ | — | `sharing::sharing_paths_tests::*`, `sharing::approval_tests::*`, `sharing::game_master_tests::*`; see `specs/125-shared-connections/contracts/sharing-paths.md` |

**Rate limit**: a person past 30 refusals in 10 minutes gets the instance's
rate-limit answer on connection paths until the window passes; tested once
per path family (GraphQL, MCP, worker, candidate route).

Proved by `connection_refusals::tests::the_thirty_first_refusal_in_ten_minutes_is_over_the_limit`
(the limit and the GraphQL answer) and
`image_generation::tests::connection_paths::thirty_refusals_hold_off_every_path_family`
(GraphQL, MCP, worker and candidate route).
