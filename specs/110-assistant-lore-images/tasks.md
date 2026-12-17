# Tasks: An Assistant Attaches an Image to a Lore Entry

**Input**: `specs/110-assistant-lore-images/spec.md`

`S` = `crates/thunderforge-server/src`.

## Phase 1: Store

- [X] T001 Migration `crates/thunderforge-server/migrations/202612161000010000_lore_image_upload_tickets.{up,down}.sql` (FR-002).
- [X] T002 `S/lore_upload_tickets.rs`: `issue`, `claim` (one conditional update), `release`, `complete`, with checked `query!` macros on a held connection.

## Phase 2: Mutation and route

- [X] T003 Factor `authorize_lore_image_upload` out of `upload_lore_image_impl` (`S/graphql/mutations_lore_images.rs`) so the ticket refuses exactly as the upload does (FR-001).
- [X] T004 `requestLoreImageUpload` on `LoreImageMutation`, `@mcp(scope: "lore:write")`, with the flow in its description (FR-001, FR-006, FR-007).
- [X] T005 `PUT /lore-image-uploads/{ticket}` in `S/lore_upload_tickets.rs`, mounted without the signed-in layer in `apps/thunderforge/src/main.rs` (FR-003, FR-004, FR-005).
- [X] T006 Surface tables: `play_pause_surface_gated.rs` (`GATED`), `mcp/reach.rs` (nothing new: `loreEntryId` is known), regenerate `apps/thunderforge/schema.graphql`.

## Phase 3: Tests

- [X] T007 `S/lore_upload_tickets_tests.rs`: happy path, used, expired, unknown, permission revoked, too large, not an image, unreadable bytes, ticket refused for a Viewer, ended connection, and the tool called through the MCP executor (whole URL, description names the flow).

## Phase 4: Polish

- [X] T008 `docs/guides/ai-assistants.md`: a line on attaching images through an assistant.
- [x] T009 `cargo clippy -p thunderforge-server -p thunderforge-mcp --all-targets -- -D warnings`, `node scripts/check-graphql-contract.mjs`, sqlx prepare and offline check.
