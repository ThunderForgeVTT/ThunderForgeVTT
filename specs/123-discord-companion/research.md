# Research: The Discord Companion

Taken from the code on main at `f2b673e6` (2026-12-21). Each decision cites
what exists; file paths are relative to the repository root.

## D1 — The companion is its own binary, Postgres its only line to the server

**Exists**: separate Rust apps already ship from this workspace
(`apps/telemetry-gateway`, `apps/thunderforge-local-ai`), each a thin
binary over a library crate, built in its own Dockerfile stages
(`Dockerfile` gateway-cook → gateway-build → final, distroless nonroot) with
`*-image` / `push-*` Makefile targets and a Flux overlay in fluxified.

**Decision**: `apps/thunderforge-discord` (binary) over
`crates/thunderforge-discord` (the companion's logic: commands, posting,
the Postgres side) and `crates/thunderforge-discord-protocol` (the request,
outcome and post row types, shared with the server so both sides agree on
one definition). Dockerfile stages `discord-cook` → `discord-build` →
`thunderforge-discord` before `server`; Makefile `discord-image`,
`push-discord`; a fluxified overlay `discord-deployment.yaml`, replicas 1;
an optional `compose.discord.yml`. Off unless deployed and the flag is on.

**Alternatives**: in-process in the server (rejected by FR-002/FR-003:
the bot token must never be in the server); HTTP API (rejected by FR-010).

## D2 — Requests in, outcomes and posts out, through three tables

**Exists**: the server delivers world events by a 100 ms cursor poll woken
by one `PgListener` (`crates/thunderforge-server/src/network/listener.rs`);
job tables are claimed with `FOR UPDATE SKIP LOCKED` and state-guarded
updates (`dndbeyond/jobs.rs`). `world_events` rows are unfiltered: per-viewer
filtering happens in the GraphQL subscription (`graphql/subscriptions.rs`),
and hidden roll numbers live in `world_roll_records`.

**Decision**:
- `discord_requests` (companion writes): what was asked, by which Discord
  user in which server/channel, a unique `(discord_interaction_id)` so a
  retry is the same request (FR-012). The server adjudicates each with the
  linked person's identity, exactly as the app path (rolls call
  `roll_and_settle_pg` / `roll_check_impl`; invites, registration and the
  rest their own server functions), and writes the outcome on the row.
- `discord_posts` (server writes): the player-safe text of each happening to
  post to a channel, rendered by the server as a player sees it (FR-013,
  FR-060), unique per happening (FR-061).
- `discord_companion_state` (companion writes one row): last seen, connected
  servers, errors; read by the admin card and the Connections page.
- The server learns of new requests by `LISTEN discord_requests` on its
  **existing** listener connection (no second LISTEN, AGENTS.md); the
  companion uses its own single `PgListener` for `discord_outcomes` and
  `discord_posts`, plus a cursor poll as the net.
- The companion never reads `world_events`, `world_roll_records` or any
  world table.

