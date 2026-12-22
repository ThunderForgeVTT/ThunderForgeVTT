import { expect, test } from "./fixtures/test";
import { gridSizeOf } from "../playtest/combat-actors";
import { grantAbility } from "../playtest/combat-attacks";
import {
  addCombatant,
  advanceTurn,
  startCombat,
} from "../playtest/combat-tracker";
import {
  closeTable,
  must,
  openTable,
  placeCast,
  sitDown,
  type Table,
} from "../playtest/table";

/**
 * Spec 126 US2 (T042): a saving throw resolves on the server and its outcome
 * is offered. The Independent Test end to end — Hold Person (Wisdom DC) on a
 * bandit: the save card on both seats, Paralyzed offered and taken, a hit
 * within 5 feet critical, the repeat at the end of the bandit's turn, and the
 * ending offered on a success. Then a player rolling their own save from the
 * prompt, and an effect lasting "until the end of your next turn" ending on
 * its own, said in the play log with no offer (FR-005, O2).
 *
 * Dice never decide a step: a DC no total can reach fails, and a standing
 * bonus no DC can beat succeeds, so every assertion is about the rules.
 */

const SCORES = {
  strength: 10,
  dexterity: 10,
  constitution: 10,
  intelligence: 10,
  wisdom: 10,
  charisma: 10,
};

interface SaveSeen {
  id: string;
  status: string;
  outcome: string | null;
  reasons: string[];
}

interface OfferSeen {
  id: string;
  offerKind: string;
  conditionId: string | null;
  status: string;
}

async function setRules(table: Table, abilityId: string, rules: unknown) {
  await must(
    table.gm,
    `mutation ($abilityId: UUID!, $rules: JSON!) {
      setAbilityRules(abilityId: $abilityId, rules: $rules) { id }
    }`,
    { abilityId, rules },
  );
}

async function callForSave(
  page: import("@playwright/test").Page,
  input: Record<string, unknown>,
): Promise<{
  saves: SaveSeen[];
  offers: OfferSeen[];
  effectId: string | null;
}> {
  const { callForSave } = await must<{
    callForSave: {
      saves: SaveSeen[];
      offers: OfferSeen[];
      effectId: string | null;
    };
  }>(
    page,
    `mutation ($input: CallForSaveInput!) {
      callForSave(input: $input) {
        effectId
        saves { id status outcome reasons }
        offers { id offerKind conditionId status }
      }
    }`,
    { input },
  );
  return callForSave;
}

async function take(table: Table, offerId: string) {
  await must(
    table.gm,
    `mutation ($offerId: UUID!) { resolveOffer(offerId: $offerId, take: true) { id } }`,
    { offerId },
  );
}

async function pending(table: Table): Promise<OfferSeen[]> {
  const { pendingOffers } = await must<{ pendingOffers: OfferSeen[] }>(
    table.gm,
    `query ($worldId: UUID!) {
      pendingOffers(worldId: $worldId) { id offerKind conditionId status }
    }`,
    { worldId: table.worldId },
  );
  return pendingOffers;
}

async function heldOn(table: Table, tokenId: string): Promise<string[]> {
  const { tokens } = await must<{
    tokens: { tokenId: string; conditions: { id: string }[] }[];
  }>(
    table.gm,
    `query ($sceneId: UUID!) { tokens(sceneId: $sceneId) { tokenId conditions { id } } }`,
    { sceneId: table.sceneId },
  );
  return (
    tokens.find((t) => t.tokenId === tokenId)?.conditions.map((c) => c.id) ?? []
  );
}

async function standingBonus(table: Table, actorId: string, amount: number) {
  await must(
    table.gm,
    `mutation ($input: GraphQLUpdateActorSystemDataInput!) {
      updateActorSystemData(input: $input) { id }
    }`,
    {
      input: {
        actorId,
        gameSystemId: "dnd5e",
        dataType: "proficiency_data",
        data: {
          saving_throw_modifiers: [
            { mode: "bonus", ability: "all", amount, condition: "" },
          ],
        },
      },
    },
  );
}

