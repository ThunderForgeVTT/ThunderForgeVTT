# Tasks: An Assistant Manages a World's Images

**Input**: `specs/111-assistant-image-assets/spec.md`

`S` = `crates/thunderforge-server/src`.

## Phase 1: One ticket for every target

- [ ] T001 Migration `crates/thunderforge-server/migrations/202612171000010000_image_upload_tickets.{up,down}.sql`: rename spec 110's table, `target_kind`, `target_id`, `role` (FR-001).
- [ ] T002 `S/lore_upload_tickets.rs` becomes `S/image_upload_tickets.rs`: a `Target`, `issue`/`claim` over it, and the route dispatching to each target's upload; `/image-uploads/{ticket}` beside `/lore-image-uploads/{ticket}` (FR-003).

## Phase 2: Each target's rules, once

- [ ] T003 Factor `authorize_actor_image_upload` out of `upload_actor_image_impl` (`S/graphql/mutations_actor_images.rs`).
- [ ] T004 Factor `authorize_world_image_upload` and a typed `store_world_image` out of `upload_world_image_impl` (`S/graphql/mutations_world_images.rs`).
- [ ] T005 Factor `authorize_canvas_image_upload` out of `upload_canvas_image_impl` (`S/graphql/mutations_assets.rs`).

## Phase 3: Tools

- [ ] T006 `S/graphql/image_assets.rs`: `requestActorImageUpload`, `requestWorldImageUpload`, `requestSceneImageUpload` (FR-002, FR-008); `loreEntryImages`, `actorImages`, `worldImages`, `sceneImages` (FR-004); `setSceneBackground` (FR-005); `removeLoreImage`, `clearSceneBackground` (FR-006).
- [ ] T007 Tag `removeActorImage` and `removeWorldImage` `@mcp(scope: "content:delete")` (FR-006).
- [ ] T008 `S/mcp/scopes.rs`: `scenery:write`; `content:delete`'s words (FR-007).
- [ ] T009 Surface tables: `mcp_surface_tables.rs`, `play_pause_surface_gated.rs` (and its seed), `mcp/reach.rs` (`loreImageId`, a scene image's `assetId`); regenerate `apps/thunderforge/schema.graphql`; tool count in `apps/thunderforge/src/mcp_mount.rs`.

## Phase 4: Tests

- [ ] T010 `S/image_upload_tickets_tests.rs`: spec 110's tests on the renamed module, plus an actor, a world and a scene ticket stored through the route, an actor ticket refused at use, an unknown role refused at request, and the request tools through the MCP executor.
- [ ] T011 `S/graphql/image_assets_tests.rs`: the reads, `setSceneBackground` and its in-play refusal, `clearSceneBackground`, `removeLoreImage` (refused while the text uses it; takes the cover off).

## Phase 5: Polish

- [ ] T012 `docs/guides/ai-assistants.md`: pictures for characters, the world and scenes; the new permission.
- [ ] T013 `cargo clippy -p thunderforge-server -p thunderforge-mcp -p thunderforge --all-targets -- -D warnings`, `node scripts/check-graphql-contract.mjs`, sqlx prepare and offline check.
