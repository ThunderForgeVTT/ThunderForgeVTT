import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 113 US1: lore links itself as it is written. A save links the first
 * mention of each other entry's names, never a hidden one; an undone link
 * stays undone; the switch off saves words as typed; and a player reading
 * another entry sees the new backlink without reloading.
 */

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<{ data?: T; errors?: { message: string }[] }>(
    page,
    query,
    variables,
  );
  if (!result.data || result.errors?.length) {
    throw new Error(JSON.stringify(result.errors ?? result));
  }
  return result.data;
}

async function createEntry(
  page: Page,
  worldId: string,
  title: string,
  hidden = false,
): Promise<string> {
  const made = await must<{ createLoreEntry: { id: string } }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, hidden } },
  );
  return made.createLoreEntry.id;
}

/** Sets the CodeMirror text in one paste, as lore-wiki.spec.ts does. */
async function pasteText(page: Page, text: string): Promise<void> {
  const editor = page
    .getByTestId("lore-markdown-editor-textarea")
    .locator(".cm-content");
  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await editor.evaluate((el, plainText) => {
    const dt = new DataTransfer();
    dt.setData("text/plain", plainText);
    el.dispatchEvent(
      new ClipboardEvent("paste", {
        bubbles: true,
        cancelable: true,
        clipboardData: dt,
      }),
    );
  }, text);
}

async function savedContent(
  page: Page,
  worldId: string,
  entryId: string,
): Promise<string> {
  const read = await must<{ loreEntry: { content: string } | null }>(
    page,
    `query ($worldId: UUID!, $slug: String!) { loreEntry(worldId: $worldId, slug: $slug) { content } }`,
    { worldId, slug: entryId },
  );
  return read.loreEntry?.content ?? "";
}

const TEXT =
  "Mother Hesk keeps the Cellar Door. The Order watches the Cracked Cauldron. " +
  "Mother Hesk once served the Order. The Sealed Vault lies below the Cracked Cauldron.";

test.describe("Spec 113 US1: linking as you write", () => {
  test("first mentions linked, undo sticks, hidden never, live backlink", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      "Linking World",
      "e2elink",
    );
    const hesk = await createEntry(page, worldId, "Mother Hesk");
    const order = await createEntry(page, worldId, "The Order");
    await createEntry(page, worldId, "The Cracked Cauldron");
    await createEntry(page, worldId, "The Sealed Vault", true);
    const door = await createEntry(page, worldId, "The Cellar Door");

    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2elinkp",
    );
    await player.goto(`/world/${worldId}/lore/${hesk}/view`);
    const backlinks = player.getByTestId("lore-linked-from");
    await expect(
      player.getByRole("heading", { name: "Mother Hesk" }),
    ).toBeVisible();
    await expect(backlinks).not.toContainText("The Cellar Door");

    await test.step("a save links each name once, never a hidden one", async () => {
      await page.goto(`/world/${worldId}/lore/${door}/edit`);
      await pasteText(page, TEXT);
      await page.getByRole("button", { name: "Save" }).click();
      await expect(page.getByText("Saved. Linked 3 names.")).toBeVisible();
      const saved = await savedContent(page, worldId, door);
      expect(saved.match(/\[\[Mother Hesk\]\]/g)).toHaveLength(1);
      expect(saved.match(/\[\[The Order\]\]/g)).toHaveLength(1);
      expect(saved.match(/\[\[the Cracked Cauldron\]\]/g)).toHaveLength(1);
      expect(saved).not.toContain("[[The Sealed Vault]]");
      await expect(page.getByTestId("lore-auto-link")).toHaveCount(3);
    });

    await test.step("the player sees the backlink without reloading", async () => {
      await expect(backlinks).toContainText("The Cellar Door", {
        timeout: 15_000,
      });
    });

    await test.step("an undone link stays undone", async () => {
      await page
        .getByRole("button", { name: "Undo the link on The Order" })
        .click();
      await expect(page.getByTestId("lore-auto-link")).toHaveCount(2);
      expect(await savedContent(page, worldId, door)).not.toContain(
        "[[The Order]]",
      );
      for (const extra of [" Again.", " And again."]) {
        await page.reload();
        await pasteText(page, `${TEXT}${extra}`);
        await page.getByRole("button", { name: "Save" }).click();
        await expect(page.getByText(/^Saved\./)).toBeVisible();
      }
      const saved = await savedContent(page, worldId, door);
      expect(saved).not.toContain("[[The Order]]");
      expect(saved).toContain("The Order watches");
      void order;
    });

    await test.step("with the switch off, text saves as typed", async () => {
      await page.goto(`/world/${worldId}/lore`);
      const toggle = page.getByTestId("lore-auto-link-switch");
      await expect(toggle).toContainText("on");
      await toggle.getByRole("button", { name: "Turn off" }).click();
      await expect(toggle).toContainText("off");
      const plain = await createEntry(page, worldId, "Rumours");
      await page.goto(`/world/${worldId}/lore/${plain}/edit`);
      await pasteText(page, "Mother Hesk is not to be trusted.");
      await page.getByRole("button", { name: "Save" }).click();
      await expect(page.getByText("Saved.", { exact: true })).toBeVisible();
      expect(await savedContent(page, worldId, plain)).toBe(
        "Mother Hesk is not to be trusted.",
      );
    });
    await player.close();
  });
});
