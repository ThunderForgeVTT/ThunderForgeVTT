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
 * Spec 126 O1 (FR-007, FR-008): critical hits as the system declares them,
 * a creature's widened range, and the world's critical damage mode chosen in
 * Campaign settings.
 *
 * The server owns the dice, so nothing here can ask for a natural 19. A range
 * widened down to 2 makes every natural roll but a 1 critical, and a
 * Paralyzed target hit up close is always critical: each is asserted on what
 * the server recorded, retried past the odd natural 1.
 */

interface Seen {
  outcome: string;
  /** Spec 126: why it crit, and the damage mode (facet ids). */
  reasons: string[];
  damage: { formula: string } | null;
  offer: { amount: number } | null;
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
        outcome reasons damage { formula } offer { amount }
      }
    }`,
    { input: { attackerTokenId, abilityId, targetTokenId } },
  );
  return makeAttack[0];
}

/** Attacks until one is critical (a natural 1 is the only way it is not). */
async function critical(swing: () => Promise<Seen>): Promise<Seen> {
  for (let tries = 0; tries < 4; tries += 1) {
    const seen = await swing();
    if (seen.outcome === "CRITICAL") return seen;
  }
  throw new Error("four natural 1s in a row");
}

async function writeTraits(table: Table, actorId: string, traits: object) {
  await must(
    table.gm,
    `mutation ($actorId: UUID!, $dataType: String!, $data: JSON!) {
      updateActorSystemData(input: { actorId: $actorId, gameSystemId: "dnd5e", dataType: $dataType, data: $data }) { __typename }
    }`,
    { actorId, dataType: "trait_data", data: traits },
  );
}

test("a widened range crits, and the Game Master chooses how critical damage is rolled", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(10 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: ["Aria"],
    sceneName: "The Champion's Yard",
  });
  const square = await gridSizeOf(table);
  const sheet = (ac: number) => ({
    scores: {
      strength: 10,
      dexterity: 10,
      constitution: 10,
      intelligence: 10,
      wisdom: 10,
      charisma: 10,
      armor_class: ac,
    },
    hitPoints: { current: 200, max: 200 },
  });

  try {
    const fighter = await placeCast(table, {
      label: "Champion",
      at: { x: 0, y: 0 },
      tokenType: "npc",
      sheet: sheet(15),
    });
    const dummy = await placeCast(table, {
      label: "Dummy",
      at: { x: square, y: 0 },
      tokenType: "npc",
      sheet: sheet(10),
    });
    const axe = await grantAbility(table, fighter.actorId, {
      name: "Axe",
      classification: "feat",
      effects: [
        { effectType: "ATTACK_ROLL", formula: "1d20+100" },
        { effectType: "DAMAGE", formula: "2d6+3" },
      ],
    });
    await sitDown(table, table.gm);
    const swing = () => attack(table.gm, fighter.tokenId, axe, dummy.tokenId);

    await test.step("a sheet's widened range makes a hit critical, with the dice rolled twice", async () => {
      await writeTraits(table, fighter.actorId, {
        critical_range: 2,
        critical_range_source: "Improved Critical",
      });
      const seen = await critical(swing);
      const reasons = seen.reasons;
      expect(
        reasons.some(
          (id) =>
            id === "critical:range:2:actor" ||
            id.startsWith("critical:natural:"),
        ),
        reasons.join(", "),
      ).toBe(true);
      expect(seen.reasons).toContain("critical_damage:roll_dice_twice");
      expect(seen.damage!.formula).toBe("4d6 + 3");
    });

    await test.step("the attack log says critical hit", async () => {
      await expect
        .poll(
          async () =>
            (
              await table.gm.getByTestId("attack-log-entry").allTextContents()
            ).join(" | "),
          { timeout: 20_000 },
        )
        .toMatch(/critical hit/);
    });

    await test.step("the Game Master switches Campaign settings to doubling the total", async () => {
      await table.gm.goto(`/world/${table.worldId}/overview`);
      const setting = table.gm.getByTestId("critical-damage-setting");
      await expect(setting).toBeVisible({ timeout: 20_000 });
      await table.gm.getByTestId("critical-damage-double_total").click();
      await expect(
        table.gm.getByTestId("critical-damage-double_total").getByRole("radio"),
      ).toBeChecked();
      const seen = await critical(swing);
      expect(seen.reasons).toContain("critical_damage:double_total");
      expect(seen.damage!.formula).toBe("2d6+3");
    });
  } finally {
    await closeTable(table);
  }
});

test("a system without criticals shows no critical damage setting", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(5 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "genie",
    players: [],
    sceneName: "No Criticals Here",
  });
  try {
    await table.gm.goto(`/world/${table.worldId}/overview`);
    await expect(
      table.gm.getByTestId("auto-apply-npc-damage-toggle"),
    ).toBeVisible({ timeout: 20_000 });
    await expect(table.gm.getByTestId("critical-damage-setting")).toHaveCount(
      0,
    );
  } finally {
    await closeTable(table);
  }
});