**Decision (T024, 2026-12-21): how the server knows a Game Master's linked
Discord account is a member of a server.** The server holds no bot token
and never calls Discord (FR-003), so it goes by what the companion reports:
- The companion keeps each server's member ids in memory (fetched with the
  Server Members intent when the server becomes available, kept current from
  member add, update and remove events) and its text channels (from the
  server's create event, kept current from channel events).
- Each heartbeat it reads `discord_links.discord_user_id` (already granted)
  and writes, per server in `discord_companion_state.guilds`, the
  `channels` and the `linked_members`: the linked accounts among the
  members, never anyone else. It heartbeats at once when it joins a server.
- A registration from the app (Connections page or assistant) is allowed
  only when the companion is connected (seen within 45 s), is in the server,
  reports the Game Master's linked account among `linked_members`, and can
  see the chosen channel. Otherwise it is refused `COMPANION_OFFLINE`,
  `NOT_INSTALLED`, `NOT_IN_SERVER` or `UNKNOWN_CHANNEL`.
- A registration asked in Discord needs none of it: the interaction itself
  came from a member of that server.

Why: no new grant, table or credential for either side; the companion stays
least-privilege (it already reads the linked ids), the server stays the one
that decides. The cost is staleness of at most one heartbeat (15 s) after a
person links or joins a server. Rejected: the server calling Discord (needs
the bot token, against FR-003); a request/response round trip through
`discord_requests` for membership (a second protocol for a 15 s gain).

## D3 — A restricted database role for the companion

**Exists**: no restricted roles; compose stacks run as `postgres`; vtt-dev
as the table-owning `thunderforge` role; ADR-125 section 4 plans the move
off the superuser in its own spec; row-level security exists only on
`user_credentials`. The migrating role likely lacks CREATEROLE (unverified
for CloudNativePG's app user).

**Decision**: a migration creates `thunderforge_discord` as a NOLOGIN group
role only when the migrating role may (`DO` block checking
`rolcreaterole`/superuser; otherwise a NOTICE), and grants it exactly:
INSERT and SELECT on `discord_requests` (own rows by `source`), SELECT on
`discord_posts`, `discord_bindings` (the server/channel/world columns it
needs, through a view), INSERT/UPDATE on `discord_companion_state`, and
nothing else. The operator creates the LOGIN role that is a member of it
(documented, with a CloudNativePG managed-role example and a compose
init script). A server-side check at start says whether the companion's
role holds more than these grants. Does not wait for the ADR-125 spec.

## D4 — Linking a Discord account

**Exists**: Discord is a sign-in provider preset (`identify email`);
`user_oauth_accounts` stores the Discord user id with uniqueness both ways;
linking happens only inside sign-in; there is no link-while-signed-in route,
no unlink, and no read of linked accounts.

**Decision**: a "link Discord" OAuth flow for a signed-in person, scope
`identify` only, using the companion's Discord application (client id and
secret held by the server as secrets; the bot token stays only in the
companion, FR-003). Stored in a new `discord_links` table (user id, Discord
user id unique, display name, linked at), separate from sign-in identities
so it works when Discord is not a sign-in provider (FR-022). When a person
signs in with Discord and Discord is a provider, the link is made from that
identity too. Unlink removes the row. A new kind on the account's
Connections page (`apps/web/src/pages/user/connections/kinds.ts`, group
"accounts") with its section. Linking is OAuth consent: not an assistant
tool (Constitution VIII's named exception).

## D5 — Invites through Discord

**Exists**: invite codes are Owner/GM only, always join as Player, burn in
the joining transaction (spec 027); claiming is a separate step, one claim
per member (`world_actor_claims` unique on member); the claim screen takes
no preselection; spec 088: a world link never creates an account.

**Decision**: `discord_invites` (world, Discord member, offered actor,
role Player/Trusted Player, single use, expiry, state). The DM button opens
`/join/discord/<token>`: sign in (or sign up only where the instance allows
it, FR-041a), join with the invite's role in one transaction that burns it
(spec 027's rule), link Discord, then the claim screen with the offered
character preselected (`?offered=<actor>`). Not an assistant tool (FR-071).

## D6 — Rolls from Discord

**Exists**: `rollDice` → `roll_and_settle_pg` checks membership, pause,
visibility (`may_roll`), resolves with the server's RNG and records
`world_roll_records` + event 36; checks via `roll_check_impl`; attacks
need an attacker token on a scene; no record of where a roll came from.

**Decision**: `/roll <expr>` and `/check <name>` adjudicated through the
same functions with the linked user; a `source` column on
`world_roll_records` (`app`, `assistant`, `discord`) and a facet so the
table shows "from Discord" (FR-053). The character rolled as is the one the
person claimed in that world; with none, they roll as themselves. Attacks
from Discord only when the character has a token on the active scene;
otherwise the command says so. GM-secret rolls are made in the app only
(US7); Discord shows players exactly what the table shows them.

## D7 — Session start and end

**Exists**: no session concept; recaps have no published state and record
no event; lifting a pause records no event.

**Decision (owner, 2026-12-21)**: two world events, `SESSION_STARTED` and
`SESSION_ENDED`, recorded by a Game Master's Start session / End session
action in the world frame (and an assistant tool, GM only — it is not
membership administration). A recap gets a "Post to Discord" action that
queues its player-visible rendering as a post. New event codes registered in
`telemetry/event_names.rs`.

## D8 — The world's Connections page

**Exists**: world settings is one scrolling area at
`/world/:id/settings/system` (`WorldSectionsPage`, `worldAreas.ts`), whose
"Content and contributors" group holds `AuthoringToolGrantsCard` (GM),
`AssistantsCard` (stays) and `LoreRepositoryCard` (Owner only); the lore
repository's GitHub return path is hard-coded on the server
(`graphql/mutations_lore_sync_grant.rs`); spec 114 redirects old addresses
with `<Navigate replace>`.

**Decision**: a new world area `connections` at
`/world/:id/settings/connections`, shown to Game Masters, holding three
sections: Discord (when the flag is on), Lore repository (Owner only, as
today) and Authoring tool grants (any GM). The cards leave
`settings/system`; `settings/system#lore-repository` and
`#authoring-tools` anchors lead to their new place; the GitHub return path
changes to the new address; `apps/web/e2e/lore-repository-sync.spec.ts`
follows.

## D9 — Assistant (MCP) surface

**Exists**: a field becomes a tool by the `mcp::apply(scope)` directive;
membership administration is on the `ACCOUNT_AND_ADMIN` deny list
("never a tool"); `GAME_MASTER_ONLY` in `mcp/reach.rs`; names starting with
`remove`/`delete` are treated as destructive.

**Decision (owner, 2026-12-21)**: tools for `registerDiscordServer`,
`unregisterDiscordServer`, `setDiscordPostChoices`, `setDiscordRoleLossChoice`,
`worldDiscordConnection` (read), `startSession`, `endSession`,
`postRecapToDiscord`, all `GAME_MASTER_ONLY`, under a new scope
`connections:write` / `connections:read`. Discord invites, role limits and
linking go to `ACCOUNT_AND_ADMIN` / `NOT_EXPOSED` with reasons.

## D10 — The Discord library

**Exists**: no Discord library in `Cargo.lock`; the shared crates offer
Discord OAuth only (`mbr-auth-oauth` discord feature), not a bot client.

**Decision**: `twilight` (gateway, http, model, interactions as separate
crates; tokio; no framework). The companion uses guild-scoped slash
commands, buttons and DMs. Needed gateway intents: GUILDS, and
GUILD_MEMBERS (privileged) for the invite picker and noticing role loss;
the operator guide says to switch it on in the Developer Portal (no
approval is needed under 100 servers, the self-hosted case). The link
flow may use `mbr-auth-oauth`'s discord feature if it fits; the bot itself
has no shared equivalent, and whether a generic bot client belongs in the
shared crates is raised as a proposal, not a blocker.

**Alternatives**: serenity (larger, framework-shaped, caches more than this
needs); poise (on serenity).

## D11 — Flag, admin card and telemetry

**Exists**: flags are declared in `settings/registry/declarations/features.rs`
(a sized array), listed in `settings/features.rs`, and need a card in
`settings/feature_cards.rs`; counters follow `dndbeyond/telemetry.rs` with
attributes from `thunderforge-telemetry-policy`'s lists and instruments in
`INSTRUMENTS`; `docs/guides/telemetry.md` must match spec 086 A.2 word for
word.

**Decision**: flag `discord_companion`
(`THUNDERFORGE_FEATURE_DISCORD_COMPANION`, default off), a "Discord" card
owning an admin section showing the companion's state row; counters
`thunderforge.discord.requests` (kind, outcome), `thunderforge.discord.posts`
(kind, outcome), `thunderforge.discord.registrations` (event) with fixed
attributes only; the companion exports its own telemetry under a new
service name, on by default (Constitution VII), with the same rules.

## D11a — The flag, seen from Discord (T022)

The companion does not read `feature.discord_companion`: a flag set by its
environment variable is not in the database, and the companion reads no
instance settings. With the feature off, the server refuses every request
`feature_off` ("Discord is not switched on here."), which is how a running
companion answers every command; it still heartbeats, so the admin card
shows it. This replaces "does nothing but report that it is switched off" in
US1 scenario 1 with the same effect for people in Discord.

## D12 — What a newly registered world posts

**Decision (owner, 2026-12-21)**: rolls only. Session start and end, recaps
and characters joining are off until the Game Master switches them on
(FR-060). `PostChoices::default()` in `thunderforge-discord-protocol` is
`{rolls: true, sessions: false, recaps: false, joins: false}`, a stored
choice missing a kind reads that kind as off except rolls, and the column
default on `discord_registrations.post_choices` follows (migration
`202612231000020000_discord_link_register`). The foundation had sessions and
recaps on.
