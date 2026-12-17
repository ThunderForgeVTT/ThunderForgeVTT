# Feature Specification: An Assistant Attaches an Image to a Lore Entry

**Feature Branch**: `110-assistant-lore-images`

**Created**: 2026-12-16

**Status**: Draft

**Input**: Let an MCP client (an assistant helping a Game Master) attach an
image file to a lore entry without the image bytes passing through the MCP
conversation.

## Overview

Spec 108 gave lore entries a cover and a lead image, and assistants (spec
107) may set them with `setLoreEntryImagery`, but only from an image already
uploaded to the entry. Uploading is `uploadLoreImage`, a GraphQL multipart
mutation; a field with an `Upload` argument is never a tool, because an
assistant's tool call carries JSON, not files, and an image pasted into the
conversation as base64 would cost the person tokens for nothing.

This feature adds the missing step as an **upload ticket**: the assistant
asks for a one-time URL for one entry, sends the file's bytes to that URL
from wherever the file already is (`curl` on the person's machine, its own
sandbox), and gets back the new image's id, which it hands to
`setLoreEntryImagery`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An assistant puts a picture on an entry (Priority: P1)

A Game Master asks their assistant to write up a tavern and use
`tavern.webp` from their disk as its cover. The assistant creates the
entry, asks for an upload ticket for it, uploads the file to the ticket's
URL, and sets the returned image as the entry's cover. The Game Master opens
the entry and the cover is there.

**Independent Test**: through the GraphQL mutation (as an assistant's call
would make it), request a ticket for an entry; `PUT` a PNG to the URL; the
answer names a new image of that entry; a second `PUT` to the same URL is
refused.

**Acceptance Scenarios**:

1. **Given** an entry the caller may edit, **When** they request a ticket,
   **Then** they get a URL and when it expires (10 minutes on).
2. **Given** a fresh ticket, **When** an image is sent to its URL with an
   image `Content-Type`, **Then** the answer is `201` with the new image's
   id, transcoded exactly as an upload through the app is.
3. **Given** a used ticket, **When** anything is sent to it again, **Then**
   `410` and nothing is stored.
4. **Given** a ticket older than 10 minutes, **Then** `410`.
5. **Given** a ticket whose person has since lost edit rights to the entry
   (or whose world play is paused), **Then** `403` (or `409`) and nothing
   is stored.
6. **Given** a body over the lore image limit, **Then** `413`; a
   non-image `Content-Type` is `415`; bytes that do not decode as an image
   are `422`. None of these uses the ticket up.
7. **Given** a caller who may not edit the entry, **When** they request a
   ticket, **Then** it is refused as `uploadLoreImage` refuses them.

### Edge Cases

- Someone else's or a made-up ticket reads as unknown (`404`); a ticket
  proves nothing about whose it was.
- Two uploads racing on one ticket: one claim wins, the other is `410`.
- The assistant connection that asked for the ticket is ended before the
  upload: the ticket no longer works.
- An administrator's own session may ask for a ticket on any entry; the
  ticket carries that only while they are still an administrator. An
  assistant's call is never an administrator's.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `requestLoreImageUpload(loreEntryId: UUID!):
  LoreImageUploadTicket!` (`@mcp(scope: "lore:write")`) returns `{ id,
  loreEntryId, url, expiresAt }`. It refuses exactly as `uploadLoreImage`
  does: Editor-or-above on the entry, and not while the world's play is
  paused.
- **FR-002**: The ticket's secret is 32 random bytes (URL-safe base64), shown
  once in the URL and stored only as its SHA-256 hash, with the person, the
  entry, whether it was issued with administrator rights, and the assistant
  connection that asked (when one did).
- **FR-003**: A ticket works once, for 10 minutes. It is used up only by a
  stored image; a refused upload leaves it usable until it expires.
- **FR-004**: `PUT /api/lore-image-uploads/{ticket}` takes the raw bytes with
  a `Content-Type: image/*` header and no other credential. It re-checks the
  person's rights and the pause at use time by calling the same
  `upload_lore_image_impl` the app's upload does, so size limit and
  transcoding are the same.
- **FR-005**: Answers are JSON. Success is `201` with `{ id, loreEntryId,
  url, thumbnailUrl, byteSize }`. Refusals carry `{ code, message }`:
  `404 TICKET_UNKNOWN`, `410 TICKET_USED`, `410 TICKET_EXPIRED`,
  `403 FORBIDDEN`, `409 WORLD_PLAY_PAUSED`, `413 TOO_LARGE`,
  `415 NOT_AN_IMAGE`, `422 UNREADABLE_IMAGE`.
- **FR-006**: The URL is whole (`THUNDERFORGE_PUBLIC_URL`) on an assistant's
  call, root-relative otherwise.
- **FR-007**: The tool's description tells an assistant the whole flow:
  request, upload (`curl -X PUT --data-binary @file -H 'Content-Type:
  image/webp' <url>`), then `setLoreEntryImagery` with the returned id.
- **FR-008**: The ticket's secret never appears in a log or a span: traces
  record the route template, not the path.

### Key Entities

- **Lore image upload ticket** (`lore_image_upload_tickets`): `id`,
  `token_hash`, `user_id`, `lore_entry_id`, `as_admin`, `connection_id`
  (nullable), `expires_at`, `used_at`, `asset_id`, `created_at`.

## Success Criteria *(mandatory)*

- **SC-001**: An assistant attaches a cover to an entry in three calls, none
  of which carries the image's bytes.
- **SC-002**: Every refusal in FR-005 is covered by a server test.

## Assumptions

- `PUT` because the URL names the one thing it creates, and nothing else in
  the API takes raw bytes; the image is not multipart.
- A refused upload does not use the ticket up, in the spirit of invite burns
  (a use burns only when the thing happens).
- A Game Master's *character* connection returns writes as `{ id, written }`
  only (spec 107); a ticket asked for that way loses its URL. Game Masters
  attach images through their Game Master connection.
