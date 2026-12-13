/**
 * Spec 105 US4, as the server keeps it: what the Game Master has shown
 * players. A reveal shows one NPC or lore entry to the party
 * (`toActorId` null) or to one character. Kept in this browser.
 */
import type { DemoState, Row } from "./state";

export type RevealKind =
  | "ACTOR"
  | "LORE_ENTRY"
  | "OBJECTIVE"
  | "OBJECTIVE_TASK";

export function reveals(state: DemoState): Row[] {
  return (state.reveals ??= []);
}

/** Whether the seeded player was shown it: to the party, or to their hero. */
export function shownToPlayer(
  state: DemoState,
  kind: RevealKind,
  targetId: string,
): boolean {
  return reveals(state).some(
    (r) =>
      r.targetKind === kind &&
      r.targetId === targetId &&
      (r.toActorId === null || r.toActorId === state.claimedActorId),
  );
}

/** A reveal as `GraphQLReveal` sends it. */
export function revealRow(state: DemoState, reveal: Row): Row {
  const actor = reveal.toActorId
    ? state.actors.find((a) => a.id === reveal.toActorId)
    : undefined;
  return { ...reveal, toActorLabel: actor ? actor.label : null };
}

/** Every reveal of one target, the party's first. */
export function revealsOf(
  state: DemoState,
  kind: RevealKind,
  targetId: string,
): Row[] {
  return reveals(state)
    .filter((r) => r.targetKind === kind && r.targetId === targetId)
    .sort((a, b) => Number(a.toActorId !== null) - Number(b.toActorId !== null))
    .map((r) => revealRow(state, r));
}
