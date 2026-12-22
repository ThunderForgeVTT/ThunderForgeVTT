# ADR-126: Rules as Declared Effects, with a Derived Status

**Date:** 2026-12-21
**Status:** Accepted (owner, 2026-12-21, with spec 126 and its decisions O1–O4)
**Participants:** ThunderForgeVTT Team
**Related:** spec 126 (rules that act; research R1, R2, R3, R12), spec 046 (a fight that
resolves), [ADR-029](./20260504-029-runtime_module_loading_and_security.md) (no pack code),
[ADR-051](./20260826-051-no_ai_game_master.md) (never an AI Game Master),
[ADR-060](./20260902-060-one_system_contract_with_declared_values.md) (one system contract),
[ADR-062](./20260902-062-packs_extend_the_engine_with_data_not_code.md) (packs extend the engine
with data), [ADR-074](./20260907-074-system-declared-checks.md) (system-declared checks),
[ADR-096](./20260912-096-content_patterns_as_a_manifest_extension_point.md) (content patterns)

---

## Problem Statement

Conditions are labels. A Prone goblin is drawn with a marker and nothing in the rules engine reads
it; no attack is a critical hit; a spell that calls for a saving throw does nothing until the Game
Master improvises; resistances are stored on 5e sheets and read by nobody. Nobody can say how much
of a world's content the product actually runs.

The rules of conditions, saves and damage traits differ by system. Writing them in Rust per system
breaks ADR-060 (one contract naming no system's concepts); letting a pack ship code breaks ADR-029.

## Decision

1. **Effects are declared data, run by one bundled crate.** A system's manifest declares what each
   condition does in a closed, generic vocabulary (`effects`: roll modifiers on the roll kinds and
   check groups the same manifest declares, restrictions, speed, implied conditions, damage traits,
   and `ruling` texts for whatever the engine does not resolve; `levels` for levelled conditions).
   The `combat` block declares what a critical hit is (`critical`), how advantage combines
   (`advantage`), how saves are rolled (`saves`) and how damage traits adjust damage
   (`damageTraits`). Abilities and items carry a typed `rules` block (a save, its outcomes,
   repeats, concentration, duration, a widened critical range). The shapes and the pure functions
   that apply them live in `crates/thunderforge-rules` (native and wasm), which the server's
   attack, save and check paths call. Every reference is checked against the manifest at install
   (no silently ignored effect); every new object is `deny_unknown_fields`.
2. **The server is the only roller and every outcome on a creature is an offer.** Conditions shape
   the server's rolls and are recorded as facets (`condition:<id>:<effect>`), so every roll says
   which condition changed it. What a condition forbids is flagged, never refused. Outcomes on a
   creature are offers to its controller (spec 046); a duration that runs out ends on its own and
   is announced, because the rule's own clock is not an adjudication (O2).
3. **Status is derived, never stored.** Every rules entry's status (runs, runs partly, needs a
   ruling) is a pure function of its data: "runs" is earned only when every part of the rule text
   is expressed in data the engine resolves and nothing was guessed. Anything unexpressed or
   guessed is "runs partly" or "needs a ruling"; a confident wrong answer is the worst outcome. A
   Game Master may mark an entry "needs a ruling"; nothing raises a status but data.
4. **Running the table stays with people.** Rolls, saves, offers and their resolution are
   app-only (ADR-051; Constitution VIII 1.10.0); assistants read statuses and coverage and edit
   entries' data. World setup switches (critical damage mode, players roll their own saves) are
   app-only too.

## Consequences

- A second system can declare its conditions and saves without engine changes (FR-042); systems
  that declare none behave exactly as before.
- The engine never learns a system's words: the 5e data is in the 5e pack.
- Coverage is measured, not claimed: the same status function feeds the coverage view, the import
  review and the test-suite gate over the shipped SRD content.
- The vocabulary is closed; a rule it cannot express is a `ruling` text until the vocabulary grows,
  which is an engine change reviewed like any other.

## Alternatives Considered

- **5e-shaped fields** (`attacksAgainstHaveAdvantage: bool`): fails ADR-060 and FR-042.
- **An expression language in the pack**: executable in all but name; ADR-029 forbids pack code.
- **Effects in the 5e server crate**: that crate is code, so no other system could declare its
  conditions as data.
- **A stored status column**: drifts from the data after a manifest change; the importer would
  grade itself.
