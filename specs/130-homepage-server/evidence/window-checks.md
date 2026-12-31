# The GitHub window on both servers (T024, T025)

Measured 2026-12-30 with a stand-in GitHub on loopback. How to run it:
[quickstart.md](../quickstart.md).

| Check | nginx image | Our image |
|-------|-------------|-----------|
| `scripts/check-homepage-window.mjs` | 160 rows, 0 failed | 173 rows, 0 failed |

nginx ran this checkout's template with only GitHub's address changed. Where it
answers otherwise, the run names the row of [research R4](../research.md) that
accepts it.

Not checked here: an answer going stale, which takes ten minutes (T019 tests it
with a moved clock), and nginx's App sign-in, whose script names GitHub's
address itself.

## What the check found

nginx passed `POST`, `PUT`, `PATCH` and `DELETE` on `/gh/*` to GitHub with our
token and the visitor's body. The template now answers them with 405. The
running homepage has this fault until an image with the new template is deployed.

## Slices

| Slice | Result |
|-------|--------|
| `pnpm e2e:homepage-server` | passed |
| `pnpm e2e:landing` | passed (154 passed, 82 skipped) |
| `pnpm e2e:telemetry` | passed |

None has a known failure. The demo failures in
[browser-specs.md](./browser-specs.md) are outside these three.
