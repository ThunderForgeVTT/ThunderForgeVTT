import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 108 US5: time and place. The world's own calendar, dates that put
 * entries on the timeline in order, and entries pinned to the world's map
 * that open from their markers; a player meets only entries they may see.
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
    { input: { worldId, title, content: `${title}.`, hidden } },
  );
  return made.createLoreEntry.id;
}

async function dateEntry(page: Page, id: string, year: number) {
  await must(
    page,
    `mutation ($id: UUID!, $s: LoreDateInput) { setLoreEntryDate(loreEntryId: $id, start: $s) { id } }`,
    { id, s: { year } },
  );
}

const MAP = {
  name: "map.svg",
  mimeType: "image/svg+xml",
  buffer: Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1000">' +
      '<rect width="100%" height="100%" fill="#82602a"/></svg>',
  ),
};

test.describe("Spec 108 US5: time and place", () => {
  test("a calendar, a timeline in order, and pins that open their entries", async ({
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    const worldId = await registerAndCreateWorld(page, "Time World", "e2etime");
    await page.goto(`/world/${worldId}/settings/system`);
    const look = page.getByTestId("world-look-card");
    await look.getByLabel("Set the world's map").setInputFiles(MAP);
    await expect(look.getByTestId("world-look-preview-map")).toBeVisible({
      timeout: 15_000,
    });

    const founding = await createEntry(page, worldId, "The Founding of Pell");
    const siege = await createEntry(page, worldId, "The Siege of Pell");
    const vault = await createEntry(page, worldId, "The Sunken Vault", true);
    await dateEntry(page, founding, 3);
    await dateEntry(page, vault, 500);
    await must(
      page,
      `mutation ($id: UUID!) { setLoreMapPin(loreEntryId: $id, x: 0.7, y: 0.7) { id } }`,
      { id: vault },
    );

    await test.step("the Game Master names a month and an era", async () => {
      await page.goto(`/world/${worldId}/lore/timeline`);
      const editor = page.getByTestId("lore-calendar-editor");
      await editor.locator("summary").click();
      await editor.getByTestId("lore-calendar-month-name").first().fill("Thaw");
      await editor.getByRole("button", { name: "Add an era" }).click();
      await editor.getByTestId("lore-calendar-era-name").fill("Age of Ash");
      await editor.getByTestId("lore-calendar-era-year").fill("900");
      await editor.getByTestId("lore-calendar-save").click();
      await expect(editor.getByRole("status")).toHaveText("Saved.");
    });

    await test.step("an entry is dated and pinned from its edit page", async () => {
      await page.goto(`/world/${worldId}/lore/${siege}/edit`);
      const when = page.getByTestId("lore-date-editor");
      await when.getByTestId("lore-date-start-year").fill("1042");
      await when
        .getByTestId("lore-date-start-month")
        .selectOption({ label: "Thaw" });
      await when.getByTestId("lore-date-start-day").fill("3");
      await when.getByTestId("lore-date-set").click();
      await expect(when.getByRole("status")).toHaveText("Saved.");
      // A day the month does not have is refused in plain words.
      await when.getByTestId("lore-date-start-day").fill("31");
      await when.getByTestId("lore-date-set").click();
      await expect(when.getByRole("status")).toHaveText("Thaw has 30 days");
      await when.getByTestId("lore-date-start-day").fill("3");

      const placer = page.getByTestId("lore-pin-placer");
      const map = placer.getByTestId("lore-pin-map");
      const box = (await map.boundingBox())!;
      await map.click({
        position: { x: box.width * 0.25, y: box.height * 0.5 },
      });
      await expect(placer.getByTestId("lore-pin-marker")).toBeVisible();
    });

    await test.step("the Game Master's timeline holds every dated entry in order", async () => {
      await page.goto(`/world/${worldId}/lore/timeline`);
      const years = page.getByTestId("lore-timeline-year");
      await expect(years).toHaveCount(3);
      await expect(years.nth(0)).toContainText("The Founding of Pell");
      await expect(years.nth(1)).toContainText("The Sunken Vault");
      await expect(years.nth(2)).toContainText("Age of Ash");
      await expect(years.nth(2)).toContainText("3 Thaw 1042, Age of Ash");
    });

    await test.step("a player sees only what they may, and a pin opens its entry", async () => {
      const player = await inviteAndJoinAsPlayer(browser, page, worldId);
      await player.goto(`/world/${worldId}/lore/timeline`);
      await expect(player.getByTestId("lore-timeline-year")).toHaveCount(2);
      await expect(player.getByText("The Sunken Vault")).toHaveCount(0);
      await expect(player.getByTestId("lore-calendar-editor")).toHaveCount(0);

      await player.goto(`/world/${worldId}/lore`);
      const places = player.getByTestId("world-map-places");
      await expect(places.getByRole("link")).toHaveText(["The Siege of Pell"]);
      await player.getByTestId("world-map-open").click();
      const pins = player.getByTestId("world-map-pin");
      await expect(pins).toHaveCount(1);
      await pins.click();
      await expect(player).toHaveURL(new RegExp(`/lore/${siege}/view$`));
      await expect(player.getByTestId("lore-when")).toHaveText(
        "3 Thaw 1042, Age of Ash",
      );
      await player.close();
    });
  });
});
