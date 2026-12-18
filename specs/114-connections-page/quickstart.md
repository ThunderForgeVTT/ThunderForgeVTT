# Quickstart: proving the Connections Page

## Prerequisites

- A dev stack for this checkout: `make e2e-stacks`, or `pnpm dev` with the
  server.
- A debug build of the worker for the local AI section:
  `cargo build -p thunderforge-local-ai`.
- `feature.ai_assistants` and `feature.image_generation` switched on
  (Admin → Settings), unless the step says otherwise.

## Automated

| Check | Command | Expect |
| --- | --- | --- |
| Kinds list | `pnpm --filter @thunderforge/web exec vitest run src/pages/user/connections` | anchors and legacy paths are unique; `kindForAnchor` resolves both and rejects others |
| Types and lint | `pnpm --filter @thunderforge/web exec tsc --noEmit -p .`, eslint and prettier on the touched files | clean |
| Server words | `cargo test -p thunderforge-server --lib -- image_generation` | the "no generator connected" assertions pass with the new words |
| Slice | `pnpm e2e:connections` (one shard) | green; record the result and wall time in tasks.md |

## By hand (Constitution V)

1. Sign in. Open the header **Menu** and choose **Connections**. The page
   shows Assistants and Local AI suites. See [contracts/ui.md](contracts/ui.md).
2. Create a local AI key. Its secret shows once. Start the worker with it:
   the key shows as connected.
3. Connect an assistant (or mint one in a debug build). It shows its worlds,
   scopes and recent calls. Disconnect it: it leaves the list, and its next
   call is refused.
4. Visit `/settings/assistants` and `/settings/local-ai`. Each lands on its
   section, and Back does not return to the old address.
5. Switch `feature.image_generation` off. The Local AI suites section and its
   link in the in-page list are gone. `/settings/local-ai` shows "Local AI
   suites is switched off on this instance."
6. Switch both features off. The page says no outside connections are
   offered, and the menu entry and welcome card remain.
7. In the browser's device mode at 375 px, repeat steps 1–3. Nothing scrolls
   sideways, a 60-character key name wraps, and every button is reachable
   with a thumb.
8. With no suite connected, open a character's portrait: there is no
   Generate button and no hint (FR-018). Start the worker: Generate appears
   within a few seconds, without a reload. Ask an assistant for a picture
   with no suite connected: its refusal says **Profile → Connections**.
