/**
 * Spec 105 US4: the Game Master shows an NPC or lore entry to the party or
 * to one character, and takes it back; a character's player reads what it
 * was shown. By the server's rules (`graphql/reveals.rs`).
 */
import { GraphQLError } from "graphql";
import { actorRow, viewerIsGm } from "../actors";
import { loreView } from "./lore";
import { objectives } from "./objectives";
import { reveals, revealsOf, type RevealKind } from "../reveals";
import { demoState, markChanged } from "../state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Handler = (args: Args) => unknown;

const ONLY_GM = "Only the Game Master decides what players have been shown";

export const revealQueries: Record<string, Handler> = {
  actorKnowledge: ({ actorId }) => {
    const state = demoState();
    const actor = state.actors.find((a) => a.id === actorId);
    if (!actor || (!viewerIsGm(state) && actorId !== state.claimedActorId)) {
      throw new GraphQLError("Character not found");
    }
    const mine = reveals(state).filter(
      (r) => r.toActorId === null || r.toActorId === actorId,
    );
    const party = new Set(
      mine.filter((r) => r.toActorId === null).map((r) => r.targetId),
    );
    const ids = (kind: RevealKind) =>
      new Set(mine.filter((r) => r.targetKind === kind).map((r) => r.targetId));
    const met = ids("ACTOR");
    const knows = ids("LORE_ENTRY");
    return {
      met: state.actors
        .filter((a) => met.has(a.id))
        .sort((a, b) => String(a.label).localeCompare(String(b.label)))
        .map((a) => actorRow(state, a)),
      knows: state.lore
        .filter((e) => knows.has(e.id))
        .sort((a, b) => String(a.title).localeCompare(String(b.title)))
        .map((e) => loreView(state, e)),
      secretIds: [...new Set(mine.map((r) => r.targetId as string))].filter(
        (id) => !party.has(id),
      ),
    };
  },
};

export const revealMutations: Record<string, Handler> = {
  reveal: ({ target, targetId, toActorIds }) => {
    const state = demoState();
    if (!viewerIsGm(state)) throw new GraphQLError(ONLY_GM);
    const kind = target as RevealKind;
    if (kind === "ACTOR") {
      const actor = state.actors.find((a) => a.id === targetId);
      if (!actor) throw new GraphQLError("That is not in this world");
      if (!actor.isNpc) {
        throw new GraphQLError("Only a non-player character can be shown");
      }
    } else if (kind === "OBJECTIVE") {
      if (!objectives(state).some((o) => o.id === targetId)) {
        throw new GraphQLError("That is not in this world");
      }
    } else if (kind === "OBJECTIVE_TASK") {
      const known = objectives(state).some((o) =>
        (o.tasks as { id: string }[]).some((t) => t.id === targetId),
      );
      if (!known) throw new GraphQLError("That is not in this world");
    } else if (!state.lore.some((e) => e.id === targetId)) {
      throw new GraphQLError("That is not in this world");
    }
    const to: (string | null)[] =
      toActorIds && toActorIds.length > 0
        ? [...new Set<string>(toActorIds)]
        : [null];
    for (const id of to) {
      if (id !== null && !state.actors.some((a) => a.id === id && !a.isNpc)) {
        throw new GraphQLError("Show it to characters of this world's players");
      }
    }
    const list = reveals(state);
    for (const toActorId of to) {
      const known = list.some(
        (r) =>
          r.targetKind === kind &&
          r.targetId === targetId &&
          r.toActorId === toActorId,
      );
      if (!known) {
        list.push({
          id: crypto.randomUUID(),
          targetKind: kind,
          targetId,
          toActorId,
          createdAt: new Date().toISOString(),
        });
      }
    }
    markChanged();
    return revealsOf(state, kind, targetId);
  },
  withdrawReveal: ({ revealId }) => {
    const state = demoState();
    const list = reveals(state);
    const at = list.findIndex((r) => r.id === revealId);
    if (at < 0) return false;
    if (!viewerIsGm(state)) throw new GraphQLError(ONLY_GM);
    list.splice(at, 1);
    markChanged();
    return true;
  },
};
