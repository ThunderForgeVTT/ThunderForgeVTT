# ADR-120: System-Declared Rewards, Applied Where They Are Recorded

**Date:** 2026-12-13
**Status:** Accepted
**Participants:** ThunderForgeVTT Team
**Related:** spec 106 (research R6–R8, US4; clarifications Q3, Q4), spec 046 (`combat` block), spec 020 (no shared currency)

---

## Problem Statement

A Game Master who settles an objective gives something for it: gold, a ring, experience, a
favour. Before spec 106 the gold was typed into a sheet and the ring added to an
inventory by hand. Nothing recorded why or from where, and nothing could take it back.
Currencies and advancement differ by ruleset. 5e has five coins and experience points,
Blades in the Dark has coin, and Roll for Shoes has XP. Shared code may not name any of
them (contract M5, `check-system-registry.mjs`).

## Decision

1. **A system declares what can be granted as a number.** A manifest's optional `rewards`
   block lists `currency` and `advancement` units. Each unit has an id, a label, a short
   form, and where the number lives: `slot` (a `data_types` blob, spelled as in `combat`)
   and a dotted `path`. Install-time validation refuses a path that is not a declared
   number, an id used twice and a blank label. A system without the block is offered items,
   boons and written rewards; no currency is invented for it.
2. **No stat modifiers (Q4 A).** A reward is an item, a declared unit, a boon (name and text)
   or written text. Anything mechanical is an item or ability that carries the effect.
3. **One transaction applies and records (Q3 A).** `grantReward` checks the granter runs the
   world and play is not paused. It checks the recipients are its characters and the item or
   unit exists. It adds items to inventories, recording an `inventory_movements` row with
   reason `reward`, and adds amounts at the declared path. The sheet row is locked
   `FOR UPDATE` and the result is held to the system's own sheet validation, so a declared
   maximum holds. It writes the grant, a receipt per character, the log step and the world
   events in the same transaction. Any failure rolls it all back.
4. **Shared amounts split by floor**, with the remainder one each to the first characters
   listed, which is the order the Game Master chose. The dialog shows the split before it
   is confirmed.
5. **A planned reward is granted once.** A partial unique index allows one standing grant
   per planned reward. A second grant is refused, naming who received the first.
   Revoking frees it.
6. **Revocation takes back what is still there.** It never goes below zero, and records
   `taken_back` and `shortfall` on each receipt. The log step and the response name what
   could not be taken back, for example an item given away since or gold spent. Boons and
   written rewards apply to nothing and take nothing back.

## Consequences

- A pack gains currency or experience rewards by declaring a block; no server code changes.
- Every coin and item a reward moved can be traced to its grant and its objective (US6).
- A unit removed from a manifest leaves past grants readable by their stored label.
  Revoking such a grant is refused, because the server no longer knows where the number
  lives.
