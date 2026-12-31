/**
 * The app's own reads, asked of the demo word for word. The app's queries
 * grow a field at a time, and a field the demo leaves out fails the whole
 * answer (or raises "Not part of the demo" over the page), so these go
 * through the functions the pages call rather than a copy of their queries.
 */
import { readFileSync } from "node:fs";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/api/graphqlClient", async () => {
  const { must } = await import("../testing/world");
  return { postGraphQL: must };
});

import { freshWorld, viewAs } from "../testing/world";
import { initSync } from "@thunderforge/combat";
import { getWorldAbilities } from "@/api/abilities";
import { getActorAbilities } from "@/api/actorAbilities";
import {
  getAttack,
  getPendingOffers,
  getSceneAttacks,
  getTrackerAbilities,
  makeAttack,
  resolveOffer,
} from "@/api/attacks";
import { listBaseMaps } from "@/api/baseMaps";
import { addCombatant, getActiveCombat, startCombat } from "@/api/combat";
import { fetchImageProvenance } from "@/api/imageProvenance";
import { getLoreEntryRevisions, updateLoreEntry } from "@/api/lore";
import { fetchWorldRoll, fetchWorldRolls, rollDice } from "@/api/roll";
import { getWorldRulesCoverage } from "@/api/rules";
import { getSceneEffects, getSceneSaves } from "@/api/saves";
import { listStagedContent } from "@/api/stagedContent";
import { refused } from "../notInDemo";
import { demoState, type Row } from "../state";
import { loadDiceForTest } from "./dice";

const DIST = new URL("../../../../../dist/", import.meta.url);
const AMBUSH = "d0000000-0000-4000-0003-000000000001";
const NOT_GENERATED = {
  generated: false,
  generatedPictureId: null,
  generation: null,
};

beforeAll(() => {
  initSync({ module: readFileSync(new URL("combat/combat_bg.wasm", DIST)) });
  loadDiceForTest(readFileSync(new URL("dice/dice_bg.wasm", DIST)));
});

beforeEach(async () => {
  await freshWorld("gm");
});

