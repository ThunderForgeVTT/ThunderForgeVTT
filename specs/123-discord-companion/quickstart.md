# Quickstart: Proving Spec 123

## Prerequisites

- The checkout's own stack (spec 089) with the flag
  `THUNDERFORGE_FEATURE_DISCORD_COMPANION=true`.
- For hand checks only: a Discord application of the operator's own with a
  bot token, client id and secret, Server Members intent on, and a test
  server. Secrets go in through agent-secrets, never in chat.

## Automated (no Discord needed)

The companion's Discord side sits behind a trait; tests drive it with a fake
gateway, so every story runs in CI without Discord:

```sh
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib discord"
make test-rust STACK=checkout ARGS="-p thunderforge-discord"
pnpm e2e:connections   # account link section, world Connections page
pnpm e2e:<world-settings slice>   # moved cards and redirects
```

Expected: each acceptance scenario of US1–US8 has a test; the companion's
role is refused on every table outside its grants; a request retried with
the same interaction id is decided once; a roll from Discord is recorded
with `source = discord` and shown on the table.

## By hand (real Discord)

1. Operator: deploy the companion (`make push-discord`), turn the flag on;
   the admin card shows it connected.
2. GM: on the world's Connections page, enter the server id → "Invite to
   your server" → install → pick a channel: registered; the channel gets
   the welcome message.
3. Server admin: `/thunderforge worlds` lists it; `registrations close`
   blocks a second world.
4. GM: invite a member with an offered character; the member's DM button
   lands them on the claim screen with it chosen.
5. Player: link Discord on the account's Connections page; `/roll 1d20+5`
   in the channel: the roll shows in Discord and on the table.
6. GM: Start session, End session, Post recap to Discord: each posts once.
7. Remove the bot from the server: the Connections page shows it broken.
