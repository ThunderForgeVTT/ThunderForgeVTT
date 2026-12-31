# ADR-132: Converting an Actor Is One Locked Step

**Date:** 2026-12-31
**Status:** Accepted (owner's decisions in spec 132, 2026-12-31)
**Participants:** ThunderForgeVTT Team
**Related:** spec 132 (Actors gallery; research R2, R3), spec 107 (hidden NPCs)

---

## Problem Statement

A Game Master can turn a player character into an NPC and back. Three facts
move with the kind: whether players see the actor, whether they may pick it,
and whether a player may hold it at all. Until now the kind was a plain field
on the edit form, changed by anyone with edit access, and nothing stopped a
player from picking a character while it was becoming an NPC.

The gallery also has to show level, class, race and type. Those live in each
game system's own sheet, and shared code may not name a system's fields.

## Decision

1. **Kind, visibility and offer change together**, in one transaction, by one
   server function. The edit form, the gallery and assistants all use it. Only
   those who run the world may.

2. **The actor's row is locked first**, here and in every path that picks,
   assigns or offers a character. Whoever comes second sees what the first
   one did, and is told why it can't go on.

3. **A character a player holds can't be converted.** Freeing it is a separate
   act, so nobody loses their character as a side effect.

4. **To an NPC hides; to a player character offers.** The owner chose both.

5. **A game system declares its actor summary** (level, class, race, type) in
   its manifest, with its own labels. A fact that isn't declared has no
   filter.

### Rejected

- **A trigger or constraint across the actor and claim tables.** It would
  refuse without being able to say why.
- **Freeing the player automatically.** One tap would take a character away.
- **Storing level and class beside the actor.** Two copies of one fact drift.

## Consequences

- A new path that claims a character must lock the actor's row first.
- Editors who are not Game Masters can no longer change the kind.
- A new game system gets filters by adding `actor_summary`.
