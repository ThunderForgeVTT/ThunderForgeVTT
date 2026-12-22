import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures/test";
import {
  closeTable,
  must,
  openTable,
  placeCast,
  placeToken,
  type Table,
} from "../playtest/table";

/**
 * Spec 126 US3 (T076): offered damage is adjusted per typed part by a
 * creature's traits, with reasons, and a condition it is immune to is never
 * offered. The Independent Test, with SRD 5.2.1 creatures from the bestiary:
 *
 *  - a Fire Elemental (immune to Fire and to Poisoned): Fire Bolt is offered
 *    0, "immune to fire";
 *  - a Skeleton (vulnerable to Bludgeoning, immune to Poison and Poisoned):
 *    a mace's bludgeoning is doubled and shown; a poison save never offers
 *    Poisoned, and the save card says why.
 *
 * The SRD 5.2.1 Troll is not vulnerable to fire (its Regeneration only
 * stops), so the Skeleton stands in for the spec's troll.
 *
 * The creatures are made through the bestiary dialog, so their traits come
 * from the shipped stat blocks, not from this test. Every attack always hits
 * and every damage is a constant, so dice never decide a step.
 */

interface PartSeen {
  damageType: string | null;
  rolled: number;
  applied: number;
  reasons: string[];
}

interface OfferSeen {
  id: string;
  offerKind: string;
  amount: number;
  rolledAmount: number | null;
  conditionId: string | null;
  parts: PartSeen[];
  target: { tokenId: string | null };
}

async function fromBestiary(
  table: Table,
  creature: string,
  name: string,
): Promise<string> {
  const page = table.gm;
  await page.goto(`/world/${table.worldId}/compendium?tab=npcs`);
  await page.getByTestId("bestiary").click();
  const dialog = page.getByTestId("bestiary-dialog");
  await expect(dialog).toBeVisible({ timeout: 15_000 });
  await dialog
    .getByTestId("bestiary-creature")
    .selectOption({ label: creature });
  await dialog.getByTestId("bestiary-name").fill(name);
  await dialog.getByTestId("bestiary-create").click();
  await expect(dialog).toBeHidden({ timeout: 45_000 });
  const { worldActors } = await must<{
    worldActors: { id: string; label: string }[];
  }>(
    page,
    `query ($worldId: UUID!) { worldActors(worldId: $worldId) { id label } }`,
    { worldId: table.worldId },
  );
  const made = worldActors.find((actor) => actor.label === name);
  if (!made) throw new Error(`the bestiary made no ${name}`);
  return made.id;
}

/** An ability that always hits, with one typed constant damage. */
async function typedAttack(
  table: Table,
  actorId: string,
  name: string,
  damage: string,
  damageType: string,
): Promise<string> {
  const { createAbility } = await must<{ createAbility: { id: string } }>(
    table.gm,
    `mutation ($input: CreateAbilityInput!) { createAbility(input: $input) { id } }`,
    {
      input: {
        worldId: table.worldId,
        name,
        description: "",
        classification: "spell",
        grade: 0,
        gmOnly: false,
      },
    },
  );
  const effects: [string, string][] = [
    ["ATTACK_ROLL", "1d20+100"],
    ["DAMAGE", damage],
  ];
  for (const [index, [effectType, formula]] of effects.entries()) {
    const { addAbilityEffect } = await must<{
      addAbilityEffect: { id: string };
    }>(
      table.gm,
      `mutation ($abilityId: UUID!, $effect: AbilityEffectInput!) {
        addAbilityEffect(abilityId: $abilityId, effect: $effect) { id }
      }`,
      {
        abilityId: createAbility.id,
        effect: {
          effectType,
          formula,
          target: "one creature",
          triggerKind: "ON_USE",
          sortOrder: index,
        },
      },
    );
    if (effectType === "DAMAGE") {
      await must(
        table.gm,
        `mutation SetAbilityEffectDamageType($effectId: UUID!, $damageType: String) {
          setAbilityEffectDamageType(effectId: $effectId, damageType: $damageType)
        }`,
        { effectId: addAbilityEffect.id, damageType },
      );
    }
  }
  await must(
    table.gm,
    `mutation ($input: AttachAbilityToActorInput!) {
      attachAbilityToActor(input: $input) { id }
    }`,
    { input: { actorId, abilityId: createAbility.id } },
  );
  return createAbility.id;
}

async function attack(
  page: Page,
  attackerTokenId: string,
  abilityId: string,
  targetTokenId: string,
) {
  await must(
    page,
    `mutation ($input: AttackInput!) { makeAttack(input: $input) { id } }`,
    { input: { attackerTokenId, abilityId, targetTokenId } },
  );
}

