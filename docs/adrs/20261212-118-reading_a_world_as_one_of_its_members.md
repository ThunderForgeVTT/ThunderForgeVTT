# ADR-118: Reading a World as One of Its Members

**Date:** 2026-12-12
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 105 (a world you can find your way around, research R6), ADR-013

---

## Problem Statement

Spec 105 splits a world into a Game Master's view and a player's view. The player's view is
narrower: it leaves out hidden lore, hidden NPCs and the Game Master's notes. A Game Master
needs to see what a given player sees (FR-017), both to check what they have shown and to
trust the split. A page that hides things in the browser would show exactly what the
Game Master expects, whether or not the server really withholds it, so the check would
prove nothing.

## Decision

1. **The server answers the read as the member.** A GraphQL request may carry
   `X-Tf-View-As: <userId>`. `auth::viewer::viewer_for(ctx, world_id)` returns a `Viewer`
   for that member when the caller runs that world and the user belongs to it. In every
   other case it returns the caller. Resolvers pass the viewer's id and admin flag to the
   same `*_impl` functions they always call, so the visibility rules are not copied.
2. **A player gains nothing by sending it.** For a caller who does not run the world, the
   header is ignored.
3. **Nothing changes under the header.** The `ViewAsGuard` schema extension refuses every
   mutation in a request that carries it, whoever sent it. A change made while seeing
   someone else's view was not meant as the caller's own.
4. **Scope.** The pages spec 105 builds or changes read through `viewer_for`. The board does
   not; the client's banner says so.

## Alternatives

- **Filter in the browser.** Rejected: it cannot show that the server withholds anything,
  and FR-027 puts every visibility decision on the server.
- **An argument on each query.** Rejected: a page reads many queries, and one that forgot the
  argument would show the Game Master's view under a banner saying otherwise.
- **Impersonation (a session as the player).** Rejected: it would let a Game Master act as a
  player, which is far more than looking.

## Consequences

- Every new read in spec 105 resolves its viewer through `viewer_for`. Existing reads that do
  not are unchanged, and show the caller's own view.
- `viewer_tests.rs` covers who may view as whom, and the refusal of mutations.
