# Spec 109 T032: transactions audit

Every transaction in the sqlx code, set against its Diesel original on
`bd603f5c` (main at the branch point; main's two later commits add no
transaction). Audited 2026-12-16, read only: no code was changed.

## Count

| | Diesel (`bd603f5c`) | sqlx (branch) |
|---|---|---|
| Production server and pack code | **133** | **133** |
| `crates/thunderforge-server/examples/` | 2 | 2 |
| Tests (not audited for scope) | 2 `.transaction` + 39 `test_transaction` + 2 raw `BEGIN` | 26 `begin()` in `*_tests.rs` + 5 in inline test modules |
| New, no Diesel original | — | 1 (`db/baseline.rs`, T011) |

**Why 133, not 80.** The 80 in research.md and tasks.md is a grep for
`\.transaction\(` (79 code sites) plus the one `build_transaction`. It misses
the turbofish form `conn.transaction::<_, E, _>(…)`, which accounts for 57
more. All three forms come to 137 sites. Take away the 2 in test files
(`base_maps/create_world_tests.rs`, `play_pause/migration_tests.rs`) and the
2 in `examples/` and 133 production transactions are left.

**How the sqlx side was counted.** It is `.begin()`, `begin_with(`, and
`sqlx::Connection::begin(&mut *conn)`. A grep for `.begin()` alone misses
the third form, which is used at `base_maps/apply.rs:139`,
`map_import/mod.rs:289`, `graphql/mutations_ability_shares.rs:340,457` and
`graphql/mutations_world_images.rs:213`. Some `begin()` calls outside
`*_tests.rs` files are tests or new code, not ports:

- `auth/setup_requirements.rs:468` is an inline test. It replaces a
  `test_transaction`.
- `network/listener.rs:389,393` is an inline test. It replaces two raw
  `batch_execute("BEGIN")` calls.
- `play_pause/live_play.rs:153,181` are inline tests. They replace
  `test_transaction`.
- `db/baseline.rs` is new in T011.

The per-file counts match one to one.

Functions named `*_in_transaction` (`copy_in_transaction` ×2,
`change_in_transaction`, `bring_in_transaction`, `reroll_in_transaction`)
are bodies lifted out of a `begin` … `commit`. Each runs on the caller's
transaction and opens none of its own.

## The isolation level

On Diesel, `admin/two_factor_operations.rs` `load_two_factor_coverage` used
`build_transaction().repeatable_read().read_only()`. In sqlx it is
`conn.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")` (line
118), and the same three counts run inside it. **Kept.**

## Scope differences

**No production transaction changed scope.** In all 133, the same statements
run inside the transaction. Every helper called inside one takes the
transaction (`&mut tx` / `&mut *tx`), and none takes the pool or acquires a
connection of its own. Statements that ran before or after the Diesel
transaction still run outside it. Each `FOR UPDATE` and each
`pg_advisory_xact_lock` is kept. Nested Diesel transactions are still nested
`begin()` calls, so they are still savepoints:

- `combat/attack_hit.rs` `settle_hit_pg`
- `combat/budget_pg.rs` `spend_for_move_logged_pg`
- `combat/hit_points_pg.rs` `apply_hit_point_change_pg`, inside an attack or
  an offer
- `graphql/mutations_inventory.rs` `upsert_inventory_entry_pg`, inside pickup
  and grants
- `users/deletion_pg.rs` `delete_user_data_on_pg`, inside
  `execute_termination`

Behaviour that differs without changing what is atomic:

1. **`update_scene` and `save_scene_links`** (`graphql/mutations_scenes.rs`).
   `update_scene` was never a transaction. On Diesel, `save_links` ran in
   autocommit on the request's connection before the scene UPDATE. On sqlx,
   `save_scene_links` (line 403, defined at 644) runs in autocommit on a
   **second** pooled connection while the request still holds its first.
   Atomicity is unchanged: there was none before and there is none now. Two
   things did change:
   - One request now holds two pool connections at once. A full pool could
     make it wait on itself.
   - The doc comment at lines 641–643 says "On a connection of its own, as
     it always was". That is inaccurate: on Diesel it was the same
     connection.
2. **Empty transactions roll back instead of committing.** When nothing is
   found, `graphql/reveals.rs` `withdraw_pg` and
   `graphql/mutations_lore.rs` `delete_lore_entry_impl` drop a transaction
   that wrote nothing, where Diesel committed it. This has no effect.
