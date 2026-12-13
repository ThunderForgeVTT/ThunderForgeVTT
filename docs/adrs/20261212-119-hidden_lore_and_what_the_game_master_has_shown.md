# ADR-119: Hidden Lore and What the Game Master Has Shown

**Date:** 2026-12-12
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 105 (research R4, US4), spec 012 (lore wiki), owner decision 2026-09-15 (NPC visibility)

---

## Problem Statement

A player's view of a world is about their character: the people they have met and what they
know. Today every member reads every lore entry, so a Game Master cannot keep a draft or a
secret in the world's lore. An NPC is either visible to everyone or hidden from all players,
so it cannot be shown to the party in one action or to one character as a secret (the
owner's answer to spec 105's first clarification).

## Decision

1. **A lore entry may be hidden** (`world_lore_entries.hidden`, default false). Every
   existing entry stays visible, so nothing a player reads today disappears.
2. **One table records what was shown.** `world_reveals` holds a target (an actor or a lore
   entry) and a recipient: `to_actor_id` NULL for the whole party, including characters
   claimed later, or one character for a secret. Withdrawing a reveal deletes its row.
3. **One function per kind decides.** `lore_visibility` decides for lore: an entry is visible
   if it is not hidden, or it was shown to the party, or it was shown to a character the
   viewer holds, or the viewer has an explicit grant on it. `npc_visibility` adds reveals to
   its existing rule. Every list, single read, search, backlink, link render and image route
   asks these functions.
4. **Hidden answers like missing.** A read of a hidden entry gets the same "not found" as
   one that does not exist.

## Alternatives

- **A permission level below Viewer.** Rejected for the reason `npc_visibility` gives:
  Viewer, the ladder's floor, is every member's default, so the ladder cannot say "hidden".
- **Two features (a party switch, plus per-character grants).** Rejected: a nullable
  recipient covers both, and "what my character knows" is then a single query.

## Consequences

- An NPC's `visible_to_players` keeps its meaning. A party reveal also shows the NPC, and
  lists it under "people I've met".
- Tests: `lore_visibility_tests.rs` checks that a list and an address agree for every case.
