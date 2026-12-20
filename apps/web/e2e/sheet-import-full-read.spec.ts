import { expect, test } from "./fixtures/test";
import {
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  claimNamedCharacter,
  importsOf,
  openImport,
  review,
  withSheetImportOn,
} from "./fixtures/sheetImport";

/**
 * Spec 119: the whole sheet read in. The sheet is `wizard11-cleric1.pdf`,
 * generated from an invented Wizard 11 / Cleric 1 with every shape the
 * pilot export printed: a subclass and a feature choice, use lines, ritual
 * and concentration spells, an item on two rows, milestone levelling, blank
 * current hit points, a saving throw modifier and a box cut off mid-sentence.
 */

test.describe.configure({ mode: "serial" });
withSheetImportOn();

test.describe("Spec 119: the whole sheet, read in", () => {
  test("the review shows what the sheet says and what it leaves to check, and the sheet keeps it", async ({
    page: gm,
    browser,
  }) => {
    test.setTimeout(300_000);
    const worldId = await registerAndCreateWorld(
      gm,
      `E2E Sheet Full Read ${uniqueSuffix()}`,
    );
    await setWorldSystem(gm, worldId, "dnd5e");
    const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
    try {
      await openImport(player, worldId, actorId);
      await review(player, "wizard11-cleric1.pdf");

      // The subclass is the choice under "Wizard Subclass". Every class
      // row shares the "classes" path, so pick the subclass row by its label.
      await expect(
        player
          .getByTestId("sheet-import-field-classes")
          .filter({ hasText: /^subclass/ }),
      ).toContainText("Chronurgy Magic (EGtW)");
      // Milestone levelling, and experience points left alone.
      await expect(
        player.getByTestId("sheet-import-field-identity.advancement"),
      ).toContainText("milestone");

      // What the sheet leaves to check: full hit points, a cut-off box.
      const hp = player.getByTestId("sheet-import-field-resources.hp_current");
      await expect(hp).toHaveAttribute("data-certainty", "uncertain");
      await expect(hp).toContainText("Assumed full");
      // Spent hit dice are not on the sheet either: none used, to check.
      // Every hit dice row shares the "resources.hit_dice" path.
      const spent = player
        .getByTestId("sheet-import-field-resources.hit_dice")
        .filter({ hasText: "Assumed none used" })
        .first();
      await expect(spent).toHaveAttribute("data-certainty", "uncertain");
      const personality = player.getByTestId(
        "sheet-import-field-persona.personality_traits",
      );
      await expect(personality).toHaveAttribute("data-certainty", "uncertain");
      await expect(personality).toContainText("may have cut this off");

      // Each piece's details, in plain words.
      const details = (kind: string, name: string) =>
        player
          .getByTestId(`sheet-import-content-${kind}-${name}`)
          .getByTestId("sheet-import-content-details");
      await expect(details("feature", "Divine Order")).toHaveText(
        "Choice: Protector",
      );
      await expect(details("feature", "Chronal Shift")).toHaveText(
        "2 / long rest \u00b7 1 Reaction",
      );
      // Spec 122: the dagger's attack numbers are this character's own.
      await expect(details("item", "Dagger")).toHaveText(
        "\u00d72, 1 lb. each \u00b7 Own attack: +6, 1d4+2",
      );
      await expect(details("spell", "Detect Magic")).toContainText(
        "Ritual \u00b7 Concentration",
      );

      await player.getByTestId("sheet-import-accept").click();
      await expect(player).toHaveURL(
        new RegExp(`/world/${worldId}/actor/${actorId}/view$`),
        { timeout: 30_000 },
      );
      // The saving throw modifier is shown under the saves.
      await expect(player.getByTestId("dnd5e-save-modifiers")).toHaveText(
        "Advantage on Constitution saves to maintain Concentration",
        { timeout: 15_000 },
      );
      // Proficiency and expertise count (spec 119 T089): Intelligence 20
      // and +4 make a +9 save and Arcana, and History's expertise +13.
      await expect(
        player.getByTestId("dnd5e-save-intelligence-bonus"),
      ).toHaveText("+9");
      await expect(player.getByTestId("dnd5e-skill-arcana-bonus")).toHaveText(
        "+9",
      );
      await expect(player.getByTestId("dnd5e-skill-history-bonus")).toHaveText(
        "+13",
      );
      expect(await importsOf(gm, actorId)).toHaveLength(1);
    } finally {
      await player.context().close();
    }
  });
});
