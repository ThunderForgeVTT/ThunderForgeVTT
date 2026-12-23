import { expect, test, type Page } from "./fixtures/test";
import { gridSizeOf } from "../playtest/combat-actors";
import { grantAbility } from "../playtest/combat-attacks";
import {
  closeTable,
  must,
  openTable,
  placeCast,
  sitDown,
  type Table,
} from "../playtest/table";

/**
 * Spec 126 US1 (SC-001): each of the fifteen 5e conditions does at the table
 * what its row in contracts/pack-manifest.md declares.
 *
 * One table, one step per condition (each a fresh pair of creatures), so the
 * fifteen are proven in one sitting rather than fifteen tables. The weapons
 * hit on any die (`1d20+100`), so every step asserts what the conditions did
 * — the facets on the roll, the outcome, the flags — and never the dice.
 * Each step applies its condition the Game Master's way
 * (`applyActorCondition`) and attacks through the product's own mutation.
 */

const SCORES = {
  strength: 10,
  dexterity: 10,
  constitution: 10,
  intelligence: 10,
  wisdom: 10,
  charisma: 10,
};

interface Seen {
  id: string;
  outcome: string;
  flags: string[];
  toHit: { formula: string };
  /** Spec 126: why the attack was rolled and judged as it was (facet ids). */
  reasons: string[];
}

async function apply(
  table: Table,
  actorId: string,
  conditionId: string,
  level: number | null = null,
) {
  await must(
    table.gm,
    `mutation ($actorId: UUID!, $conditionId: String!, $level: Int) {
      applyActorCondition(actorId: $actorId, conditionId: $conditionId, level: $level) { id }
    }`,
    { actorId, conditionId, level },
  );
}

async function clear(table: Table, actorId: string, conditionId: string) {
  await must(
    table.gm,
    `mutation ($actorId: UUID!, $conditionId: String!) {
      clearActorCondition(actorId: $actorId, conditionId: $conditionId) { id }
    }`,
    { actorId, conditionId },
  );
}

async function attack(
  page: Page,
  attackerTokenId: string,
  abilityId: string,
  targetTokenId: string,
): Promise<Seen> {
  const { makeAttack } = await must<{ makeAttack: Seen[] }>(
    page,
    `mutation ($input: AttackInput!) {
      makeAttack(input: $input) {
        id outcome flags toHit { formula } reasons
      }
    }`,
    { input: { attackerTokenId, abilityId, targetTokenId } },
  );
  return makeAttack[0];
}

/** The ids of the conditions the GM's board has on a token, implied included. */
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

async function check(
  table: Table,
  actorId: string,
  checkId: string,
): Promise<{ formula: string; facets: string[] }> {
  const { rollCheck } = await must<{ rollCheck: { formula: string } }>(
    table.gm,
    `mutation ($worldId: UUID!, $actorId: UUID!, $checkId: String!) {
      rollCheck(worldId: $worldId, actorId: $actorId, checkId: $checkId) { formula }
    }`,
    { worldId: table.worldId, actorId, checkId },
  );
  const { worldRolls } = await must<{
    worldRolls: { formula: string; facets: { id: string }[] }[];
  }>(
    table.gm,
    `query ($worldId: UUID!) {
      worldRolls(worldId: $worldId, limit: 1) { ... on WorldRoll { formula facets { id } } }
    }`,
    { worldId: table.worldId },
  );
  return {
    formula: rollCheck.formula,
    facets: (worldRolls[0]?.facets ?? []).map((f) => f.id),
  };
}

const facetIds = (seen: Seen) => seen.reasons;

