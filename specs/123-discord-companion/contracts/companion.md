# Contracts: The Discord Companion

## 1. Discord commands (companion ↔ people in Discord)

Guild-scoped slash commands; every answer is ephemeral unless noted.

| Command | Who | Becomes request kind | Notes |
|---|---|---|---|
| `/thunderforge register <world>` | linked Game Master of the world, member of the server | `register` | in the channel to use; refused when registrations are closed |
| `/thunderforge unregister [world]` | that world's linked GM, or a server administrator | `unregister` | |
| `/thunderforge worlds` | server administrator | `list_worlds` | name, channel, GM of each |
| `/thunderforge registrations open\|close` | server administrator | `open_registrations` / `close_registrations` | |
| `/thunderforge invite @member [character] [trusted]` | linked GM, in the world's channel | `invite` | sends the member a DM with a button; app equivalent on Connections |
| `/thunderforge join` | member holding a self-join role | `self_join` | |
| `/roll <expression> [secret-to-gm]` | linked member of the channel's world | `roll` | public post per post choices; `secret-to-gm` = GmEyes |
| `/check <name> [advantage]` | linked member with a claimed character | `check` | |

"Server administrator" = Discord's Manage Server permission at the moment
of the command. Role loss is noticed from member updates and sent as
`role_lost`.

## 2. Postgres (companion ↔ server)

- Companion inserts `discord_requests` rows and `NOTIFY discord_requests`.
- Server (on its existing listener) adjudicates with the linked person's
  identity, sets `state` and `outcome`, `NOTIFY discord_outcomes, <id>`.
- Server inserts `discord_posts` rows and `NOTIFY discord_posts`.
- Companion polls both by cursor (posts) and pending ids (outcomes) as the
  net; a notification only wakes it.
- Refusal outcomes carry a fixed reason (`not_linked`, `not_member`,
  `not_game_master`, `paused`, `registrations_closed`, `world_elsewhere`,
  `channel_taken`, `role_not_allowed`, `feature_off`, …) and player-safe
  text.

## 3. GraphQL (app and assistants)

| Field | Kind | Who | Assistant tool |
|---|---|---|---|
| `worldDiscordConnection(worldId, guildId?)` | query | GM | yes (read, `connections:read`); `guildId` asks about a server before registering in it (installed, channels, membership) |
| `registerDiscordServer(worldId, guildId, channelId)` | mutation | GM | yes, GM only |
| `unregisterDiscordServer(worldId)` | mutation | GM | yes, GM only |
| `setDiscordPostChoices(worldId, choices)` | mutation | GM | yes, GM only |
| `setDiscordRoleLossChoice(worldId, choice)` | mutation | GM | yes, GM only |
| `setDiscordRoleLimit(worldId, roleId, grants, selfJoin)` / `clearDiscordRoleLimit` | mutation | GM | no (membership administration) |
| `sendDiscordInvite(worldId, discordUserId, offeredActorId, trusted)` | mutation | GM | no (membership administration) |
| `discordGuildMembers(worldId, search)` | query | GM | no |
| `startSession(worldId)` / `endSession(worldId)` | mutation | GM | yes, GM only |
| `postRecapToDiscord(recapId)` | mutation | GM | yes, GM only |
| `myDiscordLink` / `unlinkDiscord` | query / mutation | the person | no (account) |
| `discordCompanion` | query | administrator | no |

Link flow (under `/api`, as every server route): `GET
/api/settings/connections/discord/link` → Discord OAuth (`identify`) → `GET
/api/authentication/discord/link/callback` → back to
`/settings/connections?discord=<linked|taken|refused|expired|off|unconfigured|failed>#discord`.
Invite landing: `GET /join/discord/<token>`.

## 4. Web routes

- `/world/:id/settings/connections` (sections `#discord`, `#lore-repository`, `#authoring-tools`)
- `/world/:id/settings/system#lore-repository` and `#authoring-tools` → the new place
- `/settings/connections#discord` (account link)
- `/join/discord/:token`
