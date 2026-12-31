# Each shared rule has one definition (T032, T033)

Checked 2026-12-31. FR-018, SC-009.

## A change in one place reaches both servers

Both servers' tests read the same requests and expected answers from
`crates/thunderforge-site/fixtures/demo-answers.json`. Each rule below was
changed once, in the file named, and both tests were run. The changes were
temporary and are not in the branch. With no change, both tests passed.

| Rule changed | File | Homepage server | Game server |
|---|---|---|---|
| Which endpoint is the project's (the tier) | `thunderforge-telemetry-policy/src/tier.rs` | fails | fails |
| A field's name in the served config | `thunderforge-site/src/served_config.rs` | fails | fails |
| The endpoint's origin in the demo's `connect-src` | `thunderforge-site/src/served_config.rs` | fails | fails |
| Caching of the served config | `thunderforge-site/src/served_config.rs` | fails | fails |
| Which values switch telemetry off | `thunderforge-site/src/browser_telemetry.rs` | fails | fails |
| The demo's `Referrer-Policy` | `thunderforge-site/src/restrictions.rs` | fails | fails |
| Hashed files are kept for a year | `thunderforge-site/src/caching.rs` | fails | fails |
| The page is asked for every time | `thunderforge-site/src/caching.rs` | fails | fails |
| A demo route answers with the demo's page | `thunderforge-site/src/demo.rs` | fails | fails |
| Precompressed `.br` files | `thunderforge-site/src/demo.rs` | fails | fails |

Each failure named the request the rule governs.

## The search for a second definition

Searched the tracked source for the project's telemetry host, the config's
field names, `connect-src`, the one-year caching value and the tier names.
Neither server has a second definition. What else came up:

| Where | What it is |
|---|---|
| `apps/landing/nginx.conf.template`, `Dockerfile` (nginx's default endpoint) | nginx's own copy, allowed until the owner accepts the new server |
| `packages/telemetry/src/vite.ts` | Stand-in for Vite's dev server and preview. Never deployed. `vite.test.ts` holds its `connect-src` to the shared table |
| `apps/landing/vite.config.mts` (`serveDemo`) | Caching and types of the demo in Vite's dev server and preview. Never deployed, and not held to the table |
| `packages/telemetry/src/config.ts` | The browser's reader of the served config |
| `apps/demo/vite.config.mts` (`sealedPage`) | The demo page's own, wider policy, which the header narrows: a different rule |
| `apps/web/src/pages/admin/TelemetryPanel.tsx` | The project's address in a sentence, compared with spec 086 by a test. The server says which tier applies |
| `base_maps/routes.rs`, `thunderforge-mapforge/src/server.rs` | Caching of other content |
| `check-serving.mjs`, `check-landing-nginx.sh`, tests | Expected values |

## What the table found

The game server sent `/demo/telemetry.json` without the demo's three
restriction headers, and the homepage server sent it with them. Both now send
them, from `thunderforge-site/src/restrictions.rs`.

The table leaves out what [research R3](../research.md) lets differ: `/demo`
without the slash, the instance id and the default environment.
