import { expect, test } from "./fixtures/test";
import {
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  setWorldSystem,
} from "./fixtures/helpers";
import {
  claimNamedCharacter,
  importsOf,
  review,
  withSheetImportOn,
} from "./fixtures/sheetImport";
import { openCharacter, shot } from "./fixtures/characterModes";

/**
 * Spec 120 User Stories 3 and 4: the player holding a character gets the
 * same two modes and the same Upload sheet; the review counts what the
 * upload does, and the character page says it once after accepting.
 * Staged pieces stay the Game Master's decision.
 */

test.describe.configure({ mode: "serial" });
withSheetImportOn();

test("the holder uploads their sheet from edit mode, sees what it changes, and lands on their character with the counts; another player sees view mode only", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(300_000);
  const worldId = await registerAndCreateWorld(gm, "Modes Player", "e2emodep");
  await setWorldSystem(gm, worldId, "dnd5e");
  const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
  const other = await inviteAndJoinAsPlayer(browser, gm, worldId, "e2emodeo");
  try {
    await player.setViewportSize({ width: 1280, height: 900 });
    await openCharacter(player, worldId, actorId, "view");
    await expect(player.getByTestId("actor-meta")).toContainText("played by");
    await expect(player.getByTestId("actor-bring-in-sheet")).toHaveCount(0);
    await shot(player, "player-view-empty-desktop");

    // Edit, then Upload sheet: two actions from the character (SC-004).
    await player.getByTestId("actor-mode-edit").click();
    await player.getByTestId("actor-bring-in-sheet").click();
    await expect(player).toHaveURL(
      new RegExp(`/world/${worldId}/actor/${actorId}/import$`),
    );
    await review(player, "fighter3-wizard2.pdf");

    // The review opens with what the upload does.
    const summary = player.getByTestId("sheet-import-summary");
    await expect(summary).toBeVisible();
    await expect(summary).toContainText("The sheet writes the character");
    expect(Number(await summary.getAttribute("data-added"))).toBeGreaterThan(0);
    expect(Number(await summary.getAttribute("data-staged"))).toBeGreaterThan(
      0,
    );

    // A character never filled in is not asked whether it is someone else.
    await player.getByTestId("sheet-import-accept").click();
    await expect(player.getByTestId("sheet-import-replace-dialog")).toHaveCount(
      0,
    );
    await expect(player).toHaveURL(
      new RegExp(`/world/${worldId}/actor/${actorId}/view$`),
      { timeout: 30_000 },
    );

    // The counts, said once.
    const notice = player.getByTestId("actor-import-notice");
    await expect(notice).toBeVisible({ timeout: 15_000 });
    await expect(notice).toContainText("Sheet brought in.");
    await expect(notice).toContainText("await the GM");
    expect(await importsOf(player, actorId)).toHaveLength(1);

    // Staged pieces are marked, and nothing on the page adopts them.
    await expect(player.locator('[data-staged="pending"]').first()).toBeVisible(
      { timeout: 15_000 },
    );
    await expect(
      player.getByRole("button", { name: /adopt|accept|decline/i }),
    ).toHaveCount(0);
    await shot(player, "player-view-desktop");

    await player.getByTestId("actor-import-notice-dismiss").click();
    await expect(notice).toHaveCount(0);
    await player.reload();
    await expect(player.getByTestId("actor-header")).toBeVisible({
      timeout: 15_000,
    });
    await expect(player.getByTestId("actor-import-notice")).toHaveCount(0);

    // Their edit mode, on a desktop and a phone.
    await openCharacter(player, worldId, actorId, "edit");
    await expect(player.getByTestId("actor-sheet-panel")).toBeVisible({
      timeout: 15_000,
    });
    await shot(player, "player-edit-desktop");
    await player.setViewportSize({ width: 390, height: 844 });
    await openCharacter(player, worldId, actorId, "view");
    await expect(player.getByTestId("dnd5e-actor-sheet")).toBeVisible({
      timeout: 15_000,
    });
    await shot(player, "player-view-phone");
    await openCharacter(player, worldId, actorId, "edit");
    await expect(player.getByTestId("actor-sheet-panel")).toBeVisible({
      timeout: 15_000,
    });
    await shot(player, "player-edit-phone");

    // Another player: view mode only, and the edit address sends them back.
    // (Whether another player may read it at all is the server's call; if
    // it shows the page, it shows it read-only.)
    await other.goto(`/world/${worldId}/actor/${actorId}/view`);
    await expect(
      other
        .getByTestId("actor-header")
        .or(other.getByRole("heading", { name: "Actor not found" })),
    ).toBeVisible({ timeout: 15_000 });
    await expect(other.getByTestId("actor-mode-switch")).toHaveCount(0);
    await expect(other.getByTestId("actor-sheet-panel")).toHaveCount(0);
    await other.goto(`/world/${worldId}/actor/${actorId}/edit`);
    await expect(
      other
        .getByTestId("actor-header")
        .or(other.getByRole("heading", { name: "Actor not found" })),
    ).toBeVisible({ timeout: 15_000 });
    await expect(other.getByTestId("actor-sheet-panel")).toHaveCount(0);
    await expect(other.getByTestId("dnd5e-notes-input")).toHaveCount(0);
  } finally {
    await player.context().close();
    await other.context().close();
  }
});