describe("what the app asks, the demo answers", () => {
  it("reads a roll back whole, made in the app", async () => {
    const worldId = demoState().world.id;
    await rollDice(worldId, "1d20");
    const id = String(demoState().rolls?.at(-1)?.id);
    expect(await fetchWorldRoll(worldId, id)).toMatchObject({
      id,
      source: "APP",
    });
    expect(await fetchWorldRolls(worldId)).toHaveLength(1);
  });

  it("reads a fight, with nothing changing anyone's speed", async () => {
    const state = demoState();
    const worldId = state.world.id;
    const combat = await startCombat(
      worldId,
      state.scenes[0].sceneId as string,
    );
    await addCombatant({
      combatId: combat.id,
      actorId: state.actors[0].id as string,
      label: "Anyone",
    });
    const seats = (await getActiveCombat(worldId))?.combatants ?? [];
    expect(seats).toHaveLength(1);
    expect(seats[0].budget?.movementReasons).toEqual([]);
  });

  it("tells a scene's saves and effects, of which there are none", async () => {
    const sceneId = demoState().scenes[0].sceneId as string;
    viewAs("player");
    expect(await getSceneSaves(sceneId)).toEqual([]);
    expect(await getSceneEffects(sceneId)).toEqual([]);
    expect(refused).toEqual([]);
    await expect(getSceneSaves(crypto.randomUUID())).rejects.toThrow(
      "Scene not found",
    );
  });

  it("reads an attack and its offered damage back whole", async () => {
    const state = demoState();
    const named = (name: string) =>
      state.tokens.find(
        (t) =>
          t.sceneId === AMBUSH &&
          ((t.metadata as Row | null)?.label ?? t.name) === name,
      );
    const goblin = named("Goblin 1");
    const brannoc = named("Brannoc Stoneward");
    const sceneId = brannoc?.sceneId as string;
    const [sword] = await getActorAbilities(brannoc?.actorId as string);
    expect(sword.attackEffects).toEqual([]);
    // Twenty swings: a hit is certain enough, and a hit is what offers.
    let offered = false;
    for (let i = 0; i < 20 && !offered; i += 1) {
      const [made] = await makeAttack({
        attackerTokenId: brannoc?.tokenId as string,
        abilityId: sword.abilityId,
        targetTokenId: goblin?.tokenId as string,
      });
      expect(await getAttack(made.id)).toEqual(made);
      offered = made.outcome === "HIT";
    }
    expect((await getSceneAttacks(sceneId)).length).toBeGreaterThan(0);
    const [offer] = await getPendingOffers(state.world.id);
    expect(offer).toMatchObject({ offerKind: "DAMAGE", parts: [] });
    expect((await resolveOffer(offer.id, true)).status).toBe("TAKEN");
  });

  it("reads the world's abilities whole", async () => {
    const worldId = demoState().world.id;
    const abilities = await getWorldAbilities(worldId);
    expect(abilities.length).toBeGreaterThan(0);
    expect(await getTrackerAbilities(worldId)).toHaveLength(abilities.length);
  });

  it("has no map to start a new scene from", async () => {
    expect(await listBaseMaps()).toEqual({ maps: [], defaultId: null });
    expect(refused).toEqual([]);
  });

  it("says none of a creature's pictures were generated", async () => {
    const actorId = demoState().actors[0].id as string;
    expect(await fetchImageProvenance({ kind: "actor", actorId })).toEqual({
      token: NOT_GENERATED,
      portrait: NOT_GENERATED,
    });
  });

  it("keeps a creature hidden from players out of their reach", async () => {
    const hidden = demoState().actors.find(
      (a) => a.isNpc && a.visibleToPlayers !== true,
    );
    viewAs("player");
    await expect(
      fetchImageProvenance({ kind: "actor", actorId: hidden?.id as string }),
    ).rejects.toThrow("Actor not found");
  });

  it("answers for the world's and a lore entry's pictures: none", async () => {
    const state = demoState();
    expect(
      await fetchImageProvenance({ kind: "world", worldId: state.world.id }),
    ).toEqual({});
    expect(
      await fetchImageProvenance({
        kind: "lore",
        loreEntryId: state.lore[0].id as string,
      }),
    ).toEqual({});
    expect(refused).toEqual([]);
  });

  it("counts how much of the world's rules run, for the Game Master alone", async () => {
    const worldId = demoState().world.id;
    const { kinds, missing } = await getWorldRulesCoverage(worldId);
    expect(kinds.map((k) => k.kind)).toEqual(["monster_ability", "condition"]);
    for (const k of kinds) {
      expect(k.total).toBeGreaterThan(0);
      expect(k.runs + k.partly + k.ruling).toBe(k.total);
    }
    // Conditions differ: some run whole, some in part, some not at all.
    const { runs, partly, ruling } = kinds[1];
    expect(Math.min(runs, partly, ruling)).toBeGreaterThan(0);
    expect(missing).toEqual([]);

    expect(await listStagedContent(worldId)).toEqual([]);
    expect(refused).toEqual([]);

    viewAs("player");
    await expect(getWorldRulesCoverage(worldId)).rejects.toThrow(
      "Only a Game Master sees the rules coverage",
    );
  });

  it("answers a lore entry's history", async () => {
    const entry = demoState().lore[0];
    await updateLoreEntry({
      loreEntryId: entry.id as string,
      content: "Rewritten.",
      expectedCurrentRevisionId: (entry.currentRevisionId ?? null) as
        string | null,
    });
    const [latest] = await getLoreEntryRevisions(entry.id as string);
    expect(latest).toMatchObject({
      contentMarkdown: "Rewritten.",
      viaAssistant: false,
    });
    expect(refused).toEqual([]);
  });
});
