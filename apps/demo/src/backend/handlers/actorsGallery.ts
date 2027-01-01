/**
 * Spec 132: everyone in the demo world, and turning a character into an NPC
 * or back.
 *
 * Which facts a card may carry is the game system's to say: they are read
 * through the pack's own `actor_summary`, as the server reads them.
 */
import system from "../../../../../packs/systems/dnd5e/system.json";
import { DEMO_PLAYER } from "../../seed/world";
import {
  actorRow,
  findActor,
  playerMemberId,
  systemDataOf,
  viewerIsGm,
  visibleActors,
} from "../actors";
import { EVENT, now, record } from "../events";
import { demoState, markChanged, type DemoState, type Row } from "../state";
import { affiliationOf } from "./affiliations";
import { refuse, type Handler } from "./common";

interface Fact {
  label: string;
  sources: { slot: string; field: string; each?: string }[];
}

const SUMMARY = system.actor_summary as Record<
  "level" | "class" | "race" | "type",
  Fact
>;

/** What the first source that says anything says, one text per thing said. */
function textsOf(sheet: Row | null, fact: Fact): string[] {
  for (const { slot, field, each } of fact.sources) {
    const value = (sheet?.[slot] as Row | null | undefined)?.[field];
    const said = (Array.isArray(value) ? value : [value])
      .map((one) => (each ? (one as Row | null)?.[each] : one))
      .filter((one) => typeof one === "string" || typeof one === "number")
      .map((one) => String(one).trim())
      .filter(Boolean);
    if (said.length > 0) return said;
  }
  return [];
}

function card(state: DemoState, actor: Row): Row {
  const sheet = systemDataOf(state, actor.id as string);
  const { myPermissionLevel, myMayChangeImagery } = actorRow(state, actor);
  const level = Number.parseInt(textsOf(sheet, SUMMARY.level)[0] ?? "", 10);
  const played = !actor.isNpc && actor.id === state.claimedActorId;
  const changed = [actor.updatedAt, sheet?.updatedAt].filter(Boolean).sort();
  return {
    actorId: actor.id,
    label: actor.label,
    description: actor.description ?? null,
    isNpc: actor.isNpc,
    isUnique: actor.isUnique,
    visibleToPlayers: viewerIsGm(state) ? actor.visibleToPlayers : null,
    offered: !actor.isNpc && !played && actor.availableForClaim === true,
    player: played
      ? {
          memberId: playerMemberId(state),
          userId: DEMO_PLAYER.id,
          username: DEMO_PLAYER.username,
        }
      : null,
    mayEdit: myPermissionLevel !== "VIEWER",
    mayChangeImagery: myMayChangeImagery,
    changedAt: changed.at(-1),
    level: Number.isNaN(level) ? null : level,
    classes: textsOf(sheet, SUMMARY.class),
    race: textsOf(sheet, SUMMARY.race)[0] ?? null,
    creatureType: textsOf(sheet, SUMMARY.type)[0] ?? null,
    homeTown: affiliationOf(state, actor, "HOME"),
    faction: affiliationOf(state, actor, "FACTION"),
  };
}

export const actorsGalleryQueries: Record<string, Handler> = {
  actorsGallery: () => {
    const state = demoState();
    return {
      fields: Object.entries(SUMMARY).map(([key, { label }]) => ({
        key: key.toUpperCase(),
        label,
      })),
      actors: visibleActors(state).map((actor) => card(state, actor)),
    };
  },
};

export const actorsGalleryMutations: Record<string, Handler> = {
  convertActor: ({ actorId, isNpc }) => {
    const state = demoState();
    const actor = findActor(state, actorId);
    if (!viewerIsGm(state)) {
      refuse("Only the Game Master can turn a character into an NPC or back");
    }
    if (actor.isNpc === isNpc) return actorRow(state, actor);
    if (state.claimedActorId === actor.id) {
      refuse(
        "This character belongs to a player. Free it from its player first, then turn it into an NPC.",
      );
    }
    Object.assign(
      actor,
      isNpc
        ? { isNpc, visibleToPlayers: false, availableForClaim: false }
        : { isNpc, availableForClaim: true },
      { updatedAt: now() },
    );
    markChanged();
    record(EVENT.actorSheet, { action: "changed", actorId: actor.id });
    return actorRow(state, actor);
  },
};
