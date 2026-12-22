# Contract: Sharing Paths Keep Spec 124's Guarantees

Extends `specs/124-account-connections-hardening/contracts/connection-paths.md`.
Every spec 124 row keeps its tests and its expectations unchanged
(research D2). Each row below is a server test; `✗` = handed nothing /
refused, with the answer named.

**Actors**: A shares key `Ka` with world W (A also has key `Ka2`, not
shared). B is a member of W with no generator; C is a member of world V
only; D is a member of W with their own key `Kd`; G is W's Game Master
(not A). S is a stranger's assistant granted W.

## The claim (the only widened reach, D1)

| # | Situation | Expected | Test |
|---|---|---|---|
| C1 | B asks through A's share (at once) | `Ka` claims it | `sharing::tests::a_shared_job_is_claimed_by_the_shared_key` |
| C2 | same job | `Ka2` hands nothing | `…a_shared_job_is_never_claimed_by_another_key_of_the_sharer` |
| C3 | D asks through A's share | `Kd` hands nothing | `…the_askers_own_generator_never_takes_their_shared_job` |
| C4 | C names A's share (world V ≠ W) | refused `NOT_FOUND` "No such shared generator", recorded; `Ka` hands nothing | `…a_member_of_another_world_cannot_reach_the_share` |
| C5 | A stops the share while `Ka` long-polls with B's job queued | the job ends `sharing_stopped`; the claim hands nothing | `…a_share_stopped_while_its_claim_waits_hands_out_nothing` |
| C6 | A pauses | new request refused `SHARE_PAUSED` (recorded `share.paused`); queued run | `…pausing_refuses_new_requests_and_runs_the_queued` |
| C7 | A revokes `Ka` / A is disabled / A deletes the account | every share of `Ka` ended `connection_revoked`; queued jobs `sharing_stopped` | `…revoking_disabling_or_deleting_ends_every_share` |
| C8 | A leaves W / is removed | share with W ended `sharer_left` | `…a_sharer_leaving_the_world_ends_its_share` |
| C9 | G turns sharing off in W | every share with W ended; A told (`share_stopped`); new shares refused `SHARING_OFF` | `…turning_sharing_off_ends_every_share_and_tells_the_sharers` |
| C10 | approval needed, request awaiting | `Ka` hands nothing until approved | `…an_awaiting_request_is_never_claimed` |
| C11 | no share at all | spec 124's claim tests, unchanged | `image_generation::tests::connection_paths::*` (existing) |

## Every other path stays requester-only

| # | Path | Probe | Expected | Test |
|---|---|---|---|---|
| P1 | `imageGenerationJob`, subscription, `cancel/accept/discardGeneratedImage`, `imageCandidateLink`, `/{job}/candidate` on B's shared job | A (the sharer) | "No such picture", same as a random id; recorded | `sharing::sharing_paths_tests::the_sharer_reaches_a_shared_job_only_through_the_sharers_lists` |
| P2 | same | A's assistant | the unknown-id refusal, word for word | same file, `…the_sharers_assistant_gets_the_unknown_id_answer` |
| P3 | `myConnectionShares`, `pendingSharedRequests` | B, G, S | empty for them (own only) | `…shares_and_pending_requests_list_only_the_callers` |
| P4 | `updateConnectionShare`, `approve/declineSharedRequest` | B, G, S | `NOT_FOUND` as a random id; recorded | `…no_one_but_the_sharer_changes_or_decides` |
| P5 | `stopConnectionShare`, `stopWorldConnectionShare` | B, S (either field); G on `stopConnectionShare` | `NOT_FOUND`; recorded. G on `stopWorldConnectionShare`: allowed (FR-030) | `…only_the_sharer_or_the_game_master_stops_a_share` |
| P6 | `shareConnection` naming another's `connectionId` | B | `NOT_FOUND` "No such generator", same as a random id; recorded | `…no_one_shares_a_connection_that_is_not_theirs` |
| P7 | `shareConnection` with a non-shareable kind / a world the sharer is not in | A | `NOT_SHAREABLE` / the world's not-found | `…only_a_declared_kind_and_only_a_members_world` |
| P8 | `worldConnectionShares` | C (not in W) | the world's usual not-found | `…a_worlds_shares_are_seen_by_its_members_only` |
| P9 | candidates and prompts of shared jobs | A | never in `myConnectionShares`/`recentRequests`; prompt only in `pendingSharedRequests` while awaiting | `…the_sharer_sees_a_prompt_only_while_it_awaits_them` |
| P10 | provenance `generation` on B's accepted picture | any reader | names B as requester and `sharedBy` A; `workerName` null unless the reader is A | `…a_shared_pictures_record_names_the_asker_and_the_sharer` |

## Refusal audit (D3)

| # | Case | Expected | Test |
|---|---|---|---|
| R1 | every probe above (P1–P8, C4) | a `connection_refusals` row, kind `local_ai`, a fixed path, no target id | asserted in each test |
| R2 | rule refusals (cap, paused, target, sharing off, offline) | a `connection_refusals` row under `share.*` | `…every_rule_refusal_is_recorded_under_share` |
| R3 | 31 rule refusals in 10 minutes | still the rule's answer, not the rate-limit answer | `connection_refusals::tests::share_rule_refusals_do_not_count_toward_the_limit` |
| R4 | 31 probes in 10 minutes | the rate-limit answer, as spec 124 | `…probes_of_shares_count_toward_the_limit` |
