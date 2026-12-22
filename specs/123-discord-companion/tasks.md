# Tasks: The Discord Companion

**Input**: `specs/123-discord-companion/` (spec.md, plan.md, research.md
D1–D11, data-model.md, contracts/companion.md, quickstart.md)

**Tests**: required, tests first. Each acceptance scenario of US1–US8 gets
a test; the companion's Discord side is a trait (`DiscordGateway`) with a
fake, so no test needs Discord.

**Proving a task**: `make test-rust STACK=checkout ARGS="-p <crate> --lib <module>"`;
`pnpm e2e:<slice>` for pages. Never the full suite while iterating.

**Ships as one release** (owner, 2026-12-21): nothing lands on main until
Phase 11 is green.

## Phase 1: Setup

- [X] T001 Add workspace members `apps/thunderforge-discord` (bin), `crates/thunderforge-discord` (lib), `crates/thunderforge-discord-protocol` (lib) to the root `Cargo.toml`, each with `license.workspace`, `[lints] workspace = true`; not in `default-members`.
- [X] T002 Add `twilight-gateway`, `twilight-http`, `twilight-model` (and `twilight-util` if used) to `[workspace.dependencies]`; only `crates/thunderforge-discord` depends on them. Check licences against the repo's deny/licence config (cargo-deny if configured).
- [X] T003 [P] `crates/thunderforge-discord-protocol/src/lib.rs`: serde types for request kinds and bodies, outcomes (fixed refusal reasons from contracts §2), post kinds and texts, post choices, role-loss choice; no sqlx, no network (agnostic core).

## Phase 2: Foundational (blocks every story)

- [X] T004 Migration `crates/thunderforge-server/migrations/<ts>_discord_companion.{up,down}.sql`: every table in data-model.md (`discord_links`, `discord_server_settings`, `discord_registrations`, `discord_world_memory`, `discord_role_limits`, `discord_invites`, `discord_requests`, `discord_posts`, `discord_companion_state`), `world_roll_records.source text not null default 'app'` with a check, and the view `discord_companion_view`.
- [X] T005 Migration `<ts>_discord_companion_role.{up,down}.sql`: a `DO` block that creates NOLOGIN role `thunderforge_discord` and grants exactly what data-model.md lists, only when the migrating role is superuser or has CREATEROLE; otherwise `RAISE NOTICE` naming the guide. Idempotent.
- [X] T006 [P] Test `crates/thunderforge-server/src/discord/role_tests.rs`: a LOGIN role in `thunderforge_discord` can insert/select `discord_requests`, select `discord_posts` and the view, write `discord_companion_state`; and is refused on `world_events`, `world_roll_records`, `users`, `world_members`, `discord_links` beyond its two columns, and every other table (enumerate `pg_tables`).
- [X] T007 Flag and card: declare `discord_companion` (`THUNDERFORGE_FEATURE_DISCORD_COMPANION`, default false) in `crates/thunderforge-server/src/settings/registry/declarations/features.rs` (grow the array), list it in `settings/features.rs`, add a "Discord" card in `settings/feature_cards.rs` owning a new `discord` section (`settings/sections.rs`), web constant in `apps/web/src/api/featureFlags.ts`.
- [X] T008 `crates/thunderforge-server/src/discord/mod.rs` (register in `lib.rs`): module skeleton; `requests.rs` with the adjudication loop: claim pending `discord_requests` (`FOR UPDATE SKIP LOCKED`), dispatch by kind, write `state`/`outcome`, `pg_notify('discord_outcomes', id)`; refuse everything with `feature_off` while the flag is off.
- [X] T009 `crates/thunderforge-server/src/network/listener.rs`: `LISTEN discord_requests` on the existing listener connection; a notification wakes the adjudication loop (in-process `Notify`); a 1 s poll remains as the net. No second listener.
- [X] T010 `crates/thunderforge-server/src/discord/posts.rs`: `queue_post(conn, world_id, happening_key, kind, text)` inserting into `discord_posts` (`ON CONFLICT (happening_key) DO NOTHING`) and `pg_notify('discord_posts')`, only when the world is registered and its post choice for that kind is on.
- [X] T011 `crates/thunderforge-server/src/discord/identity.rs`: resolve a Discord user id to a ThunderForge user via `discord_links`; refusal `not_linked` otherwise.
- [X] T012 Companion skeleton `crates/thunderforge-discord/src/`: `gateway.rs` (trait `DiscordGateway`: register commands, reply to an interaction, send DM, post to channel, list guild members, guild/member events stream) with `twilight.rs` implementation and `fake.rs` for tests; `db.rs` (sqlx pool as the companion role; insert request with `ON CONFLICT (interaction_id) DO NOTHING`; wait for outcome by `LISTEN discord_outcomes` + poll; post cursor over `discord_posts` by `LISTEN discord_posts` + poll; heartbeat into `discord_companion_state` every 15 s); `relay.rs` (interaction → request → outcome → reply; posts → channel, at most once by `post_cursor`).
- [X] T013 `apps/thunderforge-discord/src/main.rs`: clap/env config (`DATABASE_URL`, `DISCORD_BOT_TOKEN`, `DISCORD_APPLICATION_ID`), OpenTelemetry under service name `thunderforge-discord` (add to `SERVICE_NAMES` in `thunderforge-telemetry-policy`), graceful shutdown.
- [X] T014 [P] Companion tests `crates/thunderforge-discord/src/relay_tests.rs` with the fake gateway and the checkout database: a retried interaction id is one request; an outcome is replied to once; a restart resumes posts from the cursor without repeats.

