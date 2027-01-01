# ADR-130: Homepage Server — Axum and Tower Instead of nginx

**Date:** 2026-12-29
**Status:** Accepted (owner, 2026-12-29)
**Participants:** ThunderForgeVTT Team
**Related:** spec 130 (homepage server; research R1–R15, contracts/), ADR-128
(server resilience), spec 086 (full telemetry), spec 090 (the landing's dice)

---

## Problem Statement

thunderforge.dev is served by nginx: the homepage, the browser demo, and a
cached read-only window onto the repository's GitHub stars. What it does has
outgrown a configuration file. A 276-line template decides telemetry tiers
with patterns that repeat a rule in our Rust code. The demo's serving rules
also exist twice, and have already drifted apart. A shell script signs GitHub
App tokens that can write to the repository, and no test covers it.

The homepage also cannot use anything the game is made of. What a visitor
tries there can only imitate ThunderForge.

## Decision

1. **Axum and Tower replace nginx for thunderforge.dev.** It is the stack the
   game server uses, and the long-term choice.

2. **It is a separate app**, `apps/landing-server`, with no database and no
   dependency on the game server crate. Either can fail without the other.

3. **Shared rules live in a crate both use.** `crates/thunderforge-site` holds
   the demo's serving rules and the served telemetry config. The tier rule
   stays in `thunderforge-telemetry-policy`.

4. **The homepage may use the game's own crates.** Pure rules crates, dice
   first, can be added as their own routes, so what visitors try can be the
   real thing. That is a reason for this decision; each such feature gets its
   own spec.

5. **Built pages stay files beside the server**, never built into it.

6. **The GitHub window and token renewal become tested Rust.** Only fixed
   requests reach GitHub, and the token never leaves the server otherwise.
   Signing uses `thunderforge-repo-host` until the shared `mbr-github-app`
   can limit a token to one repository.

7. **Metrics are read from a private port, not pushed.** This departs from our
   OpenTelemetry default: the site's network policy lets it reach only GitHub,
   and that is worth more than one way of collecting.

8. **The change is a replacement, not a redesign.** One set of checks runs on
   both images, monitoring reads both before the switch, and nginx is removed
   only once the owner accepts the new image in production.

### Rejected

- **Staying on nginx.** No work now, but the rules stay written twice, the
  signing stays untested, and nothing can be shared with the game.
- **Caddy.** A simpler configuration and automatic HTTPS, which the gateway
  already handles. It is a third stack, needs a plugin or a second process for
  the GitHub cache and tokens, and shares no code.
- **Serving the homepage from the game server.** The homepage would go down
  with it.

## Consequences

- A telemetry tier rule or a demo serving rule is changed in one place.
- Caching, stale answers, compression settings and the access log are now ours
  to test and patch. nginx did this well, and its security fixes came with a
  base image update; ours come with dependency updates.
- Speed is not a gain. The new server must only be no slower.
- A game server that offers the demo now also sends its precompressed files
  and two security headers there, as the homepage already did.
- Dashboards and alerts change names. Until nginx is removed they read both.
- Until then, two images are built and checked.
- *2027-01-01: the new server went live, the owner accepted it, and nginx was
  removed. There is one image, and the dashboards and alerts read only it.*
