import { expect, test, type Page } from "./fixtures/test";
import { registerAndCreateWorld, setWorldSystem } from "./fixtures/helpers";
import {
  bringIn,
  claimNamedCharacter,
  importsOf,
  openImport,
  review,
  withSheetImportOn,
} from "./fixtures/sheetImport";
import {
  actorOf,
  passagesSeen,
  shot,
  slotOf,
  watchPassages,
  writeSlot,
} from "./fixtures/characterModes";
import { must } from "../playtest/table";

/**
 * Spec 120 User Story 6 (owner, 2026-12-19): a character dies and a new one
 * takes the seat. A sheet naming someone else asks first; Cancel writes
 * nothing; Replace overwrites everything, play state included, and plays a
 * short fade to black and back; the Game Master's rollback brings the old
 * character back. Isolde Maraven (`fighter3-wizard2.pdf`) and Brannoc Vell
 * (`fighter-5.pdf`) are invented characters the 5e pack's tests generate.
 */

test.describe.configure({ mode: "serial" });
withSheetImportOn();

const ISOLDE = "Isolde Maraven";
const BRANNOC = "Brannoc Vell";

async function hitPoints(page: Page, actorId: string): Promise<unknown> {
  return (await slotOf(page, actorId, "resourceData")).current_hp;
}

/** Open the import, pick Brannoc's sheet, and press Accept. */
async function offerBrannoc(
  player: Page,
  worldId: string,
  actorId: string,
): Promise<void> {
  await openImport(player, worldId, actorId);
  await review(player, "fighter-5.pdf");
  await player.getByTestId("sheet-import-accept").click();
}

test("a sheet naming another character asks first; Cancel writes nothing, Replace starts the new character fresh, and a rollback brings the old one back", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(360_000);
  const worldId = await registerAndCreateWorld(gm, "Modes Replace", "e2erepl");
  await setWorldSystem(gm, worldId, "dnd5e");
  const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
  try {
    // Isolde, brought in onto a fresh character: no question.
    await bringIn(player, worldId, actorId, "fighter3-wizard2.pdf");
    expect((await actorOf(player, worldId, actorId)).label).toBe(ISOLDE);

    // Play happens: she is hurt, and the Game Master wrote about her.
    const resources = await slotOf(player, actorId, "resourceData");
    await writeSlot(player, actorId, "resource_data", {
      ...resources,
      current_hp: 5,
    });
    await must(
      gm,
      `mutation ($input: UpdateActorInput!) { updateActor(input: $input) { id } }`,
      {
        input: {
          actorId,
          label: ISOLDE,
          isNpc: false,
          description: "Isolde fell at the ford.",
        },
      },
    );
    expect(await hitPoints(player, actorId)).toBe(5);

    // Brannoc's sheet: the question, naming both, starting on Cancel.
    await offerBrannoc(player, worldId, actorId);
    const dialog = player.getByTestId("sheet-import-replace-dialog");
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog).toHaveAttribute("role", "alertdialog");
    await expect(dialog).toContainText(
      `This sheet is for ${BRANNOC}, not ${ISOLDE}.`,
    );
    await expect(dialog).toContainText("Play state starts fresh");
    await expect(dialog).toContainText("the Game Master can roll this back");
    await expect(
      player.getByTestId("sheet-import-replace-cancel"),
    ).toBeFocused();
    await expect(player.getByTestId("sheet-import-replace-confirm")).toHaveText(
      `Replace ${ISOLDE}`,
    );
    await shot(player, "replace-question-desktop");

    // Cancel: nothing written, the review still open.
    await player.getByTestId("sheet-import-replace-cancel").click();
    await expect(dialog).toHaveCount(0);
    await expect(player.getByTestId("sheet-import-fields")).toBeVisible();
    expect(await importsOf(player, actorId)).toHaveLength(1);
    expect((await actorOf(player, worldId, actorId)).label).toBe(ISOLDE);
    expect(await hitPoints(player, actorId)).toBe(5);

    // Replace: the passage, then Brannoc, fresh.
    await watchPassages(player);
    await player.getByTestId("sheet-import-accept").click();
    await player.getByTestId("sheet-import-replace-confirm").click();
    await expect(player.getByTestId("character-passage-out")).toBeVisible({
      timeout: 30_000,
    });
    await expect(player.getByTestId("character-passage-out")).toContainText(
      `${ISOLDE}'s story has ended.`,
    );
    await expect(player).toHaveURL(
      new RegExp(`/world/${worldId}/actor/${actorId}/view$`),
      { timeout: 30_000 },
    );
    await expect(
      player.getByTestId("actor-header").getByRole("heading", { level: 1 }),
    ).toHaveText(BRANNOC, { timeout: 15_000 });
    // The passage lifts by itself, about two seconds in all.
    await expect(player.getByTestId("character-passage-in")).toHaveCount(0, {
      timeout: 5_000,
    });
    expect(await passagesSeen(player)).toEqual(
      expect.arrayContaining([
        "character-passage-out:full",
        "character-passage-in:full",
      ]),
    );
    await shot(player, "replace-after-desktop");

    const after = await actorOf(player, worldId, actorId);
    expect(after.label).toBe(BRANNOC);
    expect(after.description ?? "").toBe("");
    // Every play value starts fresh. Brannoc's sheet records no current hit
    // points, so Isolde's 5 is taken off and he stands at his maximum.
    expect(await hitPoints(player, actorId)).toBeUndefined();
    expect((await slotOf(player, actorId, "resourceData")).max_hp).toBe(44);
    await expect(player.getByTestId("dnd5e-hit-points")).toContainText("44");
    expect(await importsOf(player, actorId)).toHaveLength(2);

    // The Game Master rolls it back: Isolde returns, hurt, with her words.
    await gm.goto(`/world/${worldId}/actor/${actorId}/view`);
    const newest = gm.getByTestId("import-history-row").first();
    await expect(newest).toBeVisible({ timeout: 15_000 });
    await newest.getByTestId("import-history-rollback").click();
    await newest.getByTestId("import-history-confirm-rollback").click();
    await expect
      .poll(async () => (await actorOf(gm, worldId, actorId)).label, {
        timeout: 30_000,
      })
      .toBe(ISOLDE);
    expect(await hitPoints(gm, actorId)).toBe(5);
    expect((await actorOf(gm, worldId, actorId)).description).toBe(
      "Isolde fell at the ford.",
    );

    // Reduced motion: the same replacement, with no fade to black.
    await player.emulateMedia({ reducedMotion: "reduce" });
    await offerBrannoc(player, worldId, actorId);
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await watchPassages(player);
    await player.getByTestId("sheet-import-replace-confirm").click();
    await expect(player).toHaveURL(
      new RegExp(`/world/${worldId}/actor/${actorId}/view$`),
      { timeout: 30_000 },
    );
    await expect(
      player.getByTestId("actor-header").getByRole("heading", { level: 1 }),
    ).toHaveText(BRANNOC, { timeout: 15_000 });
    await expect(player.getByTestId("character-passage-in")).toHaveCount(0, {
      timeout: 2_000,
    });
    const reduced = await passagesSeen(player);
    expect(reduced).not.toContain("character-passage-out:full");
    expect(reduced).not.toContain("character-passage-in:full");
  } finally {
    await player.context().close();
  }
});
