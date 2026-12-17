import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 113 US2: link the whole world. An unlinked world's proposals,
 * grouped by entry; reject one, accept a group, accept the rest; an entry
 * saved between looking and accepting is left alone; a rejected link is
 * never offered again; a player is offered nothing.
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
  content = "",
): Promise<{ id: string; currentRevisionId: string | null }> {
  const made = await must<{
    createLoreEntry: { id: string; currentRevisionId: string | null };
  }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id currentRevisionId } }`,
    { input: { worldId, title, content, hidden: false } },
  );
  return made.createLoreEntry;
}

test.describe("Spec 113 US2: link the whole world", () => {
  test("grouped proposals, accepted and rejected; changed entries left alone", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      "Proposals World",
      "e2eprop",
    );
    // An unlinked world: written with linking off.
    await must(
      page,
      `mutation ($worldId: UUID!) { setLoreAutoLink(worldId: $worldId, on: false) }`,
      { worldId },
    );
    await createEntry(page, worldId, "Mother Hesk");
    await createEntry(page, worldId, "The Order");
    await createEntry(page, worldId, "The Cracked Cauldron");
    await createEntry(
      page,
      worldId,
      "The Cellar Door",
      "Mother Hesk guards it. The Order wants it.",
    );
    await createEntry(
      page,
      worldId,
      "Millbrook",
      "The Cracked Cauldron is here. Mother Hesk drinks there.",
    );
    const inn = await createEntry(
      page,
      worldId,
      "The Inn",
      "The Order meets at the inn.",
    );

    const panel = page.getByTestId("lore-link-proposals");
    const groups = panel.getByTestId("lore-link-proposal-group");
    const group = (title: string) => groups.filter({ hasText: title });

    await test.step("proposals are grouped by entry", async () => {
      await page.goto(`/world/${worldId}/lore`);
      await panel.getByTestId("lore-link-proposals-find").click();
      await expect(groups).toHaveCount(3);
      await expect(
        group("The Cellar Door").getByTestId("lore-link-proposal"),
      ).toHaveCount(2);
    });

    await test.step("reject one, accept a group", async () => {
      await panel
        .getByRole("button", {
          name: "Don't link The Order in The Cellar Door",
        })
        .click();
      await expect(
        group("The Cellar Door").getByTestId("lore-link-proposal"),
      ).toHaveCount(1);
      await group("Millbrook")
        .getByRole("button", { name: "Accept these" })
        .click();
      await expect(panel.getByRole("status")).toContainText("Linked 2 names.");
      await expect(group("Millbrook")).toHaveCount(0);
    });

    await test.step("an entry saved since is left alone", async () => {
      await must(
        page,
        `mutation ($input: UpdateLoreEntryInput!) { updateLoreEntry(input: $input) { id } }`,
        {
          input: {
            loreEntryId: inn.id,
            content: "The Order meets at the inn, nightly.",
            expectedCurrentRevisionId: inn.currentRevisionId,
          },
        },
      );
      await panel.getByRole("button", { name: "Accept all" }).click();
      await expect(panel.getByRole("status")).toContainText(
        "1 entry was changed since",
      );
      await expect(group("The Inn")).toHaveCount(1);
      await expect(group("The Cellar Door")).toHaveCount(0);
    });

    await test.step("looking again: the rejected link is not offered", async () => {
      await page.reload();
      await panel.getByTestId("lore-link-proposals-find").click();
      await expect(groups).toHaveCount(1);
      await expect(group("The Inn")).toHaveCount(1);
    });

    await test.step("a player is offered nothing", async () => {
      const player = await inviteAndJoinAsPlayer(
        browser,
        page,
        worldId,
        "e2epropp",
      );
      await player.goto(`/world/${worldId}/lore`);
      await expect(player.getByTestId("lore-destination")).toBeVisible();
      await expect(player.getByTestId("lore-link-proposals")).toHaveCount(0);
      const refused = await graphql<{ errors?: unknown[] }>(
        player,
        `
          query ($worldId: UUID!) {
            loreLinkProposals(worldId: $worldId) {
              expectedRevisionId
            }
          }
        `,
        { worldId },
      );
      expect(refused.errors?.length ?? 0).toBeGreaterThan(0);
      await player.close();
    });
  });
});
