/**
 * World-level settings the demo keeps, by the server's rules.
 *
 * Session notes (spec 017 FR-012, FR-013): the Game Master's alone to write,
 * an empty string is a real save, and no world event is recorded for them.
 * They are kept on the world in this browser, like everything else here.
 */
import { DEFAULT_ASSISTANT_CAPABILITIES } from "./assistants";
import { GraphQLError } from "graphql";
import { viewerIsGm } from "../actors";
import type { DemoState } from "../state";
import { renderLore } from "../lore";
import { demoState, markChanged } from "../state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Handler = (args: Args) => unknown;
type Row = Record<string, unknown>;

/**
 * The world as this viewer is sent it. Spec 105 (FR-018): the recap is
 * rendered for the reader, and the Game Master's own notes are theirs.
 */
export function worldView(state: DemoState): Row {
  const gm = viewerIsGm(state);
  const recap = state.world.playersRecap as string | null | undefined;
  const playersRecapHtml = () => (recap ? renderLore(state, recap, gm) : null);
  const assistantCapabilities = DEFAULT_ASSISTANT_CAPABILITIES;
  if (gm) return { ...state.world, playersRecapHtml, assistantCapabilities };
  return {
    ...state.world,
    assistantCapabilities,
    sessionNotes: null,
    playersRecapHtml,
    description:
      "A table of your own, seen as one of its players. What you build here stays in this browser.",
  };
}

export const worldMutations: Record<string, Handler> = {
  updateWorldSessionNotes: ({ input }) => {
    const state = demoState();
    if (!viewerIsGm(state)) {
      throw new GraphQLError(
        "Only the DM (Owner or GM) may update session notes",
      );
    }
    const world = state.world;
    world.sessionNotes = String(input.notes ?? "");
    markChanged();
    return world;
  },
  // Spec 105 (FR-018): the recap for players; an empty one clears it.
  updateWorldPlayersRecap: ({ recap }) => {
    const state = demoState();
    if (!viewerIsGm(state)) {
      throw new GraphQLError("Only the Game Master writes the players' recap");
    }
    const text = String(recap ?? "");
    const world = state.world;
    world.playersRecap = text.trim() ? text : null;
    world.playersRecapUpdatedAt = text.trim() ? new Date().toISOString() : null;
    markChanged();
    return worldView(state);
  },
};
