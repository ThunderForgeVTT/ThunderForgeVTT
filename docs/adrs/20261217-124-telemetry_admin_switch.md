# ADR-124: Telemetry Gets an Admin Switch That Only Turns It Off

**Date:** 2026-12-17
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 115 (research R7), spec 086, ADR-114, constitution 1.8.0 (Principle VII)

---

## Problem Statement

Spec 086 gave an operator two switches for telemetry, both in the environment: the OTLP endpoint
redirects it and `TELEMETRY=false` turns it off. ADR-114 fixed both at start: the served
`/telemetry.json` and the exporters are built once, and a change needs a restart. An operator who
can reach the admin settings but not the deployment had no way to say no without a redeploy. The
owner decided on 2026-12-17 (spec 115) that telemetry is a feature card in the admin area with a
switch of its own.

## Decision

1. **A declared setting, `telemetry.enabled`.** A boolean, default `true`, in its own group
   `Telemetry`, with the environment variable `THUNDERFORGE_TELEMETRY_SWITCH` like every other
   declaration. It is not `TELEMETRY`: if it were, `TELEMETRY=true` would lock the switch on, and
   only off is the environment's to lock.
2. **`TELEMETRY=false` stays authoritative.** With it set nothing is installed, as before, and
   the card reads off, offers no switch, and names the variable.
3. **A gate, not a reinstall.** The exporters are installed at start as before and each is
   wrapped so that a batch is dropped while a process-wide gate is closed. The gate follows the
   setting: read at start, set at once after an administrator writes the setting, and re-read
   every 60 seconds so other replicas follow.
4. **The browser follows on its next page load.** `/telemetry.json` (and the demo's) is chosen
   per request: `{"enabled":false}` while the gate is closed, so the next page load fetches no
   telemetry code. A page already open keeps what it loaded until it is reloaded.
5. **Every disclosure names it.** The startup line, the README, `docs/guides/telemetry.md`, the
   admin telemetry card and the landing's What we measure name three switches, not two.

## Consequences

- ADR-114's "a change needs a restart" now holds only for the endpoint and for turning telemetry
  on from the environment. Turning it off takes effect without one.
- Spans and metrics recorded while the gate is closed are dropped, not buffered: switching it back
  on does not send what happened while it was off.
- Tests and e2e stacks still run with `TELEMETRY=false`, so no test reports anywhere.