**Checkpoint**: a request written by the companion is decided by the server and answered; the role holds only its grants.

## Phase 3: User Story 6 - A player links their Discord account (P2, needed by US2)

**Goal**: a person links and unlinks Discord on their account's Connections page.

- [X] T015 [P] [US6] Tests `crates/thunderforge-server/src/discord/link_tests.rs`: link flow stores one row; the same Discord account on a second person is refused naming nothing; unlink removes it; signing in with Discord (when a provider) links it; account deletion removes it; flag off hides it.
- [X] T016 [US6] `crates/thunderforge-server/src/discord/link.rs`: `GET /settings/connections/discord/link` (signed in; state + PKCE) → Discord authorize with `identify` → `GET /authentication/discord/link/callback` storing `discord_links`; client id/secret from settings secrets `DISCORD_CLIENT_ID`/`DISCORD_CLIENT_SECRET` (never the bot token); use `mbr-auth-oauth`'s discord feature if it fits, else the existing `thunderforge-axum-oauth` client. — 2026-12-21: under `/api` like every route; `thunderforge-axum-oauth` builds the URL and PKCE, reqwest does the exchange; `THUNDERFORGE_DISCORD_API_URL` points it at a stand-in for tests.
- [X] T017 [US6] GraphQL `myDiscordLink`, `unlinkDiscord` in `crates/thunderforge-server/src/discord/graphql.rs`; add both to `NOT_EXPOSED` (account consent) in `graphql/mcp_surface_tables.rs`. — also in `ACCOUNT_AND_ADMIN`.
- [X] T018 [US6] Web: `apps/web/src/pages/user/connections/DiscordSection.tsx` and its entry in `kinds.ts` (group `accounts`, flag `FEATURE_DISCORD_COMPANION`, holds identifier); `apps/web/src/api/discord.ts`.
- [X] T019 [US6] E2E in `apps/web/e2e/connections*.spec.ts` (the `connections` slice): the Discord section shows only with the flag; unlink works (link itself stubbed at the callback). — `apps/web/e2e/connections-discord.spec.ts`.

## Phase 4: User Story 1 - An operator turns the companion on (P1)

