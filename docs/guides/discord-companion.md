# Discord

ThunderForge can work with Discord through the **Discord companion**, a
small program that runs beside your ThunderForge server and holds your
Discord application's bot. With it:

- a Game Master registers a world in a Discord server and a channel there,
  invites members of that server into the world, and lets Discord roles
  decide who may join;
- players link their Discord account to ThunderForge, then roll dice and
  checks in the world's channel, and the rolls land on the table;
- the channel hears what the world chose to tell it: rolls, sessions
  starting and ending, members joining, recaps.

This guide has a part for each person involved: the operator who runs the
instance, the Game Master, the player, and the Discord server's
administrators.

## What the companion stores, what it posts, and what Discord sees

The companion stores no Discord message content. It keeps the Discord ids
it needs to answer, to bind a world to a channel, to avoid doing something
twice and to edit its own posts: server, channel, member and message ids.
They are deleted with the link, registration or world they belong to.

It posts only what the world chose: a registration's welcome, rolls (as the
players may see them, never a secret roll's result), sessions starting and
ending, members joining, and recaps the Game Master posts. Invites go to
the invited member alone, as a direct message.

**Discord sees everything posted to a channel**, and so does everyone who
can read that channel. Choose the channel with that in mind, and keep
secrets in ThunderForge.

## Operator: running the companion

### 1. Make a Discord application

In the [Discord Developer Portal](https://discord.com/developers/applications):

1. **New Application**, named as your players should see it.
2. **General Information**: copy the **Application ID**. It is also the
   OAuth2 **client id**.
3. **OAuth2**: copy the **client secret** (Reset Secret shows it once). Add
   the redirect `https://<your instance>/authentication/discord/link/callback`.
4. **Bot**: **Reset Token** and copy the **bot token**. Under
   **Privileged Gateway Intents**, switch on **Server Members Intent**: the
   companion needs it to see members and their roles, for invites and role
   limits. Leave the others off.

Keep the bot token and the client secret like passwords. The **bot token
goes to the companion alone**; the server never needs it. The **client id
and secret go to the server alone**, so members can link their accounts.

### 2. Configure the server

In **Admin → Settings → Discord** (or through the environment):

| Setting | Environment variable |
| --- | --- |
| Discord, switched on | `THUNDERFORGE_FEATURE_DISCORD_COMPANION=true` |
| Client id | `DISCORD_CLIENT_ID` |
| Client secret | `DISCORD_CLIENT_SECRET` |

With the switch off, no Discord option appears anywhere and every request
from the companion is refused. Links, registrations and choices are kept,
dormant, until it is switched back on.

### 3. The database role

The companion talks to the server only through the instance's Postgres. It
connects as a **login role of its own** that is a member of
`thunderforge_discord`, the group role the server's migrations create and
grant. That group may only read the Discord tables it needs, write its
requests and its own state row: nothing else in the database.

The migrations create `thunderforge_discord` when the role running them may
create roles (a superuser, or `CREATEROLE`). If it may not, the migration
says so in a notice and changes nothing; create the group role yourself,
then run the migrations again:

```sql
CREATE ROLE thunderforge_discord NOLOGIN;
```

Then make the companion's login role:

```sql
CREATE ROLE thunderforge_discord_companion LOGIN PASSWORD '<a long random password>'
  IN ROLE thunderforge_discord;
```

On Kubernetes with **CloudNativePG**, declare it as a managed role of the
cluster instead, with its password in a secret:

```yaml
apiVersion: postgresql.cnpg.io/v1
kind: Cluster
metadata:
  name: thunderforge-db
spec:
  managed:
    roles:
      - name: thunderforge_discord_companion
        ensure: present
        login: true
        inRoles:
          - thunderforge_discord
        passwordSecret:
          name: thunderforge-discord-db
---
apiVersion: v1
kind: Secret
metadata:
  name: thunderforge-discord-db
type: kubernetes.io/basic-auth
stringData:
  username: thunderforge_discord_companion
  password: <a long random password>
```

CloudNativePG adds the role to `thunderforge_discord` once that group role
exists, so it is fine for the server's first start to make it.

### 4. Deploy the companion

The companion is its own image, `thunderforge-discord`, built from this
repository's Dockerfile (`docker build --target thunderforge-discord .`, or
`make discord-image`). It listens on nothing: it connects out to Discord
and to Postgres. Run exactly one per instance. It reads:

