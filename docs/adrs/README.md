# Architecture Decision Records (ADRs)

This directory contains architecture decisions for ThunderForgeVTT, captured using the Nygard ADR template format.

> **Paths in these records.** On 2026-10-04 (spec 065) four crates moved out
> of the repository's root `src/` directory. Records written before then name
> the old paths and are left as written. To follow one today: `src/app` is
> `apps/server`, `src/server` is `crates/thunderforge-server`, `src/core` is
> `crates/thunderforge-core`, and `src/engine` is `crates/thunderforge-engine`.
> (`apps/web/src/engine` is the web app's own directory and did not move.)

## Index

| Date                                                                                  | Status   | Title                                                                                         |
| ------------------------------------------------------------------------------------- | -------- | --------------------------------------------------------------------------------------------- |
| [20260501-000](./20260501-000-durable_objects_with_graphql_event_driven_sync.md)      | Accepted | Durable Objects via GraphQL Event-Driven Synchronization Architecture                         |
| [20260504-000](./20260504-000-fantasy_ui_shell_with_radix_and_wrapped_tldraw.md)      | Accepted | Fantasy UI Shell with Radix Primitives, Dicebear Identity Surfaces, and Wrapped tldraw Chrome |
| [20260504-001](./20260504-001-rest_auth_with_db_backed_cookie_sessions.md)            | Accepted | Session Cookie Strategy for Unified Authentication                                            |
| [20260504-002](./20260504-002-unified_authentication_model.md)                        | Accepted | Unified Authentication Model (Local + OAuth)                                                  |
| [20260504-003](./20260504-003-user_data_ownership_model.md)                           | Accepted | User Data Ownership Model                                                                     |
| [20260504-004](./20260504-004-user_data_export_contract.md)                           | Accepted | User Data Export Contract                                                                     |
| [20260504-005](./20260504-005-user_permanent_deletion_contract.md)                    | Accepted | User Permanent Deletion Contract                                                              |
| [20260504-006](./20260504-006-oauth_linking_safety_rules.md)                          | Accepted | OAuth Linking Safety Rules                                                                    |
| [20260504-007](./20260504-007-no_auto_provisioning_policy.md)                         | Accepted | No Auto-Provisioning Policy                                                                   |
| [20260504-008](./20260504-008-bootstrap_admin_exception.md)                           | Accepted | Bootstrap Admin Exception                                                                     |
| [20260504-009](./20260504-009-created_by_updated_by_enforcement.md)                   | Accepted | Created-By / Updated-By Enforcement Across All Tables                                         |
| [20260504-010](./20260504-010-ownership_fields_on_persisted_tables.md)                | Accepted | Ownership Fields on Persisted Tables                                                          |
| [20260504-011](./20260504-011-export_my_data_contract.md)                             | Accepted | Export-My-Data Contract                                                                       |
| [20260504-012](./20260504-012-delete_my_data_contract.md)                             | Accepted | Delete-My-Data Contract                                                                       |
| [20260504-013](./20260504-013-graphql_ownership_enforcement.md)                       | Accepted | GraphQL Ownership Enforcement                                                                 |
| [20260504-014](./20260504-014-placeholder_domain_objects.md)                          | Accepted | Placeholder Domain Objects in the API Contract                                                |
| [20260504-015](./20260504-015-admin_settings_page_architecture.md)                    | Accepted | Admin Settings Page Architecture                                                              |
| [20260504-016](./20260504-016-analytics_data_sources.md)                              | Accepted | Analytics Data Sources                                                                        |
| [20260504-017](./20260504-017-oauth_provider_configuration_contract.md)               | Accepted | OAuth Provider Configuration Contract                                                         |
| [20260504-018](./20260504-018-manifest_editing_policy.md)                             | Accepted | Manifest Editing Policy                                                                       |
| [20260504-019](./20260504-019-disk_usage_calculation_strategy.md)                     | Accepted | Disk Usage Calculation Strategy                                                               |
| [20260504-020](./20260504-020-world_creation_contract.md)                             | Accepted | World Creation Contract                                                                       |
| [20260504-021](./20260504-021-world_metadata_schema.md)                               | Accepted | World Metadata Schema                                                                         |
| [20260504-022](./20260504-022-world_routing_rules.md)                                 | Accepted | World Routing Rules                                                                           |
| [20260504-023](./20260504-023-world_ownership_rules.md)                               | Accepted | World Ownership Rules                                                                         |
| [20260504-024](./20260504-024-world_placeholder_domain_objects.md)                    | Accepted | World Placeholder Domain Objects                                                              |
| [20260504-025](./20260504-025-pack_crate_naming_convention.md)                        | Accepted | Pack Crate Naming Convention _(written 2026-09-04; the pack id is the directory, never the crate)_ |
| [20260504-026](./20260504-026-pack_architecture_and_pack_type_standard.md)            | Superseded | Pack Architecture and Pack Type Standard _(answered by spec 032 and ADRs 059–066; see the file for the map)_ |
| [20260504-027](./20260504-027-game_system_packaging_and_manifest_contract.md)         | Accepted | Game System Packaging and Manifest Contract _(amended 2026-08-23; this row said "empty" and was wrong)_ |
| [20260504-028](./20260504-028-game_systems_db_model_and_ownership_rules.md)           | Accepted | Game Systems DB Model and Ownership Rules                                                     |
| [20260504-029](./20260504-029-runtime_module_loading_and_security.md)                 | Accepted | Runtime Module Loading and Security                                                           |
| [20260504-030](./20260504-030-compendium_pack_format.md)                              | Open     | Compendium Pack Format _(genuinely undecided; the thinking lives in specs/026-content-collections)_ |
| [20260505-031](./20260505-031-scene_domain_model.md)                                  | Accepted | Scene Domain Model                                                                            |
| [20260505-032](./20260505-032-canvas_rendering_strategy_bevy.md)                      | Accepted | Canvas Rendering Strategy (Bevy)                                                              |
| [20260505-033](./20260505-033-token_data_model_and_ownership.md)                      | Accepted | Token Data Model & Ownership                                                                  |
| [20260505-034](./20260505-034-fog_of_war_implementation.md)                           | Accepted | Fog of War Implementation                                                                     |
| [20260505-035](./20260505-035-player_view_architecture.md)                            | Accepted | Player View Architecture                                                                      |
| [20260505-036](./20260505-036-extensible_system_agnostic_actor_data_architecture.md)  | Accepted | Extensible System-Agnostic Actor Data Architecture (Type-Indexed JSONB)                       |
| [20260820-037](./20260820-037-native_canvas_authoring_supersedes_tldraw.md)           | Accepted | Native Bevy Canvas Authoring Supersedes Wrapped tldraw                                        |
| [20260820-038](./20260820-038-canvas_core_crate_split_for_native_testability.md)      | Accepted | Split Canvas-Authoring Logic into a Native-Testable Core Crate                                |
| [20260820-039](./20260820-039-rustfs_scoped_asset_storage.md)                         | Accepted | RustFS Scoped Asset Storage                                                                   |
| [20260821-040](./20260821-040-unify_token_backing_store.md)                           | Accepted | Unify Token Backing Store onto the Scene-Scoped `tokens` Table                                |
| [20260821-041](./20260821-041-env_var_oauth_provider_configuration.md)                | Accepted | Environment-Variable OAuth Provider Configuration, Layered on the Existing Admin-Panel Model  |
| [20260821-042](./20260821-042-oauth_auto_provisioning_on_first_login.md)              | Accepted | OAuth Auto-Provisioning on First Login                                                        |
| [20260823-043](./20260823-043-content_moderation_and_dmca_safe_harbor.md)             | Accepted | Content Moderation and DMCA Safe-Harbor Enforcement Boundary                                  |
| [20260823-044](./20260823-044-dice_rolling_engine_shared_crate_and_trust_boundary.md) | Accepted | Dice Rolling Engine — Shared Crate and Server-Authoritative Trust Boundary                    |
| [20260823-045](./20260823-045-genie_session_state_two_party_consent.md)               | Accepted | Genie Session State — Two-Party-Consent Authorization for Session Resource Trades             |
| [20260824-046](./20260824-046-server_authoritative_active_scene.md)                   | Accepted | Server-Authoritative Active Scene, Broadcast Over the Existing World-Events Transport         |
| [20260825-047](./20260825-047-crucible_session_adjudication_crate.md)                 | Accepted | Crucible — A Pluggable, Dual-Mode Session-Adjudication Crate                                  |
| [20260825-048](./20260825-048-graphql_subscription_client_transport.md)               | Accepted | `graphql-ws` as the Client-Side Live-Sync Transport (Recorded Post-Hoc)                       |
| [20260825-049](./20260825-049-share_link_dmca_repository_determination.md)            | Accepted | Share Links Are Not a Centralized Public Repository (DMCA Guardrail Determination)            |
| [20260826-050](./20260826-050-permission_declaration_and_world_access_links.md)       | Accepted | One Permission Declaration, and World Invites as Revocable Access Links                       |
| [20260826-051](./20260826-051-no_ai_game_master.md)                                   | Accepted | **ThunderForgeVTT Will Never Build an AI Game Master**                                        |
| [20260826-052](./20260826-052-client-cache-offline-and-peer-adjudication.md)          | Accepted | The Client May Hold, Continue, and Distribute — Server as Record, GM as Arbiter               |
| [20260829-053](./20260829-053-generated-engine-sdk-and-status-presentation-split.md)  | Accepted | Generated Engine SDK, and the ECS/React Split for Status Presentation                         |
| [20260830-054](./20260830-054-interaction_effect_contribution_seam.md)               | Accepted | The Interaction Effect Contribution Seam                                                      |
| [20260901-055](./20260901-055-engine_wasm_build_toolchain.md)                         | Accepted | `wasm-pack` Remains the Engine's Build Driver, and Cargo Features Reach It Through `--`       |
| [20260901-056](./20260901-056-party_tokens_across_a_scene_change.md)                  | Accepted | Player Tokens Are Re-Created on Arrival, Not Carried                                          |
| [20260901-057](./20260901-057-actor_imagery_as_rows_keyed_by_role.md)                 | Accepted | Actor Imagery Is Rows Keyed by Role, Not Columns                                              |
| [20260901-058](./20260901-058-item_price_is_presentational.md)                        | Accepted | A Game Master's Item Price Is Presentational; Systems Own Economies                           |
| [20260902-059](./20260902-059-interface_pack_is_data_not_a_module.md) | Accepted | An Interface Pack Is Data, Not a Module |
| [20260902-060](./20260902-060-one_system_contract_with_declared_values.md) | Accepted | One System Contract, Carrying Declared Values |
| [20260902-061](./20260902-061-system_rules_discovery_not_a_registry.md) | Accepted | A System Pack's Rules Are Discovered, Not Listed |
| [20260902-062](./20260902-062-packs_extend_the_engine_with_data_not_code.md) | Accepted | System Packs Extend the Engine With Data, Not Code |
| [20260903-063](./20260903-063-a_pack_owns_the_tables_it_writes.md) | Accepted | A Pack Owns the Tables It Writes |
| [20260903-064](./20260903-064-ability_vocabulary_is_contributed.md) | Accepted | Ability Vocabulary Is Contributed, and the CHECK Constraint Goes |
| [20260903-065](./20260903-065-counted_acknowledgement_for_a_reversible_change.md) | Accepted | A Counted Acknowledgement Guards a Change That Looks Destructive |
| [20260904-066](./20260904-066-a_bundled_pack_ships_its_own_web_surfaces.md) | Accepted | A Bundled Pack Ships Its Own Web Surfaces, Found at Build Time |
| [20260904-067](./20260904-067-a_user_initiated_mirror_is_not_a_public_repository.md) | Accepted | A User-Initiated Mirror to a Repository They Own Is Not a Centralized Public Repository |
| [20260904-068](./20260904-068-signing_backend_for_repository_application_tokens.md) | Accepted | The Signing Backend for Repository Application Tokens, and the Three Things It Traded |
| [20260905-069](./20260905-069-collection_share_dmca_repository_determination.md) | Accepted | A Link-Shared Collection Is Not a Centralized Public Repository — With One Accepted Risk |
| [20260905-070](./20260905-070-anonymous_collection_read_path.md) | Accepted | A Collection's Preview Is Read Without an Account |
| [20260906-071](./20260906-071-singleton_shares_read_without_an_account.md) | Accepted | A Shared Ability, Item or Actor Is Read Without an Account |
| [20260906-072](./20260906-072-instance_admission_precedes_provisioning.md) | Accepted | The Instance Decides Admission Before ADR-042 Decides Provisioning |
| [20260907-073](./20260907-073-concurrent_sessions_and_the_play_field_claim.md) | Accepted | An Account May Be Signed In Many Times, and Be at the Table Once |
| [20260907-075](./20260907-075-peer_reachability_belongs_to_the_play_field.md) | Accepted | Peer Reachability Belongs to the Play Field |
| [20260907-081](./20260907-081-a_confirmed_second_factor_is_replaced_never_disarmed.md) | Accepted | A Confirmed Second Factor Is Replaced, Never Disarmed |
| [20260907-084](./20260907-084-feedback_submission_is_the_record.md) | Accepted | The Submission Is the Record; the Tracker Is a Destination |
| [20260907-085](./20260907-085-feedback_redaction_before_review.md) | Accepted | Redaction Is a Capture-Time Client Filter; the Server Refuses, Never Rewrites |
| [20260907-086](./20260907-086-feedback_attachments_are_deletable.md) | Accepted | Feedback Attachments Are Stored Unshared, So They Can Expire |
| [20260907-087](./20260907-087-feedback_delivery_dmca_determination.md) | Accepted | Feedback Delivery Is Not a Public Repository of User Content |
| [20260907-088](./20260907-088-one_precedence_rule_for_every_setting.md) | Accepted | One Precedence Rule For Every Setting, And Two Mechanisms Implementing It |
| [20260907-089](./20260907-089-mail_transport_seam_and_outbox.md) | Accepted | Mail Is a Transport Seam Behind a Durable Outbox |
| [20260907-090](./20260907-090-credential_scope_before_source.md) | Accepted | Credential Scope Before Source, And An Application Resolves Whole |
| [20260907-091](./20260907-091-instance_configuration_is_rows.md) | Accepted | Instance Configuration Is Rows — Not the Manifest File, and Emphatically Not `instance_identity` |
| [20260907-092](./20260907-092-operator_values_in_legal_prose.md) | Accepted | Operator Values Are Substituted Into Compiled-In Legal Prose at Render Time |
| [20260907-093](./20260907-093-setup_finishes_at_complete_not_at_the_first_administrator.md) | Accepted | Setup Finishes At `/complete`, Not At The First Administrator |
| [20260907-094](./20260907-094-administrator_second_factor_is_a_role_property.md) | Accepted | An Administrator's Second Factor Is a Property of the Role |
| [20260909-076](./20260909-076-the_sharing_attestation_record.md) | Accepted | The Sharing Attestation Record |
| [20260909-077](./20260909-077-account_standing_and_the_termination_window.md) | Accepted | Account Standing and the Termination Window |
| [20260909-078](./20260909-078-the_operator_acknowledgement.md) | Accepted | The Operator Acknowledgement |
| [20260909-079](./20260909-079-adoption_provenance_and_the_reach_of_a_takedown.md) | Accepted | Adoption Provenance and the Reach of a Takedown |
| [20260911-095](./20260911-095-server_side_movement_adjudication.md) | Accepted | Server-Side Movement Adjudication |
| [20260912-096](./20260912-096-content_patterns_as_a_manifest_extension_point.md) | Accepted | Content Patterns as a Manifest Extension Point |
| [20260912-097](./20260912-097-origin_as_a_non_editable_invariant.md) | Accepted | Origin as a Non-Editable Invariant |
| [20260912-098](./20260912-098-an_update_path_to_a_collection.md) | Accepted | An Update Path to a Collection — not a repository, on three conditions; amends ADR-069; waits on spec 015 T042 |
| [20260913-099](./20260913-099-the_trusted_player_role.md) | Accepted | The Trusted Player Role |
| [20260913-100](./20260913-100-an_operator_can_pause_a_worlds_play.md) | Accepted | An Operator Can Pause a World's Play |
| [20260914-101](./20260914-101-an_attack_is_resolved_on_the_server.md) | Accepted | An Attack Is Resolved on the Server, and Its Damage Is an Offer |
| [20260914-102](./20260914-102-a_token_is_its_actor_or_a_copy.md) | Accepted | A Token Is Its Actor, or a Copy of It |
| [20260915-103](./20260915-103-the_access_mode_decides_the_legal_duty.md) | Accepted | The Access Mode Decides the Legal Duty |
| [20260916-104](./20260916-104-large_uploads_arrive_in_numbered_parts.md) | Proposed | Large Uploads Arrive in Numbered Parts, Through the Server |
| [20260916-105](./20260916-105-a_characters_look_belongs_to_whoever_holds_it.md) | Accepted | A Character's Look Belongs to Whoever Holds It |
| [20260921-106](./20260921-106-a_stored_image_remembers_the_spec_that_drew_it.md) | Accepted | A Stored Image Remembers the Spec That Drew It |
| [20260922-107](./20260922-107-a_feature_is_proven_by_a_declared_slice.md) | Accepted | A Feature Is Proven by a Declared Slice |
| [20260923-108](./20260923-108-a_generic_world_settings_surface_is_deferred.md) | Accepted | A Generic World-Settings Surface Is Deferred, Not Rejected |
| [20261002-109](./20261002-109-an_instance_states_whether_it_publishes.md) | Accepted | An Instance States Whether It Publishes, and That Statement Decides What It Is Asked For |
| [20261003-110](./20261003-110-a_claim_grants_editor_and_takes_it_back.md) | Accepted | A Claim Grants Editor, and Takes It Back |
| [20261004-111](./20261004-111-four_homes_and_why_packs_is_its_own.md) | Accepted | Four Homes, and Why `packs/` Is Its Own |
| [20261004-112](./20261004-112-a_world_s_system_settings_are_declared_rows.md) | Accepted | A World's System Settings Are Declared Rows |
| [20261006-113](./20261006-113-the_rules_of_a_fight_are_one_crate.md) | Accepted | The Rules of a Fight Are One Crate |
| [20261007-114](./20261007-114-telemetry_is_on_and_the_operators_to_redirect.md) | Accepted | Telemetry Is On, Anonymous, and the Operator's to Redirect |
| [20261008-115](./20261008-115-character_sheets_are_read_twice_by_one_reader.md) | Accepted | Character Sheets Are Read Twice, by One Reader |
| [20261016-116](./20261016-116-shared_world_state_is_a_context.md) | Proposed | Shared World State Is a Context, Not a Query Library |
| [20261016-117](./20261016-117-speech_is_drawn_by_the_engine.md) | Proposed | Speech Is Drawn by the Engine; the Page Owns Only the Edge |
| [20261212-118](./20261212-118-reading_a_world_as_one_of_its_members.md) | Accepted | Reading a World as One of Its Members |
| [20261212-119](./20261212-119-hidden_lore_and_what_the_game_master_has_shown.md) | Accepted | Hidden Lore and What the Game Master Has Shown |
| [20261213-120](./20261213-120-system_declared_rewards.md) | Accepted | System-Declared Rewards, Applied Where They Are Recorded |
| [20261214-121](./20261214-121-mcp_from_graphql_and_oauth.md) | Accepted | Assistant Tools Generated From GraphQL, Run as the Person |
| [20261215-122](./20261215-122-sqlx_cutover.md) | Accepted | The Server Moves From Diesel to sqlx in One Cutover |
| [20261217-123](./20261217-123-image_generation_local_worker.md) | Accepted | Image Generation Runs on the Person's Own GPU Through an Outbound Worker |
| [20261217-124](./20261217-124-telemetry_admin_switch.md) | Accepted | Telemetry Gets an Admin Switch That Only Turns It Off |
| [20261218-125](./20261218-125-third_party_credentials.md) | Accepted | Third-Party Connections and the Credentials Users Bring |
| [20261221-126](./20261221-126-rules_as_declared_effects.md) | Accepted | Rules as Declared Effects, with a Derived Status |
| [20261222-127](./20261222-127-shared_generators.md) | Accepted | Shared Generators — a Connection May Serve a World |
| [20261222-128](./20261222-128-server_resilience.md) | Accepted | Server Resilience — Unwind, Contain, Supervise, Budget |
| [20261226-129](./20261226-129-reference_picture_generator.md) | Accepted | The Local AI Suite Paints From Reference Pictures |
| [20261229-130](./20261229-130-homepage_server.md) | Accepted | Homepage Server — Axum and Tower Instead of nginx |
| [20261231-132](./20261231-132-actor_conversion.md) | Accepted | Converting an Actor Is One Locked Step |

> **Note (2026-08-19):** ADRs 020–024 originally collided with an unrelated "pack system" batch that reused the same day-020 through day-024 numbers. The world-domain ADRs (020–024 above) were committed first and are documented here; the colliding pack-system ADRs were renumbered to 026–030. See `docs/SYSTEM_HOOKS_API_GUIDE.md` and ADR-036's "Related Decisions" for the corrected references.

## Guidelines

- **Filename Format**: `YYYYMMDD-NNN-descriptive_name_with_underscores.md`
  - `YYYYMMDD`: Decision date (20260501)
  - `NNN`: Iteration number (000, 001, 002, etc. if multiple on same day)
  - `descriptive_name`: Snake-case, concise summary

- **Template**: Use Nygard format (Status, Context, Decision, Rationale/Y-Statement, Consequences)

- **Conventions**:
  - Keep decisions focused on a single architectural concern
  - Include diagrams using Mermaid or ASCII art for clarity
  - Reference related decisions when applicable
  - Use Y-Statement format for decision rationale (see ADR-000 as example)

## How to Add a New ADR

1. Create file with next sequential number: `YYYYMMDD-NNN-topic_name.md`
2. Use the Nygard template from ADR-000 as reference
3. Update this index with new entry
4. Commit with message: `docs: add ADR-NNN for {topic}`

## References

- [adr.github.io](https://adr.github.io/) - ADR standards and templates
- [Documenting Architecture Decisions](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) - Michael Nygard's original blog post
- [Y-Statements](https://medium.com/@docsoc/y-statements-10eb07b5a177) - Enhanced format used here