test("a saving throw resolves, is offered, repeats and ends", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(8 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: ["Aria"],
    sceneName: "The Bandit Road",
  });
  const square = await gridSizeOf(table);
  const aria = table.players[0];
  try {
    const hero = await placeCast(table, {
      label: "Aria",
      at: { x: 0, y: 0 },
      seat: aria,
      sheet: {
        scores: { ...SCORES, armor_class: 12 },
        hitPoints: { current: 30, max: 30 },
        traits: { level: 3 },
      },
    });
    const bandit = await placeCast(table, {
      label: "Bandit",
      at: { x: square, y: 0 },
      tokenType: "npc",
      sheet: {
        scores: { ...SCORES, wisdom: 1, armor_class: 12 },
        hitPoints: { current: 30, max: 30 },
        traits: { challenge: "1" },
      },
    });
    const holdPerson = await grantAbility(table, hero.actorId, {
      name: "Hold Person",
      classification: "spell",
      effects: [],
    });
    await setRules(table, holdPerson, {
      save: {
        ability: "wisdom",
        dc: { fixed: 25 },
        onFail: { damage: "none", conditions: ["paralyzed"] },
        onSuccess: { damage: "none" },
      },
      repeat: { at: "end_of_turn", ends: "condition" },
      concentration: true,
      duration: { minutes: 1 },
    });
    const sword = await grantAbility(table, hero.actorId, {
      name: "Sure Sword",
      classification: "feat",
      effects: [
        { effectType: "ATTACK_ROLL", formula: "1d20+100" },
        { effectType: "DAMAGE", formula: "1" },
      ],
    });
    await sitDown(table, table.gm);
    await sitDown(table, aria.page);

    await test.step("Aria casts Hold Person; both seats see the failed save", async () => {
      const cast = await callForSave(aria.page, {
        worldId: table.worldId,
        sceneId: table.sceneId,
        casterTokenId: hero.tokenId,
        abilityId: holdPerson,
        targetTokenIds: [bandit.tokenId],
      });
      expect(cast.saves).toHaveLength(1);
      expect(cast.saves[0].outcome).toBe("FAILURE");
      expect(cast.effectId).not.toBeNull();
      for (const seat of [table.gm, aria.page]) {
        await expect(
          seat.getByTestId("save-entry").filter({ hasText: "Hold Person" }),
        ).toContainText(/failed/i, { timeout: 20_000 });
      }
      const offered = (await pending(table)).filter(
        (o) => o.offerKind === "CONDITION",
      );
      expect(offered.map((o) => o.conditionId)).toEqual(["paralyzed"]);
      await take(table, offered[0].id);
      expect(await heldOn(table, bandit.tokenId)).toEqual(
        expect.arrayContaining(["paralyzed", "incapacitated"]),
      );
    });

    await test.step("A hit within 5 feet of the held bandit is critical", async () => {
      const { makeAttack } = await must<{ makeAttack: { outcome: string }[] }>(
        aria.page,
        `mutation ($input: AttackInput!) { makeAttack(input: $input) { outcome } }`,
        {
          input: {
            attackerTokenId: hero.tokenId,
            abilityId: sword,
            targetTokenId: bandit.tokenId,
          },
        },
      );
      expect(makeAttack[0].outcome).toBe("CRITICAL");
    });

    await test.step("The repeat at the end of the bandit's turn succeeds and offers the ending", async () => {
      // A standing bonus no DC can beat: the repeat succeeds whatever the die.
      await standingBonus(table, bandit.actorId, 100);
      let combat = await startCombat(table);
      combat = await addCombatant(table, combat.id, {
        label: "Bandit",
        tokenId: bandit.tokenId,
        actorId: bandit.actorId,
        initiative: 20,
        isNpc: true,
      });
      combat = await addCombatant(table, combat.id, {
        label: "Aria",
        tokenId: hero.tokenId,
        actorId: hero.actorId,
        initiative: 10,
      });
      const turns: string[] = [];
      // `active` on a combatant is "still in the fight"; whose turn it is
      // is the combat's `activeCombatantId`.
      const activeLabel = () =>
        combat.combatants.find((c) => c.id === combat.activeCombatantId)
          ?.label ?? "none";
      turns.push(activeLabel());
      for (let i = 0; i < 3 && !activeLabel().includes("Bandit"); i++) {
        combat = await advanceTurn(table, combat.id);
        turns.push(activeLabel());
      }
      combat = await advanceTurn(table, combat.id);
      turns.push(activeLabel());
      const ending = (await pending(table)).filter(
        (o) => o.offerKind === "CONDITION_END",
      );
      const { sceneSaves } = await must<{
        sceneSaves: {
          cause: string;
          status: string;
          outcome: string | null;
          total: number | null;
          reasons: string[];
        }[];
      }>(
        table.gm,
        `query ($sceneId: UUID!) {
          sceneSaves(sceneId: $sceneId) { cause status outcome total reasons }
        }`,
        { sceneId: table.sceneId },
      );
      expect(
        ending.map((o) => o.conditionId),
        `turns: ${turns.join(" → ")}; saves so far: ${JSON.stringify(sceneSaves)}`,
      ).toEqual(["paralyzed"]);
      await take(table, ending[0].id);
      expect(await heldOn(table, bandit.tokenId)).not.toContain("paralyzed");
      await must(
        table.gm,
        `mutation ($combatId: UUID!) { endCombat(combatId: $combatId) { id } }`,
        { combatId: combat.id },
      );
    });

    await test.step("With the setting on, Aria rolls her own save from the prompt", async () => {
      await must(
        table.gm,
        `mutation ($worldId: UUID!) {
          updateWorldPlayersRollSaves(worldId: $worldId, enabled: true) { id }
        }`,
        { worldId: table.worldId },
      );
      const cast = await callForSave(table.gm, {
        worldId: table.worldId,
        sceneId: table.sceneId,
        adHoc: {
          ability: "dexterity",
          dc: 40,
          onFail: { damage: "NONE", conditions: ["prone"] },
          onSuccess: { damage: "NONE", conditions: [] },
        },
        targetTokenIds: [hero.tokenId],
      });
      expect(cast.saves[0].status).toBe("AWAITING_ROLL");
      const prompt = aria.page.getByTestId("roll-your-save");
      await expect(prompt).toBeVisible({ timeout: 20_000 });
      await prompt.getByRole("button", { name: /roll/i }).click();
      await expect(prompt).toBeHidden({ timeout: 20_000 });
      const { sceneSaves } = await must<{ sceneSaves: SaveSeen[] }>(
        table.gm,
        `query ($sceneId: UUID!) { sceneSaves(sceneId: $sceneId) { id status outcome reasons } }`,
        { sceneId: table.sceneId },
      );
      const rolled = sceneSaves.find((s) => s.id === cast.saves[0].id);
      expect(rolled?.status).toBe("ROLLED");
      expect(rolled?.outcome).toBe("FAILURE");
    });

    await test.step("An effect lasting until the end of the caster's next turn ends on its own", async () => {
      const roar = await grantAbility(table, bandit.actorId, {
        name: "Bandit's Roar",
        classification: "feat",
        effects: [],
      });
      await setRules(table, roar, {
        save: {
          ability: "wisdom",
          dc: { fixed: 200 },
          onFail: { damage: "none", conditions: ["frightened"] },
          onSuccess: { damage: "none" },
        },
        duration: { until: "end_of_next_turn" },
      });
      let combat = await startCombat(table);
      combat = await addCombatant(table, combat.id, {
        label: "Bandit",
        tokenId: bandit.tokenId,
        actorId: bandit.actorId,
        initiative: 20,
        isNpc: true,
      });
      combat = await addCombatant(table, combat.id, {
        label: "Aria",
        tokenId: hero.tokenId,
        actorId: hero.actorId,
        initiative: 10,
      });
      const whoseTurn = () =>
        combat.combatants.find((c) => c.id === combat.activeCombatantId)
          ?.label ?? "none";
      for (let i = 0; i < 3 && !whoseTurn().includes("Bandit"); i++) {
        combat = await advanceTurn(table, combat.id);
      }
      await must(
        table.gm,
        `mutation ($worldId: UUID!) {
          updateWorldPlayersRollSaves(worldId: $worldId, enabled: false) { id }
        }`,
        { worldId: table.worldId },
      );
      const cast = await callForSave(table.gm, {
        worldId: table.worldId,
        sceneId: table.sceneId,
        casterTokenId: bandit.tokenId,
        abilityId: roar,
        targetTokenIds: [hero.tokenId],
      });
      await take(table, cast.offers[0].id);
      expect(await heldOn(table, hero.tokenId)).toContain("frightened");
      // Bandit's turn ends, Aria's turn, then the bandit's next turn ends.
      combat = await advanceTurn(table, combat.id);
      combat = await advanceTurn(table, combat.id);
      combat = await advanceTurn(table, combat.id);
      expect(await heldOn(table, hero.tokenId)).not.toContain("frightened");
      expect(
        (await pending(table)).filter((o) => o.offerKind === "EFFECT_END"),
      ).toEqual([]);
      for (const seat of [table.gm, aria.page]) {
        await expect(
          seat
            .getByTestId("effect-ended-entry")
            .filter({ hasText: "Bandit's Roar" }),
        ).toContainText("ended (its duration ran out)", { timeout: 20_000 });
      }
    });
  } finally {
    await closeTable(table);
  }
});