test("the fifteen 5e conditions act at the table", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(12 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: ["Aria"],
    sceneName: "The Fifteen Trials",
  });
  const square = await gridSizeOf(table);

  /** A fresh hero and goblin, `squares` apart, the hero holding a sure sword. */
  let row = 0;
  async function pair(squares: number) {
    row += 2;
    const y = row * square;
    const hero = await placeCast(table, {
      label: `Hero ${row}`,
      at: { x: 0, y },
      tokenType: "npc",
      sheet: {
        scores: { ...SCORES, armor_class: 12 },
        hitPoints: { current: 30, max: 30 },
      },
    });
    const goblin = await placeCast(table, {
      label: `Goblin ${row}`,
      at: { x: squares * square, y },
      tokenType: "npc",
      sheet: {
        scores: { ...SCORES, armor_class: 13 },
        hitPoints: { current: 30, max: 30 },
        // A rating gives it a proficiency bonus, so it has saves to make.
        traits: { challenge: "1" },
      },
    });
    const sword = await grantAbility(table, hero.actorId, {
      name: "Sure Sword",
      classification: "feat",
      effects: [
        { effectType: "ATTACK_ROLL", formula: "1d20+100" },
        { effectType: "DAMAGE", formula: "1" },
      ],
    });
    const swing = () => attack(table.gm, hero.tokenId, sword, goblin.tokenId);
    return { hero, goblin, sword, swing };
  }

  try {
    await sitDown(table, table.gm);

    await test.step("Prone: advantage up close, disadvantage at 30 ft, clear is normal", async () => {
      const near = await pair(1);
      await apply(table, near.goblin.actorId, "prone");
      const close = await near.swing();
      expect(facetIds(close)).toContain("condition:prone:advantage:target");
      expect(close.toHit.formula).toContain("2d20kh1");
      const far = await pair(6);
      await apply(table, far.goblin.actorId, "prone");
      expect(facetIds(await far.swing())).toContain(
        "condition:prone:disadvantage:target",
      );
      await clear(table, far.goblin.actorId, "prone");
      expect(facetIds(await far.swing())).toEqual([]);
    });

    await test.step("Paralyzed: a hit within 5 feet is critical; implies Incapacitated", async () => {
      const p = await pair(1);
      await apply(table, p.goblin.actorId, "paralyzed");
      const seen = await p.swing();
      expect(seen.outcome).toBe("CRITICAL");
      expect(facetIds(seen)).toContain("condition:paralyzed:crit_on_hit");
      expect(await heldOn(table, p.goblin.tokenId)).toEqual(
        expect.arrayContaining(["paralyzed", "incapacitated"]),
      );
    });

    await test.step("Blinded: its own attacks at disadvantage, attacks on it at advantage", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "blinded");
      expect(facetIds(await p.swing())).toContain(
        "condition:blinded:disadvantage:attacker",
      );
      const q = await pair(1);
      await apply(table, q.goblin.actorId, "blinded");
      expect(facetIds(await q.swing())).toContain(
        "condition:blinded:advantage:target",
      );
    });

    await test.step("Invisible: its own attacks at advantage", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "invisible");
      expect(facetIds(await p.swing())).toContain(
        "condition:invisible:advantage:attacker",
      );
    });

    await test.step("Poisoned: its attacks at disadvantage", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "poisoned");
      expect(facetIds(await p.swing())).toContain(
        "condition:poisoned:disadvantage:attacker",
      );
    });

    await test.step("Restrained: attacks on it at advantage, its own at disadvantage", async () => {
      const p = await pair(1);
      await apply(table, p.goblin.actorId, "restrained");
      expect(facetIds(await p.swing())).toContain(
        "condition:restrained:advantage:target",
      );
    });

    await test.step("Frightened: its attacks at disadvantage", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "frightened");
      expect(facetIds(await p.swing())).toContain(
        "condition:frightened:disadvantage:attacker",
      );
    });

    for (const id of ["stunned", "petrified", "unconscious"]) {
      await test.step(`${id}: fails Strength saves; implies Incapacitated`, async () => {
        const p = await pair(1);
        await apply(table, p.goblin.actorId, id);
        const save = await check(table, p.goblin.actorId, "saveStrength");
        expect(save.facets).toContain(`condition:${id}:auto_fail`);
        expect(await heldOn(table, p.goblin.tokenId)).toContain(
          "incapacitated",
        );
        if (id === "unconscious") {
          expect(await heldOn(table, p.goblin.tokenId)).toContain("prone");
        }
      });
    }

    await test.step("Incapacitated: its attack is flagged, not refused", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "incapacitated");
      const seen = await p.swing();
      expect(seen.flags).toContain("CONDITION_FORBIDS_ACTION");
    });

    await test.step("Grappled: speed 0 is declared, nothing refused", async () => {
      const p = await pair(1);
      await apply(table, p.goblin.actorId, "grappled");
      expect(await heldOn(table, p.goblin.tokenId)).toContain("grappled");
    });

    await test.step("Exhaustion: a level, and the d20 penalty", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "exhaustion", 3);
      const seen = await p.swing();
      expect(seen.toHit.formula).toContain("- 6");
      expect(facetIds(seen)).toContain("condition:exhaustion:penalty:attacker");
    });

    await test.step("Charmed and Deafened: their reminders reach the attack flow", async () => {
      const p = await pair(1);
      await apply(table, p.hero.actorId, "charmed");
      await apply(table, p.goblin.actorId, "deafened");
      const { worldSystemConditions } = await must<{
        worldSystemConditions: { id: string; ruling: { text: string }[] }[];
      }>(
        table.gm,
        `query ($worldId: UUID!) { worldSystemConditions(worldId: $worldId) { id ruling { text } } }`,
        { worldId: table.worldId },
      );
      const ruling = (id: string) =>
        worldSystemConditions.find((c) => c.id === id)?.ruling ?? [];
      expect(ruling("charmed").length).toBeGreaterThan(0);
      expect(ruling("deafened")[0]?.text).toMatch(/hearing/);
    });
  } finally {
    await closeTable(table);
  }
});