| Variable | What |
| --- | --- |
| `DATABASE_URL` | The instance's Postgres, as the login role above |
| `DISCORD_BOT_TOKEN` | The bot token |
| `DISCORD_APPLICATION_ID` | The application id |
| `TELEMETRY` | `false` to turn its telemetry off |

Like the server, the companion sends anonymous counts to the project by
default (requests by kind and outcome, posts by kind and outcome, never a
Discord id, name, channel, world or message), and
[the telemetry guide](telemetry.md) applies to it. `TELEMETRY=false` or
`OTEL_SDK_DISABLED=true` turns it off; `OTEL_EXPORTER_OTLP_ENDPOINT` sends
it to your own collector.

Locally, beside `compose.yml`:

```sh
# .env: DISCORD_BOT_TOKEN, DISCORD_APPLICATION_ID, DISCORD_CLIENT_ID, DISCORD_CLIENT_SECRET
docker compose -f compose.yml -f compose.discord.yml up -d --build
```

`compose.discord.yml` switches Discord on for the app, makes the
companion's login role once the app has migrated, and starts the companion.

### 5. Check it

**Admin → Settings → Discord** shows the companion connected or offline
(and since when), the Discord application's name, the servers it is in,
and the last error it met, by a fixed reason: the bot token refused, the
Server Members intent refused, a permission missing, rate limited, or
Discord unreachable. It also offers the link to Discord's install screen.

## Game Master: your world in Discord

On your world's **Connections** page, under Discord:

1. **Register the world.** Enter your Discord server, follow **Invite to
   your server** if the companion is not in it yet, and pick the channel
   that speaks for the world. The channel gets a welcome message. You can
   also register from Discord with `/thunderforge register world:<name>`
   in the channel. A world is in at most one server and one channel.
2. **Choose what the channel hears**: rolls, sessions starting and ending,
   members joining, recaps. Rolls are on by default. A secret roll's result
   is never posted.
3. **Invite members**: pick a member of the server and, if you like, an
   open character to offer them. They get a direct message with a button
   that brings them into the world, on the claim screen with that character
   chosen. In Discord: `/thunderforge invite member:@them`. If Discord
   will not deliver the message (they take no direct messages from the
   server), you are told.
4. **Role limits**: let holders of a Discord role join as Player or
   Trusted Player, and say whether they may join by themselves with
   `/thunderforge join`. A role never grants Game Master.
5. **When a member loses that role**, choose what happens: tell you and
   offer the removal (the default), remove them (their character stays in
   the world, unclaimed), or nothing. A Game Master is never removed.
6. **Sessions and recaps**: **Start session** and **End session** in the
   world, and **Post to Discord** on a recap, each post once.

**Unregister** on the same page, or `/thunderforge unregister` in the
channel, ends it at once; the world remembers its choices for that server
if you register it there again.

## Player: linking and rolling

1. On your account's **Connections** page, **Link Discord**. Discord asks
   you to share your identity only: ThunderForge learns your Discord id and
   nothing else. Unlink there at any time.
2. In the world's channel:
   - `/roll expression:1d20+5` rolls dice; `secret-to-gm:true` shows the
     result to the Game Master alone.
   - `/check name:Stealth` rolls a check, save or attack as your character,
     with `advantage` or `disadvantage` if you have it.

The roll is recorded on the table like any other, marked as rolled from
Discord. If you are not linked, not a member of the world, or have no
character, the companion tells you so, privately.

## Discord server administrators

Members with **Manage Server** in the Discord server may, in any channel:

- `/thunderforge worlds`: list the ThunderForge worlds registered in this
  server;
- `/thunderforge registrations action:close` (or `open`): stop or allow new
  worlds being registered here;
- `/thunderforge unregister world:<name>`: unregister any world from this
  server, whoever registered it.

Removing the companion from the server breaks every registration in it;
the Game Masters see that on their Connections pages.
