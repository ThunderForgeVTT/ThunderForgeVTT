import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  seatPlayer,
} from "./fixtures/helpers";

/**
 * Spec 108 US4: a secret inside an entry everyone reads, shown to one
 * character, then to the party, then taken back, with a record; and a
 * player's own notes.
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

const SECRET = "The familiar is called Quillfeather.";

test.describe("Spec 108 US4: secrets and notes", () => {
  test("shown, shown to all, taken back; notes stay private", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      "Secret World",
      "e2esecret",
    );
    const made = await must<{ createLoreEntry: { id: string } }>(
      page,
      `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
      {
        input: {
          worldId,
          title: "The Cracked Cauldron",
          hidden: false,
          content: `A crooked tavern.\n\n:::secret ab12cd\n${SECRET}\n:::\n`,
        },
      },
    );
    const entry = made.createLoreEntry.id;
    const wren = await inviteAndJoinAsPlayer(browser, page, worldId, "e2ewren");
    await seatPlayer(page, wren, worldId, "Wren");
    const bram = await inviteAndJoinAsPlayer(browser, page, worldId, "e2ebram");
    await seatPlayer(page, bram, worldId, "Bram");

    const view = `/world/${worldId}/lore/${entry}/view`;
    const reads = async (player: Page, shown: boolean) => {
      await player.goto(view);
      await expect(player.getByText("A crooked tavern.")).toBeVisible();
      await expect(player.getByText(SECRET)).toHaveCount(shown ? 1 : 0);
    };

    await test.step("hidden from every player at first", async () => {
      await reads(wren, false);
      await reads(bram, false);
    });

    const secrets = page.getByTestId("lore-secret-ab12cd");
    await test.step("shown to Wren alone", async () => {
      await page.goto(view);
      await expect(page.getByText(SECRET).first()).toBeVisible();
      await secrets
        .getByTestId("lore-secret-characters")
        .selectOption({ label: "Wren" });
      await secrets.getByTestId("lore-secret-show-chosen").click();
      await expect(
        secrets.getByText("Shown to some characters."),
      ).toBeVisible();
      await reads(wren, true);
      await reads(bram, false);
    });

    await test.step("shown to the party, then taken back", async () => {
      await secrets.getByTestId("lore-secret-show-all").click();
      await expect(
        secrets.getByText("Shown to the whole party."),
      ).toBeVisible();
      await reads(bram, true);
      for (const name of ["the party", "Wren"]) {
        await secrets
          .getByRole("button", { name: `Take back from ${name}` })
          .click();
      }
      await expect(secrets.getByText("Shown to no one.")).toBeVisible();
      await reads(wren, false);
      await reads(bram, false);
      const log = page.getByTestId("lore-secret-log");
      await log.locator("summary").click();
      await expect(log.getByText(/taken back from/)).toHaveCount(2);
    });

    await test.step("a player's notes are their own", async () => {
      await wren.goto(view);
      const note = wren.getByTestId("lore-note-body");
      await note.fill("Hesk owes us a round.");
      await note.blur();
      await expect(
        wren.getByTestId("lore-note").getByRole("status"),
      ).toHaveText("Saved.");
      await wren.reload();
      await expect(wren.getByTestId("lore-note-body")).toHaveValue(
        "Hesk owes us a round.",
      );
      await bram.goto(view);
      await expect(bram.getByTestId("lore-note-body")).toHaveValue("");
      await expect(page.getByText("Hesk owes us")).toHaveCount(0);
    });
    await wren.close();
    await bram.close();
  });
});
