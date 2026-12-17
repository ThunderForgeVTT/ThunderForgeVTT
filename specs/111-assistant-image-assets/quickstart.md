# Quickstart: validating spec 111

## Prerequisites

- The checkout's e2e stack (`make e2e-stacks`), and its environment:
  `eval "export $(node scripts/e2e/stack.mjs env | tr '\n' ' ')"`.
- `RUST_MIN_STACK=16777216` for `cargo test` (schema building).

## Server tests

```sh
cargo test -p thunderforge-server --lib -- \
  image_upload_tickets image_assets mutations_world_images \
  mutations_actor_images mutations_assets mutations_lore_images \
  play_pause_surface mcp_surface mcp:: scopes
cargo test -p thunderforge --bin thunderforge -- mcp_ play_pause
```

Expected: every ticket kind stores an image through the route and is used
up; refusals per [contracts/upload-route.md](contracts/upload-route.md);
the surface, pause and leak tests list the 12 new tools; the merged schema
makes 118 tools.

## Contracts

```sh
node scripts/check-graphql-contract.mjs --schema   # schema.graphql current
node scripts/check-graphql-contract.mjs            # web operations valid
node scripts/check-sqlx-offline.mjs                # .sqlx current
```

## By hand, through an assistant (Game Master connection)

1. Connect with `world:read characters:write scenery:write`.
2. Ask for a portrait: the assistant calls `requestActorImageUpload`, runs
   `curl -X PUT --data-binary @portrait.webp -H 'Content-Type: image/webp'
   '<url>'`, and the actor's sheet shows it.
3. Ask for a scene background: `requestSceneImageUpload`, the `PUT`, then
   `setSceneBackground` with the answer's `id`; the scene shows it.
4. A second `PUT` to a used URL answers `410 TICKET_USED`.

## Slice

`pnpm e2e:assistants` (see tasks.md T014).
