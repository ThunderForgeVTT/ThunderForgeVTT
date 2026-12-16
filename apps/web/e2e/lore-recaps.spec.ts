import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 108 US5 (FR-033): the Game Master writes each session's recap,
 * linking the lore that came up; every entry says the last session it came
 * up in, and a player reads the recaps with links only to what they may see.
 */

async function createEntry(
  page: Page,
  worldId: string,
  title: string,
  hidden = false,
): Promise<string> {
  const made = await graphql<{
    data?: { createLoreEntry: { id: string } };
    errors?: unknown[];
  }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title, content: `${title}.`, hidden } },
  );
  if (!made.data) throw new Error(JSON.stringify(made.errors));
  return made.data.createLoreEntry.id;
}

async function writeRecap(page: Page, title: string, body: string) {
  await page.getByTestId("lore-recap-new").click();
  const form = page.getByTestId("lore-recap-form");
  await form.getByTestId("lore-recap-title").fill(title);
  await form.getByTestId("lore-recap-played-on").fill("2026-12-12");
  await form.getByTestId("lore-recap-body").fill(body);
  await form.getByTestId("lore-recap-save").click();
  await expect(form).toHaveCount(0);
}

test.describe("Spec 108 US5: session recaps", () => {
  test("recaps link lore, and an entry knows when it last came up", async ({
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    const worldId = await registerAndCreateWorld(
      page,
      "Recap World",
      "e2erecap",
    );
    const hesk = await createEntry(page, worldId, "Mother Hesk");
    await createEntry(page, worldId, "The Cracked Cauldron");
    await createEntry(page, worldId, "The Sunken Vault", true);

    await test.step("the Game Master writes two sessions", async () => {
      await page.goto(`/world/${worldId}/lore`);
      await page.getByTestId("lore-recaps-link").click();
      await expect(page).toHaveURL(
        new RegExp(`/world/${worldId}/lore/recaps$`),
      );
      await writeRecap(
        page,
        "Into the Cauldron",
        "We drank at [[The Cracked Cauldron]] and met [[Mother Hesk]].",
      );
      // A secret has no place in what every player reads.
      await page.getByTestId("lore-recap-new").click();
      const form = page.getByTestId("lore-recap-form");
      await form.getByTestId("lore-recap-title").fill("Whispers");
      await form
        .getByTestId("lore-recap-body")
        .fill(":::secret ab12cd\nShh.\n:::");
      await form.getByTestId("lore-recap-save").click();
      await expect(form.getByRole("alert")).toContainText(
        "keep secrets in lore",
      );
      await form.getByRole("button", { name: "Cancel" }).click();

      await writeRecap(
        page,
        "The Tab Comes Due",
        "[[Mother Hesk]] called in the tab. We fled to [[The Sunken Vault]].",
      );
      const recaps = page.getByTestId("lore-recap");
      await expect(recaps).toHaveCount(2);
      await expect(recaps.first()).toContainText("Session 2");
      await expect(
        recaps.first().getByRole("link", { name: "The Sunken Vault" }),
      ).toBeVisible();
    });

    await test.step("an entry names its last session and leads to it", async () => {
      await page.goto(`/world/${worldId}/lore/${hesk}/view`);
      const last = page.getByTestId("lore-last-came-up");
      await expect(last).toHaveText(
        "Last came up in Session 2: The Tab Comes Due",
      );
      await last.getByRole("link").click();
      await expect(page).toHaveURL(/\/lore\/recaps#session-2$/);
    });

    await test.step("a player reads the recaps, a hidden entry as words", async () => {
      const player = await inviteAndJoinAsPlayer(browser, page, worldId);
      await player.goto(`/world/${worldId}/lore/recaps`);
      const latest = player.getByTestId("lore-recap").first();
      await expect(latest).toContainText("We fled to The Sunken Vault");
      await expect(
        latest.getByRole("link", { name: "The Sunken Vault" }),
      ).toHaveCount(0);
      await expect(
        latest.getByRole("link", { name: "Mother Hesk" }),
      ).toBeVisible();
      await expect(player.getByTestId("lore-recap-new")).toHaveCount(0);
      await player.close();
    });

    await test.step("rewritten without her, the entry falls back a session", async () => {
      await page.goto(`/world/${worldId}/lore/recaps`);
      const latest = page.getByTestId("lore-recap").first();
      await latest.getByRole("button", { name: "Edit" }).click();
      const form = page.getByTestId("lore-recap-form");
      await form.getByTestId("lore-recap-body").fill("We slept it off.");
      await form.getByTestId("lore-recap-save").click();
      await expect(form).toHaveCount(0);
      await page.goto(`/world/${worldId}/lore/${hesk}/view`);
      await expect(page.getByTestId("lore-last-came-up")).toHaveText(
        "Last came up in Session 1: Into the Cauldron",
      );
    });
  });
});
