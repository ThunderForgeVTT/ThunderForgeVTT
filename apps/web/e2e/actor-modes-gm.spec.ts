import { expect, test } from "./fixtures/test";
import { registerAndCreateWorld, setWorldSystem } from "./fixtures/helpers";
import { withSheetImportOn } from "./fixtures/sheetImport";
import {
  createCharacter,
  fillFifthEdition,
  openCharacter,
  shot,
} from "./fixtures/characterModes";

/**
 * Spec 120 User Stories 1 and 2: the Game Master reads a character at a
 * glance, and switches to edit mode for the fields and the sheet upload.
 */

test.describe.configure({ mode: "serial" });
withSheetImportOn();

test("the Game Master reads a character with its Markdown rendered and nothing to type into, then edits it and finds Upload sheet", async ({
  page,
}) => {
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1440, height: 1000 });
  const worldId = await registerAndCreateWorld(page, "Modes GM", "e2emodes");
  await setWorldSystem(page, worldId, "dnd5e");
  const actorId = await createCharacter(page, worldId, {
    label: "Marrow Vale",
    gameSystemId: "dnd5e",
  });
  await fillFifthEdition(page, actorId);

  // View mode: read first.
  await openCharacter(page, worldId, actorId, "view");
  await expect(page.getByTestId("actor-meta")).toContainText(
    "Player character",
  );
  const view = page.getByTestId("actor-mode-view");
  await expect(view).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByTestId("actor-mode-edit")).toHaveAttribute(
    "aria-pressed",
    "false",
  );

  const sheet = page.getByTestId("dnd5e-actor-sheet");
  await expect(sheet).toHaveAttribute("data-editable", "false");
  await expect(sheet.locator("input, textarea, select, button")).toHaveCount(0);

  // The notes, as Markdown: a heading and bold text, no punctuation left.
  const notes = page.getByTestId("dnd5e-notes");
  await expect(notes).toHaveAttribute("data-markdown", "rendered", {
    timeout: 15_000,
  });
  await expect(notes.getByRole("heading", { name: "Allies" })).toBeVisible();
  await expect(notes.locator("strong")).toHaveText("Mirt");
  await expect(notes).not.toContainText("**");
  await expect(notes).not.toContainText("## ");
  // What looked like markup is shown as text, and none of it ran.
  await expect(notes).toContainText("<script>");
  await expect(notes.locator("img, script")).toHaveCount(0);
  expect(
    await page.evaluate(
      () => (window as unknown as { __spec120Pwned?: number }).__spec120Pwned,
    ),
  ).toBeUndefined();
  await expect(
    page.getByTestId("dnd5e-backstory").locator("strong"),
  ).toHaveText("Sword Coast");

  // Empty regions are named, not drawn; the hints are for editing.
  await expect(page.getByTestId("dnd5e-empty-regions")).toContainText(
    "Spellcasting",
  );
  await expect(page.getByTestId("dnd5e-region-spellcasting")).toHaveCount(0);

  // The upload belongs to edit mode; the Game Master's switches to both.
  await expect(page.getByTestId("actor-sheet-panel")).toHaveCount(0);
  await expect(page.getByTestId("actor-bring-in-sheet")).toHaveCount(0);
  await expect(page.getByTestId("actor-gm-panel")).toBeVisible();
  await expect(page.getByTestId("actor-claim-block")).toBeVisible();
  await shot(page, "gm-view-desktop");

  // Edit, by keyboard.
  await view.focus();
  await page.keyboard.press("Tab");
  await expect(page.getByTestId("actor-mode-edit")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(
    new RegExp(`/world/${worldId}/actor/${actorId}/edit$`),
  );
  await expect(page.getByTestId("actor-mode-edit")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(sheet).toHaveAttribute("data-editable", "true");
  await expect(page.getByTestId("dnd5e-region-spellcasting")).toBeVisible();
  await expect(page.getByTestId("dnd5e-notes-input")).toBeVisible();

  const panel = page.getByTestId("actor-sheet-panel");
  await expect(panel).toBeVisible({ timeout: 15_000 });
  await expect(panel).toContainText("Ones no longer on the sheet are removed.");
  const upload = page.getByTestId("actor-bring-in-sheet");
  await expect(upload).toHaveText("Upload sheet");
  await shot(page, "gm-edit-desktop");

  // Back to View: the upload and the inputs go.
  await page.getByTestId("actor-mode-view").click();
  await expect(page).toHaveURL(
    new RegExp(`/world/${worldId}/actor/${actorId}/view$`),
  );
  await expect(page.getByTestId("actor-sheet-panel")).toHaveCount(0);
  await expect(sheet).toHaveAttribute("data-editable", "false");

  // And Upload sheet opens this character's import.
  await page.getByTestId("actor-mode-edit").click();
  await page.getByTestId("actor-bring-in-sheet").click();
  await expect(page).toHaveURL(
    new RegExp(`/world/${worldId}/actor/${actorId}/import$`),
  );
  await expect(page.getByTestId("sheet-import-page")).toBeVisible();

  // On a phone, the same page.
  await page.setViewportSize({ width: 390, height: 844 });
  await openCharacter(page, worldId, actorId, "view");
  await expect(page.getByTestId("dnd5e-notes")).toHaveAttribute(
    "data-markdown",
    "rendered",
    { timeout: 15_000 },
  );
  await shot(page, "gm-view-phone");
  await openCharacter(page, worldId, actorId, "edit");
  await expect(page.getByTestId("actor-sheet-panel")).toBeVisible({
    timeout: 15_000,
  });
  await shot(page, "gm-edit-phone");
});