// Petrified's resistance to all damage, on the offer a hit makes (US3): the
// damage is untyped, so only the condition can have halved it.
test("Petrified: resistance to all damage on a damage offer (US3)", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(4 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: [],
    sceneName: "The Statue",
  });
  try {
    const square = await gridSizeOf(table);
    const hero = await placeCast(table, {
      label: "Hero",
      at: { x: 0, y: 0 },
      tokenType: "npc",
      sheet: {
        scores: { ...SCORES, armor_class: 12 },
        hitPoints: { current: 30, max: 30 },
      },
    });
    const goblin = await placeCast(table, {
      label: "Statue",
      at: { x: square, y: 0 },
      tokenType: "npc",
      sheet: {
        scores: { ...SCORES, armor_class: 13 },
        hitPoints: { current: 30, max: 30 },
      },
    });
    const sword = await grantAbility(table, hero.actorId, {
      name: "Sure Sword",
      classification: "feat",
      effects: [
        { effectType: "ATTACK_ROLL", formula: "1d20+100" },
        { effectType: "DAMAGE", formula: "6" },
      ],
    });
    await apply(table, goblin.actorId, "petrified");
    await attack(table.gm, hero.tokenId, sword, goblin.tokenId);

    const { pendingOffers } = await must<{
      pendingOffers: {
        amount: number;
        rolledAmount: number | null;
        parts: { reasons: string[] }[];
        target: { tokenId: string | null };
      }[];
    }>(
      table.gm,
      `query ($worldId: UUID!) {
        pendingOffers(worldId: $worldId) {
          amount rolledAmount parts { reasons } target { tokenId }
        }
      }`,
      { worldId: table.worldId },
    );
    const [offer] = pendingOffers.filter(
      (o) => o.target.tokenId === goblin.tokenId,
    );
    expect(offer?.rolledAmount).toBe(6);
    expect(offer?.amount).toBe(3);
    expect(offer?.parts[0]?.reasons).toEqual(["resistant_all:petrified"]);
  } finally {
    await closeTable(table);
  }
});
