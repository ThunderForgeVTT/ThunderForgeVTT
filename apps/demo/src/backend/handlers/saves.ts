/**
 * Spec 126's saving throws and lasting effects. The demo's fight asks for no
 * saves and leaves no effects behind, so a scene has none of either; the
 * board reads both as it opens.
 */
import { demoState } from "../state";
import { sceneOf, type Handler } from "./common";

const none: Handler = ({ sceneId }) => {
  sceneOf(demoState(), sceneId);
  return [];
};

export const saveQueries: Record<string, Handler> = {
  sceneSaves: none,
  sceneEffects: none,
};
