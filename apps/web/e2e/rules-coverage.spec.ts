import { expect, test } from "./fixtures/test";
import { grantAbility } from "../playtest/combat-attacks";
import { closeTable, must, openTable, placeCast } from "../playtest/table";

/**
 * Spec 126 US4 (T059): every rules entry says how much of it runs.
 *
 * The Independent Test: the coverage page counts each kind; Web shows
 * "runs partly", its unexpressed part (difficult terrain) and its text; a
 * Game Master marks an entry and the page counts it apart (FR-032). The
 * page's answer is timed and annotated (SC-005). The SRD-seeded timing and
 * the import review's statuses (FR-035) wait on the generated SRD content
 * (T066-T069) and are proven by `book-import-review` once it ships.
 *
 * Web's sentences: System Reference Document 5.2.1, p. 177, by Wizards of
 * the Coast LLC, CC-BY-4.0 (https://creativecommons.org/licenses/by/4.0/).
 */

const WEB_TEXT =
  "You conjure a mass of sticky webbing at a point within range. The webs are Difficult Terrain, and the area within them is Lightly Obscured.";

test("the coverage page counts each kind, and a mark is counted apart", async ({
  page,
  browser,
}, testInfo) => {
  test.setTimeout(5 * 60_000);
  const table = await openTable({
    browser,
    gm: page,
    testInfo,
    system: "dnd5e",
    players: [],
    sceneName: "The Library",
  });
  try {
    const wizard = await placeCast(table, {
      label: "Wizard",
      at: { x: 0, y: 0 },
      tokenType: "npc",
      sheet: {
        scores: {
          strength: 10,
          dexterity: 10,
          constitution: 10,
          intelligence: 14,
          wisdom: 10,
          charisma: 10,
          armor_class: 12,
        },
        hitPoints: { current: 20, max: 20 },
        traits: { challenge: "1" },
      },
    });
    const web = await grantAbility(table, wizard.actorId, {
      name: "Web",
      classification: "spell",
      description: WEB_TEXT,
      effects: [],
    });
    await must(
      table.gm,
      `mutation ($abilityId: UUID!, $rules: JSON!) {
        setAbilityRules(abilityId: $abilityId, rules: $rules) { id }
      }`,
      {
        abilityId: web,
        rules: {
          save: {
            ability: "dexterity",
            dc: { from: "caster" },
            onFail: { damage: "none", conditions: ["restrained"] },
            onSuccess: { damage: "none" },
          },
          concentration: true,
          parts: [
            {
              text: "You conjure a mass of sticky webbing at a point within range.",
              expressedBy: "concentration",
            },
            {
              text: "The webs are Difficult Terrain, and the area within them is Lightly Obscured.",
              missingKind: "difficult_terrain",
            },
          ],
        },
      },
    );

    await test.step("the coverage page answers with each kind's counts", async () => {
      const started = Date.now();
      await table.gm.goto(`/world/${table.worldId}/rules`);
      const spells = table.gm.getByTestId("rules-coverage-spell");
      await expect(spells).toBeVisible({ timeout: 10_000 });
      testInfo.annotations.push({
        type: "SC-005",
        description: `coverage page answered in ${Date.now() - started} ms (no SRD seed)`,
      });
      await expect(spells.getByTestId("coverage-partly")).toHaveText("1");
      await expect(
        table.gm
          .getByTestId("rules-coverage-condition")
          .getByTestId("coverage-total"),
      ).toHaveText("15");
      await expect(
        table.gm.getByTestId("rules-coverage-missing"),
      ).toContainText("difficult terrain");
    });

    await test.step("Web says it runs partly, what is left, and its text", async () => {
      await table.gm.goto(`/world/${table.worldId}/ability/${web}/view`);
      const badge = table.gm.getByTestId("rules-status-badge");
      await expect(badge).toHaveAttribute("data-status", "PARTLY");
      await badge.click();
      await expect(table.gm.getByTestId("rules-unexpressed")).toContainText(
        "The webs are Difficult Terrain",
      );
      await expect(table.gm.getByText(WEB_TEXT).first()).toBeVisible();
    });

    await test.step("a mark makes it need a ruling, counted apart", async () => {
      await table.gm.getByTestId("rules-mark-toggle").click();
      await expect(table.gm.getByTestId("rules-status-badge")).toHaveAttribute(
        "data-status",
        "RULING",
      );
      await table.gm.goto(`/world/${table.worldId}/rules`);
      const spells = table.gm.getByTestId("rules-coverage-spell");
      await expect(spells.getByTestId("coverage-marked")).toHaveText("1");
      await expect(spells.getByTestId("coverage-ruling")).toHaveText("1");
    });
  } finally {
    await closeTable(table);
  }
});