3. **Commit before a refusal.** In `mcp/oauth/store_pg.rs`, `exchange_code`
   and `refresh` commit the revocation and then return the refusal. Diesel
   did this with `Ok(Err(..))`; sqlx does it with an explicit `commit()`.
   The outcome is the same.
4. **Error variant.** Where Diesel aborted with `RollbackTransaction`, a
   failed world event now aborts with `sqlx::Error::Protocol(msg)`. This
   happens in `mutations_clear_shapes.rs` and
   `mutations_authoring_tools.rs`. It still rolls back, and the message the
   user sees is unchanged.

A risk carried over unchanged from Diesel: some transactions run
`let _ = record_world_event_pg(&mut tx, …)` and ignore the result. Examples
are attack, offers, pickup, party, report and genie clocks. If that
statement fails, Postgres aborts the transaction and the later `commit()`
fails, so "ignored" is not really ignored. Diesel behaved the same way.

## By file

Paths are under `crates/thunderforge-server/` unless they start with
`packs/`. "same" means the same statements inside, the same ones outside,
and the same locks.

| File | Function | Statements inside | Scope vs Diesel |
|---|---|---|---|
| examples/library_deltas.rs | `main` | `measure(&mut tx)`, then `rollback()` | same (Diesel forced the rollback with `RollbackTransaction`) |
| examples/library_storage.rs | `main` | `measure(&mut tx)`, then `rollback()` | same |
| src/admin.rs | `update_instance_access_policy` | SELECT previous policy; UPDATE `instance_access_settings` RETURNING; INSERT `instance_access_events` | same |
| src/admin/two_factor_operations.rs | `load_two_factor_coverage` | REPEATABLE READ READ ONLY: COUNT enrolled, COUNT total, COUNT unenrolled-and-required (when the instance switch is off) | same, isolation kept |
| src/auth/account_creation.rs | `write_local_account` | username and email probes; INSERT users; `redeem_for_account_sync_pg` | same |
| src/auth/account_creation.rs | `provision_oauth_account` | INSERT users; INSERT `user_oauth_accounts`; redeem invitation (refusal drops the tx); `record_provider_admission_sync_pg` | same |
| src/auth/admin_bootstrap.rs | `create_admin_user_from_oauth` | INSERT users (admin); INSERT `user_oauth_accounts`; attestation `record_pg` | same |
| src/auth/admin_setup.rs | `complete_setup_exclusively` | SELECT `admin_bootstrap_setup` FOR UPDATE; UPDATE or INSERT ON CONFLICT DO NOTHING | same |
| src/auth/admin_setup.rs | `create_first_administrator` | setup row FOR UPDATE; `first_admin_id`; username/email probes; `is_operator_version`; INSERT users; `record_pg` | same (lifted out of `admin_setup_basic`) |
| src/auth/password_change.rs | `apply_change` | UPDATE password hash; revoke other sessions; `mcp::ending::revoke_all` | same |
| src/auth/session_registry.rs | `end_all_sessions` | revoke all sessions; `revoke_all` | same |
| src/auth/two_factor/disable.rs | `clear_second_factor` | UPDATE users (clear); `delete_recovery_codes`; `events::record`; UPDATE users (reset throttle) | same |
| src/auth/two_factor/enrolment.rs | `two_factor_setup_confirm` | `consume_enrolment_ticket` (0 rows rolls back); UPDATE users (promote secret); `replace_recovery_codes`; two `events::record` | same |
| src/auth/two_factor/policy.rs | `set_user_requirement` | UPDATE `two_factor_admin_required`; `events::record` if updated | same |
| src/auth/two_factor/recovery.rs | `issue_recovery_codes` | `replace_recovery_codes`: DELETE, one multi-row INSERT (UNNEST) | same |
| src/auth/two_factor/throttle.rs | `record_failure` | SELECT attempts FOR UPDATE; UPDATE users | same |
| src/collections/copy_pg.rs | `copy_in_transaction` | `load_active_share`; limit check; copy abilities, items, scenes, actors, lore; `carry_copied_attack_fields_pg`; `record_adoptions_pg`; `carry_ai_provenance_pg` | same (was inline in `copy.rs`) |
| src/combat/attack_hit.rs | `settle_hit_pg` | savepoint: `apply_hit_point_change_pg`; UPDATE `world_offers` applied | same, still a savepoint |
| src/combat/attack_pg.rs | `record_attack_pg` | world; `running_combat_pg`; `spend_for_attack_pg`; sheet; per part: roll, defence, damage, label, `insert_attack_pg`, event, `settle_hit_pg` | same |
| src/combat/budget_pg.rs | `spend_for_move_logged_pg` | `spend_for_move_pg` (`spend_pg`, `touch_pg`) | same, savepoint when nested |
| src/combat/hit_points_pg.rs | `apply_hit_point_change_pg` → `change_in_transaction` | token and scene; system; `world_actor_system_data` or `tokens.system_data` FOR UPDATE; write; `follow_zero_pg` | same; events after commit as before |
| src/combat/offers.rs | `resolve_offer_pg` | `offer_for_update_pg` (FOR UPDATE); control, membership, controllers, `may_move_pg`; `tokens.linked` FOR UPDATE; `apply_hit_point_change_pg` (savepoint); UPDATE offer RETURNING; event | same |
| src/compendium/collections.rs | `write_entry_pg` | COUNT duplicates; `versions::record_pg`; INSERT entry RETURNING; `next_version_pg` | same |
| src/compendium/collections.rs | `remove_entry_pg` | SELECT kind/name; `versions::record_pg`; DELETE; `next_version_pg` | same |
| src/compendium/store.rs | `import_book_pg` | INSERT compendiums RETURNING; `insert_entries_pg` | same |
| src/compendium/store.rs | `replace_entries_pg` | DELETE entries; `insert_entries_pg`; UPDATE compendiums | same |
| src/compendium/versions.rs | `restore_pg` | `refuse_unless_authored_pg`; `record_pg`; DELETE entries; `insert_entry_pg` each; `next_version_pg`; SELECT compendium | same |
| src/door_effects.rs | `perform` | `perform_locked`: wall FOR UPDATE; UPDATE | same |
| src/feedback/mod.rs | `record` | INSERT `feedback_submissions` RETURNING; INSERT attachments | same; object-store writes before, as before |
| src/feedback/mod.rs | `record_purged` | UPDATE attachments `purged_at`; UPDATE submission | same |
| src/graphql/assistants.rs | `set_capabilities` | upsert capabilities; if a connect capability is off: connection worlds, `actor_in_world_pg` each, DELETE disallowed | same |
| src/graphql/lore_destination.rs | `set_lore_entry_hidden_impl` | `refuse_if_paused_pg`; UPDATE hidden RETURNING | same |
| src/graphql/lore_imagery.rs | `set_lore_entry_imagery_impl` | load entry; pause check; `own_image` ×2; UPDATE imagery; reload | same |
| src/graphql/lore_kinds.rs | `delete_lore_kind_pg` | null `kind` on entries; DELETE kind | same; pause check before, reindex after |
| src/graphql/lore_recaps.rs | `create_session_recap_pg` | MAX(number); INSERT recap; `store_links` | same |
| src/graphql/lore_recaps.rs | `update_session_recap_pg` | UPDATE recap; `store_links` | same |
| src/graphql/lore_secrets.rs | `reveal_lore_secret_pg` | per recipient INSERT `world_reveals` ON CONFLICT DO NOTHING; log if added | same |
| src/graphql/lore_wiki.rs | `add_lore_alias_impl` | world; pause check; title and alias scans; INSERT alias | same |
| src/graphql/mutations_actor_claims.rs | `claim_actor_impl` | no-claim check; pause; actor row; `bind_claim`; grant access | same; announce after commit |
| src/graphql/mutations_actor_claims.rs | `create_and_claim_actor_impl` | no-claim; pause; world flags; first scene; INSERT actor; UPDATE `available_for_claim`; `bind_claim`; grant | same |
| src/graphql/mutations_actor_claims.rs | `unclaim_actor_impl` | DELETE claims RETURNING; per member `revoke_claim_access`; reload actor | same (boxed filter became `$2::uuid IS NULL OR …`) |
| src/graphql/mutations_actor_claims.rs | `set_player_character_binding_impl` | member lookup; DELETE claims RETURNING; revokes; actor load; `bind_claim`; grant | same; early commit for `None` as before |
| src/graphql/mutations_actor_shares.rs | `create_actor_share_link_impl` | INSERT share; world; `attestation::record` | same |
| src/graphql/mutations_actor_shares.rs | `copy_in_transaction` | `load_active_share`; source actor; first scene; INSERT actor; system-data clone; `reach::record_adoption` | same |
| src/graphql/mutations_authoring_tools.rs | `write_grant` | member lookup; grant/revocation write; event; `member_tools` | same (abort variant now `Protocol`) |
| src/graphql/mutations_clear_shapes.rs | `clear_shapes` | DELETE shapes RETURNING; one event per shape | same (abort variant now `Protocol`) |
| src/graphql/mutations_collection_shares.rs | `create_collection_share_link_impl` | INSERT share; `attestation::record` | same |
| src/graphql/mutations_collections.rs | `add_collection_member_impl` | COUNT members; cap check; INSERT member | same (no lock in either) |
| src/graphql/mutations_inventory.rs | `upsert_inventory_entry_pg` | item name; upsert inventory; `objectives::tracing::record_pg` | same; savepoint when nested |
| src/graphql/mutations_invites.rs | `join_world_impl` | consume invite UPDATE; membership check; pause; INSERT `world_members` | same |
| src/graphql/mutations_invites.rs | `revoke_invite_code_impl` | UPDATE revoked RETURNING; event | same |
| src/graphql/mutations_invites.rs | `rotate_invite_code_impl` | guarded retire UPDATE; INSERT replacement | same |
| src/graphql/mutations_item_shares.rs | `create_item_share_link_impl` | INSERT share; world; `attestation::record` | same |
| src/graphql/mutations_item_shares.rs | `copy_shared_item_to_world_impl` | share; item; INSERT item; `write_to_item_pg`; effects INSERT; `record_adoption` | same |
| src/graphql/mutations_lighting.rs | `update_light_source_sync` | light FOR UPDATE; `is_dm_of_scene`; pause; UPDATE COALESCE; announce | same |
| src/graphql/mutations_lore.rs | `create_lore_entry_impl` | pause; slug; INSERT entry; revision, current revision, reindex; reload | same |
| src/graphql/mutations_lore.rs | `update_lore_entry_impl` | load; pause; slug and conflict; secret sight; revision; reindex; UPDATE; reload | same |
| src/graphql/mutations_lore.rs | `delete_lore_entry_impl` | world/parent; pause; `lock_world_tree` (advisory xact lock); re-parent children; DELETE | same; not-found drops an empty tx |
| src/graphql/mutations_lore.rs | `restore_lore_revision_impl` | revision; entry; pause; INSERT revision; reindex; UPDATE; reload | same |
| src/graphql/mutations_lore_tree.rs | move entry | load; pause; `lock_world_tree`; parent world; cycle check; UPDATE parent; reload | same |
| src/graphql/mutations_ability_shares.rs | `create_ability_share_link_impl` | INSERT share; world; `attestation::record` | same (`Connection::begin`) |
| src/graphql/mutations_ability_shares.rs | `copy_shared_ability_to_world_impl` | share; source; effects; INSERT ability; `write_to_ability_pg`; effects INSERT; `record_adoption` | same (`Connection::begin`) |
| src/graphql/mutations_world_images.rs | `upload_world_image_impl` | DELETE old image RETURNING; INSERT new | same (`Connection::begin`); object-store work outside, as before |
| src/graphql/mutations_party.rs | `bring_party_to_scene_impl` → `bring_in_transaction` | scene FOR UPDATE; `is_dm_of_scene`; pause; party; occupants; per actor owner and arrival; fingerprint; event | same |
| src/graphql/mutations_pickup.rs | `pick_up_placed_item_impl` | scene's world; actor's world; pause; `claim_token`; DELETE interactives; `upsert_inventory_entry_pg`; fingerprint; event | same |
| src/graphql/mutations_reroll.rs | `reroll_roll_impl` → `reroll_in_transaction` | roll FOR UPDATE; chain and checks; sheet FOR UPDATE; write; events; INSERT roll; `reroll_attack_pg` | same |
| src/graphql/mutations_roll.rs | `roll_and_settle_pg` | caller's settle; INSERT `world_roll_records`; event | same |
| src/graphql/mutations_roll.rs | `reveal_roll_impl` | roll FOR UPDATE; chain; UPDATE revealed and event per roll | same |
| src/graphql/mutations_roll.rs | `clear_world_rolls_impl` | UPDATE `rolls_cleared_at` RETURNING; event | same |
| src/graphql/mutations_scenes.rs | `update_scene_ambient_light_impl` | UPDATE `ambient_light` RETURNING; event | same (`save_scene_links`: see above) |
| src/graphql/mutations_token_links.rs | `set_token_link_impl` | token FOR UPDATE; world; DM check; pause; UPDATE token; fingerprint; event | same |
| src/graphql/mutations_tokens.rs | `update_token` | token; DM check; pause; clear other primary; UPDATE; `spend_for_move_logged_pg`; fingerprint; event | same |
| src/graphql/mutations_tokens.rs | `set_token_name_visibility_impl` | scene; DM check; pause; UPDATE; fingerprint; event | same |
| src/graphql/mutations_worlds.rs | `create_world_impl` | `insert_world`: INSERT world, starter scene, UPDATE `active_scene_id`, `run_world_created_pg` hooks | same; base map applied after, in its own tx, as before |
| src/graphql/reveals.rs | `withdraw_pg` | SELECT reveal; `log_secret_withdrawal`; DELETE; `record_reveal` | same; not-found drops an empty tx |
| src/graphql/scene_time.rs | `set_scene_time_of_day_impl` | UPDATE `time_of_day` RETURNING; event | same |
| src/level_travel.rs | `travel` → `place` | grid; occupied; UPDATE token; UPDATE attached lights | same; announce after commit |
| src/library/deltas/sync_back.rs | `sync_back_pg` → `sync_within` | compendium FOR UPDATE; versions; entry writes; DELETE deltas; `next_version` | same |
| src/library/deltas/write.rs | `change_entry_pg` → `change_within` | held, base, diff; `remove_held` or `upsert` | same |
| src/library/deltas/write.rs | `hide_entry` | base; `the_one`; origin; `upsert(Hidden)` | same |
| src/library/deltas/write.rs | `add_entry_pg` → `add_within` | checks; origin; `upsert(Added)` | same |
| src/light_effects.rs | `perform` | per light: SELECT FOR UPDATE; UPDATE | same |
| src/lore_sync/incoming.rs | `accept_pg` | change FOR UPDATE; delete / update / create path (revision, entry, reindex, decide) | same |
| src/mcp/debug_mint.rs | `mint_in` | world checks; INSERT client, connection, worlds; `issue_access_token` | same |
| src/mcp/provenance.rs | `record_assistant_write_pg` | event; INSERT `content_ai_writes`; upsert provenance; tag newest revision | same |
| src/mcp/oauth/client_metadata.rs | `resolve` | `insert_client`; UPDATE registration | same |
| src/mcp/oauth/store_pg.rs | `approve_pg` | client; INSERT connection, worlds, auth code; `decide` | same |
| src/mcp/oauth/store_pg.rs | `exchange_code` | code FOR UPDATE; reuse → revoke and commit; PKCE; UPDATE `used_at`; `pair` | same (explicit commit before refusal) |
| src/mcp/oauth/store_pg.rs | `refresh` | token FOR UPDATE; reuse → revoke and commit; scopes; `pair`; UPDATE `replaced_by` | same (explicit commit before refusal) |
| src/base_maps/apply.rs | `apply` | `write_map_pg`: walls, lights, asset, scene, preview, perimeter, event | same (`Connection::begin`) |
| src/map_import/mod.rs | `import_uvtt_impl` | `write_map_pg` | same (`Connection::begin`) |
| src/moderation/reach.rs | `fan_out_disable` | copies; names; child events; notices | same |
| src/moderation/reach.rs | `fan_out_forward` | child cases; child events | same |
| src/moderation/reach.rs | `fan_out_resolve` | child cases; child events; restoration notice | same |
| src/moderation/standing.rs | `execute_termination` | `delete_user_data_on_pg` (savepoint); close termination | same |
| src/moderation/standing.rs | `resolve_appeal` | termination; UPDATE appeal; reject → notice and commit, else strikes, restore, close, re-SELECT | same |
| src/users/deletion_pg.rs | `delete_user_data_on_pg` | owned worlds; rescue characters; DELETE events, worlds, shapes, sheets, challenges, oauth, sessions; redact attestation; DELETE notices, user | same order |
| src/objectives/grant_pg.rs | `grant_pg` | reward FOR UPDATE; checks; INSERT grant; per actor inventory or sheet (FOR UPDATE) and receipt; log | same |
| src/objectives/grant_pg.rs | `revoke_pg` | per receipt inventory FOR UPDATE and write; UPDATE receipt, grant; log | same |
| src/objectives/rewards.rs | `add_pg` | world; checks; MAX(position); INSERT; nudge | same |
| src/objectives/rewards.rs | `update_pg` | owner; checks; UPDATE; nudge | same |
| src/objectives/rewards.rs | `remove_pg` | owner; DELETE; nudge | same |
| src/objectives/store_pg.rs | `create_pg` | check; MAX(position); INSERT; links; log; load | same |
| src/objectives/store_pg.rs | `update_pg` | world; check; UPDATE; links; nudge; load | same |
| src/objectives/store_pg.rs | `delete_pg` | world/title; log; DELETE | same |
| src/objectives/store_pg.rs | `reorder_pg` | ids; UPDATE position each; nudge | same |
| src/objectives/store_pg.rs | `add_task_pg` | world; MAX(position); INSERT; links; nudge | same |
| src/objectives/store_pg.rs | `update_task_pg` | world; UPDATE; links; nudge | same |
| src/objectives/store_pg.rs | `delete_task_pg` | world; DELETE; nudge | same |
| src/objectives/store_pg.rs | `reorder_tasks_pg` | world; ids; UPDATE each; nudge | same |
| src/objectives/store_pg.rs | `set_status_pg` | objective FOR UPDATE; UPDATE; log; load | same |
| src/objectives/store_pg.rs | `settle_task_pg` | task FOR UPDATE; world; UPDATE; titles; log | same |
| src/play_pause/mod.rs | `pause_world_pg` | `pause_in_pg`: names; INSERT ON CONFLICT; trigger; event | same |
| src/play_pause/requests.rs | `raise_pg` | world; active pause and trigger, or INSERT request and trigger | same |
| src/play_pause/requests.rs | `decide_pg` | operator; UPDATE RETURNING; approve → triggers and `pause_in_pg` | same |
| src/scene_levels.rs | `create_level` | scene FOR UPDATE; sort orders; INSERT RETURNING | same |
| src/scene_levels.rs | `update_level` | level UPDATEs; entry flip; scene UPDATE; select | same |
| src/scene_levels.rs | `reorder_levels` | FOR UPDATE; UPDATE sort order each; select | same |
| src/scene_levels.rs | `delete_level` | counts; entry FOR UPDATE; DELETE | same |
| src/scene_levels.rs | `move_tokens_to_level` | tokens FOR UPDATE; grid; occupied; UPDATE tokens; UPDATE lights | same; announce after commit |
| src/settings/changes.rs | `persist_row` → `write_row_and_record` | upsert or DELETE `instance_settings`; `insert_change` | same |
| src/world_system_settings.rs | `write_pg` | SELECT old; upsert; INSERT change | same |
| src/staged_content/report.rs | `record_attempt` | attempts FOR UPDATE; UPDATE or chat and attempt INSERT; event | same |
| src/staged_content/decide.rs | `adopt` | `load_for_decision` (FOR UPDATE); `adopt_locked` | same |
| src/staged_content/decide.rs | `adopt_all` | manage check; pause; pending FOR UPDATE; `adopt_locked` each | same |
| src/staged_content/decide.rs | `decline` | `load_for_decision`; `set_state` | same |
| src/staged_content/decide.rs | `revisit` | `load_for_decision`; adopt or `set_state` | same |
| src/sheet_import/apply.rs | `write_import` | INSERT character, version; fields; links; UPDATE actor; INSERT `actor_imports`; event | same |
| src/sheet_import/rollback.rs | `roll_back` | UPDATE label; data; abilities; inventory; INSERT `actor_imports`; event | same |
| packs/…/genie/…/clocks.rs | `grant_session_resource_impl` | load and set holding; event | same |
| packs/…/genie/…/clocks.rs | `advance_puzzle_clock_impl` | UPDATE clock; resolve; rewards; events | same |
| packs/…/genie/…/shop.rs | `purchase_from_shop_impl` | stock UPDATE; holding or inventory; `grant_item_to_actor_in_tx`; event | same |
| packs/…/genie/…/trades.rs | `accept_resource_trade_impl` | 4 loads, 4 sets; UPDATE proposal; event | same |
| packs/…/genie/…/trades.rs | `decline_resource_trade_impl` | UPDATE proposal RETURNING; event | same |
| packs/…/genie/…/trades.rs | `spend_resource_on_puzzle_clock_impl` | holding; UPDATE clock; resolve; event | same |
| src/db/baseline.rs | `baseline` | create `_sqlx_migrations`; `skip()` each Diesel version | new (T011); the shipped check runs before `begin` |
