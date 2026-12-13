/**
 * The cast, as the demo backend answers for it: actor rows, their 5e sheet
 * data, and a roll.
 *
 * ADR-044 makes the server the only party that produces a roll. In the demo
 * the in-page backend is that party, so the dice are thrown here and never in
 * a component; the sheet asks and is told, as it would be of a server.
 */
import { revealsOf, shownToPlayer } from "./reveals";
import { GraphQLError } from "graphql";
import system from "../../../../packs/systems/dnd5e/system.json";
import {
  calculateAbilityModifier,
  calculateProficiencyBonus,
  calculateProficiencyBonusForChallenge,
} from "../../../../packs/systems/dnd5e/web/src/derived-data";
import { DND5E_SKILLS } from "../../../../packs/systems/dnd5e/web/src/sheet-regions";
import { DEMO_PLAYER, DEMO_USER } from "../seed/world";
import { now } from "./events";
import { loreLinkingToActor } from "./handlers/lore";
import { resolveAndRecord } from "./handlers/dice";
import { shapeD20, type Advantage } from "./handlers/facets";
import { demoState, markChanged, type DemoState, type Row } from "./state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

/** The member the page is rendering for. */
export function viewerUser(state: DemoState) {
  return state.viewer === "player" ? DEMO_PLAYER : DEMO_USER;
}

export function viewerIsGm(state: DemoState): boolean {
  return state.viewer !== "player";
}

/**
 * What the viewer may know exists. A player never receives a hidden NPC at
 * all (owner decision 2026-09-15), nor its tokens.
 */
export function actorVisible(state: DemoState, actor: Row): boolean {
  return (
    viewerIsGm(state) ||
    !actor.isNpc ||
    actor.visibleToPlayers === true ||
    shownToPlayer(state, "ACTOR", actor.id as string)
  );
}

export function visibleActors(state: DemoState): Row[] {
  return state.actors.filter((actor) => actorVisible(state, actor));
}

/**
 * A token as this viewer is sent it (`GraphQLToken::for_viewer`). The board
 * sends every token, a hidden NPC's included: hiding the creature hides its
 * name, not the figure standing in the room. A player may read the name only
 * when the token's own switch allows it **and** players may see the creature
 * (`player_may_read_token_name`); otherwise it goes out with no name, neither
 * as `name` nor as the `metadata.label` it was written in.
 */
export function tokenForViewer(state: DemoState, token: Row): Row {
  if (viewerIsGm(state)) return token;
  const actor = token.actorId
    ? state.actors.find((a) => a.id === token.actorId)
    : undefined;
  const seen = !actor || !actor.isNpc || actor.visibleToPlayers === true;
  if (token.nameVisibleToPlayers === true && seen) return token;
  const metadata =
    token.metadata && typeof token.metadata === "object"
      ? { ...(token.metadata as Row) }
      : token.metadata;
  if (metadata && typeof metadata === "object") delete (metadata as Row).label;
  return { ...token, name: null, nameVisibleToPlayers: false, metadata };
}

/** The actor's explicit ownership-block grants, kept on the actor. */
export function actorGrants(actor: Row): Row[] {
  if (!Array.isArray(actor.permissions)) actor.permissions = [];
  return actor.permissions as Row[];
}

function permissionOf(state: DemoState, actor: Row): string {
  if (viewerIsGm(state)) return "OWNER";
  const grant = actorGrants(actor).find((g) => g.userId === DEMO_PLAYER.id);
  if (grant) return grant.level as string;
  return actor.ownedBy === DEMO_PLAYER.id ? "OWNER" : "VIEWER";
}

/**
 * Spec 084 `may_act`: the GM, or an Editor or Owner of the actor, may still
 * act for it.
 */
export function mayActFor(state: DemoState, actor: Row): boolean {
  return permissionOf(state, actor) !== "VIEWER";
}

/** An actor row with the viewer-dependent fields filled in. */
export function actorRow(state: DemoState, actor: Row): Row {
  const mine = permissionOf(state, actor);
  return {
    ...actor,
    permissions: undefined,
    loreLinkedFrom: () => loreLinkingToActor(state, actor.id as string),
    myPermissionLevel: mine,
    myMayChangeImagery: mine !== "VIEWER",
    shownTo: () =>
      viewerIsGm(state) ? revealsOf(state, "ACTOR", actor.id as string) : [],
    claimedBy:
      actor.id === state.claimedActorId
        ? {
            id: playerMemberId(state),
            worldId: state.world.id,
            userId: DEMO_PLAYER.id,
            username: DEMO_PLAYER.username,
          }
        : null,
  };
}

/** The seeded player's membership id, as `members` in handlers numbers it. */
export function playerMemberId(state: DemoState): string {
  return `${state.world.id.slice(0, -1)}2`;
}

/** `GraphQLActorClaim` for the hero the player is playing, if any. */
export function claimRow(state: DemoState): Row | null {
  const actor = state.actors.find((a) => a.id === state.claimedActorId);
  if (!actor) return null;
  return {
    actorId: actor.id,
    worldMemberId: playerMemberId(state),
    claimedByUserId: DEMO_PLAYER.id,
    claimedAt: state.world.createdAt,
    actor: actorRow(state, actor),
  };
}