async function pendingFor(table: Table, tokenId: string): Promise<OfferSeen[]> {
  const { pendingOffers } = await must<{ pendingOffers: OfferSeen[] }>(
    table.gm,
    `query ($worldId: UUID!) {
      pendingOffers(worldId: $worldId) {
        id offerKind amount rolledAmount conditionId
        parts { damageType rolled applied reasons }
        target { tokenId }
      }
    }`,
    { worldId: table.worldId },
  );
  return pendingOffers.filter((offer) => offer.target.tokenId === tokenId);
}

test("damage is adjusted by an SRD creature's traits, with reasons", async ({
  browser,
  page,
}, testInfo) => {
  test.setTimeout(240_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: [],
    sceneName: "The Crypt",
  });
  try {
    const mage = await placeCast(table, {
      label: "Mage",
      at: { x: 0, y: 0 },
      tokenType: "npc",
      sheet: {
        scores: {
          strength: 10,
          dexterity: 10,
          constitution: 10,
          intelligence: 16,
          wisdom: 10,
          charisma: 10,
          armor_class: 12,
        },
        hitPoints: { current: 30, max: 30 },
        traits: { challenge: "2" },
      },
    });
    const fireBolt = await typedAttack(
      table,
      mage.actorId,
      "Fire Bolt",
      "6",
      "fire",
    );
    const mace = await typedAttack(
      table,
      mage.actorId,
      "Mace",
      "5",
      "bludgeoning",
    );

    const elemental = await fromBestiary(table, "Fire Elemental", "Ember");
    const skeleton = await fromBestiary(table, "Skeleton", "Rattles");
    const ember = await placeToken(table, elemental, {
      at: { x: 50, y: 0 },
      tokenType: "npc",
      label: "Ember",
    });
    const rattles = await placeToken(table, skeleton, {
      at: { x: 0, y: 50 },
      tokenType: "npc",
      label: "Rattles",
    });
    await table.gm.goto(`/world/${table.worldId}/play`);

    await test.step("Fire Bolt on a fire elemental is offered 0, immune to fire", async () => {
      await attack(table.gm, mage.tokenId, fireBolt, ember.tokenId);
      const [offer] = await pendingFor(table, ember.tokenId);
      expect(offer.amount).toBe(0);
      expect(offer.rolledAmount).toBe(6);
      expect(offer.parts[0].reasons).toEqual(["immune:fire"]);
      await expect(table.gm.getByTestId("offer-prompt")).toContainText(
        "immune to fire",
        { timeout: 15_000 },
      );
    });

    await test.step("a mace on a skeleton is doubled, and says so", async () => {
      await attack(table.gm, mage.tokenId, mace, rattles.tokenId);
      const [offer] = await pendingFor(table, rattles.tokenId);
      expect(offer.amount).toBe(10);
      expect(offer.parts[0].reasons).toEqual(["vulnerable:bludgeoning"]);
      await expect(table.gm.getByTestId("offer-prompt")).toContainText(
        "vulnerable to bludgeoning: 5 → 10",
        { timeout: 15_000 },
      );
    });

    await test.step("a poison save never offers Poisoned to a skeleton", async () => {
      const venom = await typedAttack(
        table,
        mage.actorId,
        "Venom",
        "1",
        "poison",
      );
      await must(
        table.gm,
        `mutation ($abilityId: UUID!, $rules: JSON!) {
          setAbilityRules(abilityId: $abilityId, rules: $rules) { id }
        }`,
        {
          abilityId: venom,
          rules: {
            save: {
              ability: "constitution",
              dc: { fixed: 100 },
              onFail: { damage: "none", conditions: ["poisoned"] },
              onSuccess: { damage: "none" },
            },
          },
        },
      );
      const { callForSave } = await must<{
        callForSave: {
          saves: { reasons: string[] }[];
          offers: { conditionId: string | null }[];
        };
      }>(
        table.gm,
        `mutation ($input: CallForSaveInput!) {
          callForSave(input: $input) {
            saves { reasons }
            offers { conditionId }
          }
        }`,
        {
          input: {
            worldId: table.worldId,
            sceneId: table.sceneId,
            casterTokenId: mage.tokenId,
            abilityId: venom,
            targetTokenIds: [rattles.tokenId],
          },
        },
      );
      expect(callForSave.saves[0].reasons).toContain(
        "immune_condition:poisoned",
      );
      expect(callForSave.offers.map((o) => o.conditionId)).not.toContain(
        "poisoned",
      );
      await expect(table.gm.getByTestId("save-entry").first()).toContainText(
        "not offered: immune to poisoned",
        { timeout: 15_000 },
      );
    });
  } finally {
    await closeTable(table);
  }
});
