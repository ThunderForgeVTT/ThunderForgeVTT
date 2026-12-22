# ADR-127: Shared Generators — a Connection May Serve a World

**Date:** 2026-12-22
**Status:** Accepted (owner, 2026-12-22; OD1 settled 2026-12-21)
**Participants:** ThunderForgeVTT Team
**Related:** spec 125 (shared connections) FR-002, FR-020, FR-050; spec 112 FR-005 (pictures are
made on the asker's own generator); spec 124 FR-001 (a connection is its owner's alone); ADR-123
(image-generation local worker); `specs/125-shared-connections/research.md` D1, D5, OD1

---

## Problem Statement

Until now a person's connection served that person and no one else. Spec 112 FR-005 made a
picture only on the asker's own local AI suite, and spec 124 FR-001 made every account connection
answer its owner alone, on every path. A table where one person has a graphics card could not
give the other players pictures without lending a credential.

Spec 125 lets a person share a connection with a world they belong to, under their own rules
(run at once or wait for approval, a daily cap per member, what members may ask for, the
sharer's own pictures first), and lets the world's Game Master stop any share or switch sharing
off for the world.

## Decision

1. **Ownership changes in one place: the claim (research D1).** A generator takes its owner's own
   jobs, and the jobs asked through a *live* share of *that* connection, in the world it is shared
   with, once approved if approval is needed. Every other path — reading a job, its candidate, its
   link, cancelling, accepting, discarding — stays requester-only, exactly as spec 124 tests it.
   The sharer reaches others' requests only through sharer-scoped lists that carry no picture and
   no description, except a request awaiting their decision.
2. **Ending is done by the database (research D5).** Every way a share ends — the sharer stops
   it, the Game Master stops it or switches sharing off, the key is revoked, the account is
   disabled or deleted, the sharer leaves or is removed — goes through one plpgsql function,
   `end_connection_share`, which also ends the share's queued jobs. Revocation and membership
   changes reach it by trigger, so a call site cannot forget.
3. **Shareability is declared per kind.** A connection kind opts in by a declaration in the
   server's registry and in the web's `CONNECTION_KINDS`; nothing else is kind-specific. Only the
   local AI suite opts in today.
4. **The sharer's machine receives the description (OD1).** ThunderForge never shows the sharer a
   member's description except while it waits for their approval, but the shared generator draws
   from it on the sharer's own computer. The asker is told so in the Generate dialog before
   asking.

## Consequences

- Spec 112 FR-005 and spec 124 FR-001 carry a note pointing here and to spec 125 FR-002: this is
  the only exception to either.
- Every new refusal on a sharing path is recorded in the connection-refusal audit, and the
  sharing rows are listed in spec 124's connection-paths contract.
- A running picture is not interrupted by a share ending; only queued ones end. (A revoked key
  still loses its running job under spec 124's revocation rule.)
- Fairness among members is by turns within the sharer's queue; the sharer's own pictures go
  first when the share says so.
- Generate stays offered to a member while any share with the world is listed, whatever its state
  (owner, 2026-12-22); the dialog says why a listed generator cannot be used now ("Limit reached,
  resets at …", "Paused by {sharer}"), and admission still refuses the request.