- [X] T020 [P] [US1] Tests `crates/thunderforge-server/src/discord/companion_state_tests.rs`: `discordCompanion` (admin only) reports connected when seen within 45 s, offline-since otherwise, last errors by fixed reason; flag off: no Discord option appears anywhere (GraphQL fields refuse, Connections sections hidden).
- [X] T021 [US1] `discordCompanion` query in `discord/graphql.rs` (admin; `NOT_EXPOSED`); admin section `apps/web/src/pages/admin/components/DiscordSection.tsx` registered in `adminSections.ts` under the card's section: state, servers, the install link (built from the application id), the steps from the guide. — the section is `apps/web/src/pages/admin/sections/DiscordSection.tsx` (where the admin stream's sections live), with the `discord.client_id`/`client_secret` settings under it; the guide's steps are not repeated there (the guide is T060).
- [X] T022 [US1] The companion registers its slash commands per guild on start and on joining a guild; with the flag off (read from the view) it answers every command "not switched on here". — 2026-12-21: the companion does not read the flag (an environment flag is not in the database); with it off the server refuses every request `feature_off`, which is how the companion answers (research D11a). Commands are registered per guild on joining one.

## Phase 5: User Story 2 - A Game Master registers a world in a Discord server (P1)

- [X] T023 [P] [US2] Tests `crates/thunderforge-server/src/discord/registration_tests.rs`, one per US2 scenario 1–9: install link offered; linked GM member registers at once and a welcome post is queued; non-member or unlinked refused; from Discord same as from the app; a world in another server refused naming it; a second world in the same server allowed, channel taken refused; server administrator lists and unregisters (GM told); registrations closed refused, existing kept; GM unregisters, choices kept for the same server. — also `registration_discord_tests.rs` (asked in Discord).
- [X] T024 [US2] `crates/thunderforge-server/src/discord/registration.rs`: register/unregister/list/open/close, checking membership of the GM's linked Discord account through the companion's guild member data (request kind or the state row's member cache — decide and document in research D2), records `DISCORD_REGISTRATION_CHANGED`, writes `discord_world_memory`. — research D2: the state row's `linked_members` per server.
- [X] T025 [US2] GraphQL `worldDiscordConnection`, `registerDiscordServer`, `unregisterDiscordServer` tagged `mcp::apply("connections:write"|"connections:read")`; add the scopes to `mcp/scopes.rs`; `GAME_MASTER_ONLY` entries with their phrases in `mcp/reach.rs`; satisfy the destructive-name rule for `unregister…` (`mcp_surface_tests`). — `unregister…` is not caught by the deleting-name rule (prefixes delete/remove/purge/destroy) and is not in `DISCARDING`: no destructive hint.
- [X] T026 [US2] Companion commands `/thunderforge register|unregister|worlds|registrations` in `crates/thunderforge-discord/src/commands/registration.rs`; "server administrator" = Manage Server permission from the interaction's member permissions.
- [X] T027 [P] [US2] Companion tests for those commands with the fake gateway. — `crates/thunderforge-discord/src/registration_tests.rs`.

## Phase 6: User Story 3 - The world's Connections page (P1)

- [X] T028 [P] [US3] E2E `apps/web/e2e/world-connections.spec.ts` (add to the world settings slice in `scripts/e2e/slices.json`): a GM sees the page; the Owner sees the lore repository section, a non-owner GM does not; authoring tool grants work there; `settings/system#lore-repository` and `#authoring-tools` land on the new page; Discord section shows not-registered → install button → registered (state stubbed) → broken; flag off hides the Discord section. — 2026-12-21: the spec went to the `worlds` slice, as no world settings slice exists; its Discord parts (flag off hides; invite → registered → broken → unregistered) landed with T032.
- [X] T029 [US3] New world area `connections`: `WorldAreaId`, entry in `layouts/world-frame/worldAreas.ts` (admin group, GM only), route `settings/connections` inside the `WorldSectionsPage` group in `routes/AppRoutes.tsx`, render map, `WorldFrame.tsx` path list, `telemetry/routes.ts`.
- [X] T030 [US3] Move `LoreRepositoryCard` and `AuthoringToolGrantsCard` out of `settings/WorldSystemSettingsSection.tsx` into `apps/web/src/pages/world/connections/` sections (keeping each card's role rule); anchors `#lore-repository` and `#authoring-tools` on the old page redirect.
- [X] T031 [US3] Server: change the lore repository's GitHub return path in `graphql/mutations_lore_sync_grant.rs` to `/world/{id}/settings/connections#lore-repository`; update `apps/web/e2e/lore-repository-sync.spec.ts`.
- [X] T032 [US3] `apps/web/src/pages/world/connections/DiscordSection.tsx`: server id field, install button, channel picker, state, role limits, post choices, role-loss choice, invites sent (the latter filled by US4/US5/US8). — 2026-12-21: `WorldDiscordCard.tsx` in that folder (US2 parts: server id, install button, channel picker, state, broken, unregister, last unregistered). Role limits, post choices, role-loss choice and invites are left out until their GraphQL exists (US4/US5/US8).

## Phase 7: User Story 4 - A Game Master invites a player through Discord (P1)

- [X] T033 [P] [US4] Tests `crates/thunderforge-server/src/discord/invite_tests.rs`, per US4 scenario: DM with a button only for that person; undeliverable → GM told with a shareable link; joining burns the invite in the joining transaction (spec 027); an existing account signs in, a new person signs up only where the instance allows (FR-041a); the role granted is Player or Trusted Player; the offered character is preselected; joining links Discord. — 2026-12-21: 13 tests; FR-041a is the sign-in guard leaving `/join/discord/` to the instance policy (server and web).
- [X] T034 [US4] `crates/thunderforge-server/src/discord/invites.rs` and route `GET /join/discord/:token` (auth flow reused from spec 088's join path); `sendDiscordInvite` and `discordGuildMembers` in GraphQL, listed in `ACCOUNT_AND_ADMIN` (not tools, owner 2026-12-21). — 2026-12-21: the route is the web page `/join/discord/:token` (signed in through `RequireAuthenticated`) calling `discordInvite`/`joinWithDiscordInvite`; also `discordInvites`, `revokeDiscordInvite`, `expiresInHours`. The DM is a `discord_posts` row of kind `invite`, undeliverable reported by `dm_undeliverable` (research D13).
- [X] T035 [US4] Claim screen preselection: `ActorSelectionPage.tsx` reads `?offered=<actorId>` and shows it first and selected. — 2026-12-21: first, selected (`data-offered`, `aria-current`), labelled "Offered to you"; an offer no longer open is ignored.
- [X] T036 [US4] Companion `/thunderforge invite` command and DM sending in `crates/thunderforge-discord/src/commands/invite.rs`, with fake-gateway tests. — 2026-12-21: the relay fills the member's roles from its cache; invite posts become DMs with a "Join the world" button (whole links only).

## Phase 8: User Story 5 - Discord roles limit who may be invited (P2)

- [X] T037 [P] [US5] Tests `crates/thunderforge-server/src/discord/role_limit_tests.rs` per US5 scenario: invites refused for members without an allowed role; self-join through a role; the role's grant (never Game Master); role loss with each choice: tell (GM notified, one-click removal), remove (character stays, unclaimed), nothing; a Game Master is never removed. — 2026-12-21: 10 tests; `dismissDiscordRoleLoss` keeps a member after `tell`.
- [X] T038 [US5] `discord/role_limits.rs`: `setDiscordRoleLimit`, `clearDiscordRoleLimit` (`ACCOUNT_AND_ADMIN`), `setDiscordRoleLossChoice` (tool, GM only); `role_lost` and `self_join` request handling. — 2026-12-21: `role_lost` acts once per invite (`role_lost_at`); a failed removal falls back to `tell`. Setting limits from Discord has no command in the contract: app only.
- [X] T039 [US5] Companion: `/thunderforge join`; member-update events → `role_lost` requests for members whose joining role (`via_role_id`) is gone. — 2026-12-21: roles and members reach the state row only for servers with a registered world (research D13).

## Phase 9: User Story 7 - A player rolls from Discord (P2)

- [X] T040 [P] [US7] Tests `crates/thunderforge-server/src/discord/roll_tests.rs` per US7 scenario: a roll is adjudicated by `roll_and_settle_pg` with the linked user, recorded with `source = 'discord'`, shown on the table; checks as the claimed character via `roll_check_impl`; a player cannot roll GM-only; paused world refused; attack refused without a token on the active scene; unlinked refused.
- [X] T041 [US7] `source` through `RollMeta` in `graphql/mutations_roll.rs` / `rolls/`; the app sets `app`, assistant calls `assistant`; the roll card shows "from Discord".
- [X] T042 [US7] `discord/rolls.rs` request handlers; companion `/roll` and `/check` in `crates/thunderforge-discord/src/commands/roll.rs` with fake-gateway tests.

## Phase 10: User Story 8 - The world talks in its channel (P3)

- [X] T043 [P] [US8] Tests `crates/thunderforge-server/src/discord/post_tests.rs`: each kind posts only when chosen; a GM-only roll never posts; a GM-eyes roll posts masked as players see it; a recap posts its player-visible rendering; each happening at most once; after a 24 h outage, the missed happenings in order and a one-line summary of older ones.
- [X] T044 [US8] Sessions: world event codes `SESSION_STARTED`, `SESSION_ENDED` (`world_events.rs`, `telemetry/event_names.rs`); `startSession`/`endSession` mutations (GM; tools, GAME_MASTER_ONLY); a Start/End session control in the world frame. Done as `startWorldSession`/`endWorldSession`: `endSession` is the sign-in session's.
- [X] T045 [US8] `postRecapToDiscord(recapId)` (GM; tool) and a "Post to Discord" action on the recap page.
- [X] T046 [US8] Wire `queue_post` from: roll settled (player-safe text), session events, member joined, recap posted, registration welcome; `setDiscordPostChoices` (tool, GM only). The registration welcome is the registration story's (US2).
- [X] T047 [US8] Companion: catch-up after an outage (24 h window plus one summary line) in `relay.rs`, fake-gateway test.

## Phase 11: Polish, deploy and the gate

- [X] T048 Telemetry: counters `thunderforge.discord.requests` (kind, outcome), `.posts` (kind, outcome), `.registrations` (event) following `dndbeyond/telemetry.rs`; attribute keys and `INSTRUMENTS` in `thunderforge-telemetry-policy`; describe them in spec 086 A.2 and `docs/guides/telemetry.md` word for word.
- [X] T049 Dockerfile stages `discord-cook` → `discord-build` → `thunderforge-discord` (distroless nonroot) before `server`; Makefile `discord-image`, `push-discord`; `compose.discord.yml` (restart `${RESTART_POLICY:-no}`, role creation init script for the local stack).
- [X] T050 [P] `docs/guides/discord-companion.md`: operator (Discord application, bot token, Server Members intent, client id/secret, the database role and a CloudNativePG managed-role example, deploy); Game Master (Connections, invites, role limits, posts); player (linking, rolling); server administrators (commands). Link it from the admin card.
- [X] T051 [P] Update `docs/architecture/assistants-mcp-graphql.md` (new tools and the named exceptions) and AGENTS.md's listener section (second channel on the one listener).
- [X] T052 Gate: `make test-rust STACK=checkout ARGS="--no-fail-fast -p thunderforge-server -p thunderforge -p thunderforge-mcp -p thunderforge-discord -p thunderforge-discord-protocol"`, `make lint`, `make ci`, `pnpm e2e:connections`, the world settings slice and the lore repository spec.
- [ ] T053 Hand checks per quickstart.md "By hand" with the owner's own Discord application (secrets through agent-secrets); report what was seen.

## Dependencies

- Phase 1 → Phase 2 → US6 → US2 (registration needs a linked GM).
- US1 and US3 need only Phase 2. US3's Discord section uses US2's GraphQL.
- US4, US5 need US2 (a registered world). US5's role loss needs US4's `via_role_id`.
- US7 needs US6 and US2. US8 needs US2.
- Phase 11 last; landing only after T052.

## Parallel examples

- After Phase 2: US6, US1 and the card move of US3 (T029–T031) in parallel.
- After US2: US4, US7 and US8 in parallel (different modules); US5 after US4.

## Implementation strategy

One branch, one release. Build in the order above; each phase ends with its
tests green. The card move (US3) is independent of Discord and can be done
early, but stays on the branch until the release.