/** The player takes up a hero; a claim only ever moves between the two. */
export function claim(state: DemoState, actorId: string): Row {
  const actor = findActor(state, actorId);
  if (actor.isNpc || actor.availableForClaim !== true) {
    throw new GraphQLError("That character cannot be claimed");
  }
  state.claimedActorId = actorId;
  markChanged();
  return claimRow(state) as Row;
}

export function findActor(state: DemoState, actorId: string): Row {
  const actor = state.actors.find((a) => a.id === actorId);
  if (!actor || !actorVisible(state, actor)) {
    throw new GraphQLError("Actor not found");
  }
  return actor;
}

export function systemDataOf(state: DemoState, actorId: string): Row | null {
  return state.systemData.find((row) => row.actorId === actorId) ?? null;
}

const SLOT_KEYS: Record<string, string> = {
  ability_data: "abilityData",
  resource_data: "resourceData",
  proficiency_data: "proficiencyData",
  trait_data: "traitData",
  spell_data: "spellData",
};

/** `updateActorSystemData`: the whole slot, replaced, as the server does. */
export function updateSystemData(input: Args): Row {
  const state = demoState();
  findActor(state, input.actorId);
  const key = SLOT_KEYS[input.dataType];
  if (!key) throw new GraphQLError(`Unknown data type ${input.dataType}`);
  let row = systemDataOf(state, input.actorId);
  if (!row) {
    row = {
      id: crypto.randomUUID(),
      actorId: input.actorId,
      gameSystemId: input.gameSystemId,
      abilityData: null,
      resourceData: null,
      proficiencyData: null,
      traitData: null,
      spellData: null,
      createdAt: now(),
      updatedAt: now(),
    };
    state.systemData.push(row);
  }
  row[key] = input.data;
  row.updatedAt = now();
  markChanged();
  return row;
}

interface Check {
  id: string;
  label: string;
  group: string;
}

export const CHECKS: Check[] = (system.checks as Check[]).map(
  ({ id, label, group }) => ({ id, label, group }),
);

export const CONDITIONS: Row[] = (
  system.conditions as Array<{
    id: string;
    label: string;
    description: string;
    marker: { glyph: string; color: string };
  }>
).map((c) => ({
  id: c.id,
  label: c.label,
  description: c.description,
  glyph: c.marker.glyph,
  color: c.marker.color,
}));

function number(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function list(value: unknown): string[] {
  return Array.isArray(value) ? value.map(String) : [];
}

/**
 * The modifier a check adds, from the sheet's stored data by the pack's own
 * arithmetic: ability modifier, plus proficiency where the sheet says so.
 */
export function modifierFor(data: Row | null, checkId: string): number {
  const abilities = (data?.abilityData ?? {}) as Row;
  const proficiency = (data?.proficiencyData ?? {}) as Row;
  const traits = (data?.traitData ?? {}) as Row;
  const level = traits.level;
  const bonus =
    typeof level === "number"
      ? calculateProficiencyBonus(level)
      : (calculateProficiencyBonusForChallenge(
          String(traits.challenge ?? "0"),
        ) ?? 2);
  const mod = (ability: string) =>
    calculateAbilityModifier(number(abilities[ability], 10));

  const skill = DND5E_SKILLS.find((s) => s.id === checkId);
  if (skill) {
    const trained = list(proficiency.skill_proficiencies).includes(skill.id);
    const expert = list(proficiency.skill_expertise).includes(skill.id);
    return mod(skill.ability) + (expert ? 2 * bonus : trained ? bonus : 0);
  }
  if (checkId in abilities) return mod(checkId);
  const save = /^save([A-Z][a-z]+)$/.exec(checkId);
  if (save) {
    const ability = save[1].toLowerCase();
    const trained = list(proficiency.saving_throw_proficiencies).includes(
      ability,
    );
    return mod(ability) + (trained ? bonus : 0);
  }
  return 0;
}

/**
 * One d20 and the modifier, resolved and recorded by the same dice as
 * `rollDice` — as the server's `rollCheck` hands its formula to
 * `roll_dice_impl`.
 */
export function rollCheck(args: Args): Promise<Row> {
  const state = demoState();
  findActor(state, args.actorId);
  const check = CHECKS.find((c) => c.id === args.checkId);
  if (!check) {
    throw new GraphQLError(`Unknown check ${args.checkId}`);
  }
  const modifier = modifierFor(systemDataOf(state, args.actorId), args.checkId);
  // Spec 084: shaped for advantage after the bindings, as `roll_check_impl`
  // calls `shape_roll`.
  const shaped = shapeD20(
    "1d20 + MODIFIER",
    (args.advantage as Advantage | undefined) ?? "NORMAL",
    systemDataOf(state, args.actorId)?.traitData,
  );
  // The pack's formula, its placeholder filled in by the dice: the record
  // keeps the binding, as the server's does (spec 083).
  return resolveAndRecord(shaped.formula, { MODIFIER: modifier }, null, {
    label: check.label,
    meta: {
      actorId: args.actorId as string,
      rollKind: "check",
      checkId: check.id,
      facets: shaped.facets,
    },
  });
}
