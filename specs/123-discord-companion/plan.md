# Implementation Plan: The Discord Companion

**Branch**: `123-discord-companion` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/123-discord-companion/spec.md`

## Summary

An optional bot process, `apps/thunderforge-discord`, deployed on its own,
connects one ThunderForge instance to Discord servers. It speaks to the
server only through Postgres: it writes request rows, the server
adjudicates them with the linked person's identity through the same
functions the app uses, and the server writes outcomes and player-safe
posts that the companion relays. Game Masters register a world in a server
from the world's new **Connections** page (which also takes the lore
repository and authoring tool grants cards), invite members through Discord
with an offered character, limit who may join by Discord role, and choose
what the channel hears; players link their Discord account on their
account's Connections page and roll from Discord. Design decisions are in
[research.md](research.md) (D1–D11).

## Technical Context

**Language/Version**: Rust (workspace edition, stable); TypeScript/React for the web pages

**Primary Dependencies**: server: Axum, async-graphql, sqlx; companion: twilight (gateway, http, model), sqlx, tokio; the shared crates' OpenTelemetry setup

**Storage**: PostgreSQL; eight new tables, one changed column ([data-model.md](data-model.md)); a restricted NOLOGIN role

**Testing**: `make test-rust STACK=checkout` for server and companion (Discord behind a trait with a fake); Playwright slices for the pages

**Target Platform**: Linux containers (server unchanged; companion a new distroless image); web app

**Project Type**: web service + separate worker binary + web app (existing monorepo)

**Performance Goals**: a Discord roll appears on the table within 2 s (SC); a request is decided within 1 s of its notification; posts within 5 s of the happening

**Constraints**: the bot token only in the companion (FR-003); no new HTTP API to the server (FR-010); one LISTEN connection per process (AGENTS.md); the companion's role reads only what it posts; telemetry counts only

**Scale/Scope**: one companion per instance; self-hosted servers well under 100 guilds; 8 user stories

## Constitution Check

| Principle | Check | Status |
|---|---|---|
| I. ECS owns simulation, React owns chrome | No engine change; rolls show through the existing roll events | ✓ |
| II. Plugin-modular engine | n/a | ✓ |
| III. Ownership & authorization at the data boundary | Every request adjudicated by the server with the linked person's own checks; the companion's database role is least-privilege | ✓ |
| IV. Specs before divergent implementation | Spec 123 clarified (2026-12-20, 2026-12-21); new binary and protocol recorded in research | ✓ |
| V. Verify before claiming done | Tests per acceptance scenario; quickstart by hand with a real Discord | ✓ |
| VI. Every feature proven by its own slice | Server and companion tests; `e2e:connections` and the world settings slice | ✓ |
| VII. Telemetry on, anonymous | Counters with fixed attributes; companion exports under its own service name; A.2 and the guide updated together | ✓ |
| VIII. Assistants and the app do the same things | Registration, post choices, role-loss choice, sessions, recap posting: tools, GM only. Named exceptions: Discord invites and role limits (membership administration, owner 2026-12-21), Discord linking (account consent) | ✓ with named exceptions |

**Never an AI Game Master**: the companion relays commands and posts records; it writes no game text (FR-072). ✓

**Post-design re-check**: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/123-discord-companion/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/companion.md
└── checklists/requirements.md
```

### Source Code (repository root)

```text
apps/thunderforge-discord/            # the companion binary (new)
crates/thunderforge-discord/          # companion logic: commands, relay, state (new)
crates/thunderforge-discord-protocol/ # request/outcome/post types shared with the server (new)
crates/thunderforge-server/
├── migrations/                       # discord_* tables, roll source, role, events
├── src/discord/                      # adjudication, posts writer, GraphQL, link flow (new)
├── src/network/listener.rs           # + LISTEN discord_requests on the same connection
├── src/graphql/mutations_roll*.rs    # roll source
├── src/settings/…                    # flag + card
└── src/mcp/…                         # tool tags, GAME_MASTER_ONLY, deny lists
apps/web/src/pages/world/connections/ # the world's Connections page (new); moved cards
apps/web/src/pages/user/connections/  # Discord link kind
apps/web/src/pages/join/              # /join/discord/:token
Dockerfile, Makefile, compose.discord.yml, docs/guides/discord-companion.md
```

**Structure Decision**: follows the telemetry gateway's precedent: thin app,
library crates, its own image and Flux overlay.

## Phasing (for tasks)

1. Foundation: protocol crate, migrations, flag and card, listener channel, companion skeleton with a fake gateway.
2. US3 + the moved cards (the world's Connections page).
3. US1 operator, US2 registration and server administrators.
4. US6 linking (account Connections page).
5. US4 invites, US5 role limits and role loss.
6. US7 rolls; sessions and recap posting; US8 posts.
7. Deploy pieces, guides, telemetry, the full gate. Ships as one release (owner, 2026-12-21).

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| A second deployable | FR-002/003: the bot token never in the server; optional | In-process would put the token in the server |
| Three request/post tables instead of reading world events | FR-013: the companion may read only what it posts; world events are unfiltered | Reading `world_events` would expose GM-only data to the companion's role |
