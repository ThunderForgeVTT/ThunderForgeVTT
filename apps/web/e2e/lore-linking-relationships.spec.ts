import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 113 US3: relationships between entries. Added from an entry's page,
 * read both ways; a "child of" is a parent read backwards; one kept to the
 * Game Master and one to a hidden entry never reach a player; the graph
 * filters by type and lists the same; a world's own type is made, renamed,
 * retired and moved; deleting an entry takes its relationships; an open
 * graph updates without reloading.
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

async function relate(
  page: Page,
  input: Record<string, unknown>,
): Promise<string> {
  const made = await must<{ addLoreRelationship: { id: string } }>(
    page,
    `mutation ($input: AddLoreRelationshipInput!) { addLoreRelationship(input: $input) { id } }`,
    { input },
  );
  return made.addLoreRelationship.id;
}

test.describe("Spec 113 US3: relationships", () => {
  test("added, read both ways, kept from players, drawn and typed", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      "Kinship World",
      "e2erel",
    );
    const hesk = await createEntry(page, worldId, "Mother Hesk");
    const order = await createEntry(page, worldId, "The Order");
    const wren = await createEntry(page, worldId, "Wren");
    const town = await createEntry(page, worldId, "Millbrook");
    const vault = await createEntry(page, worldId, "The Sealed Vault", true);
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2erelp",
    );

    await test.step("added from the entry's page, read both ways", async () => {
      await page.goto(`/world/${worldId}/lore/${hesk}/view`);
      const panel = page.getByTestId("lore-relationships");
      await panel.getByRole("button", { name: "Add a relationship" }).click();
      const form = panel.getByTestId("lore-relationship-form");
      await form
        .getByLabel("This entry is")
        .selectOption({ label: "member of" });
      await form
        .getByLabel("Of", { exact: true })
        .selectOption({ label: "The Order" });
      await form.getByRole("button", { name: "Add" }).click();
      await expect(panel.getByTestId("lore-relationship")).toHaveCount(1);
      await form
        .getByLabel("This entry is")
        .selectOption({ label: "located in" });
      await form
        .getByLabel("Of", { exact: true })
        .selectOption({ label: "Millbrook" });
      await form.getByRole("button", { name: "Add" }).click();
      await expect(panel.getByTestId("lore-relationship")).toHaveCount(2);

      // "Wren is a child of Mother Hesk", from Wren's page.
      await page.goto(`/world/${worldId}/lore/${wren}/view`);
      const wrens = page.getByTestId("lore-relationships");
      await wrens.getByRole("button", { name: "Add a relationship" }).click();
      const wrenForm = wrens.getByTestId("lore-relationship-form");
      await wrenForm
        .getByLabel("This entry is")
        .selectOption({ label: "child of" });
      await wrenForm
        .getByLabel("Of", { exact: true })
        .selectOption({ label: "Mother Hesk" });
      await wrenForm.getByRole("button", { name: "Add" }).click();
      await expect(wrens).toContainText("child of");

      await page.goto(`/world/${worldId}/lore/${order}/view`);
      await expect(page.getByTestId("lore-relationships")).toContainText(
        "has member",
      );
      await page.goto(`/world/${worldId}/lore/${hesk}/view`);
      await expect(page.getByTestId("lore-relationships")).toContainText(
        "parent of",
      );
    });

    await test.step("kept to the Game Master, or to a hidden entry", async () => {
      await relate(page, {
        sourceEntryId: hesk,
        targetEntryId: order,
        type: "enemy_of",
        gmOnly: true,
        note: "secretly",
      });
      await relate(page, {
        sourceEntryId: vault,
        targetEntryId: town,
        type: "located_in",
      });
      await player.goto(`/world/${worldId}/lore/${hesk}/view`);
      const theirs = player.getByTestId("lore-relationships");
      await expect(theirs.getByTestId("lore-relationship")).toHaveCount(3);
      await expect(theirs).not.toContainText("enemy of");
      await expect(theirs).not.toContainText("secretly");
      await player.goto(`/world/${worldId}/lore/${town}/view`);
      await expect(player.getByTestId("lore-relationships")).not.toContainText(
        "Sealed Vault",
      );
    });

    await test.step("the graph filters by type and lists the same", async () => {
      await player.goto(`/world/${worldId}/lore/graph`);
      const list = player.getByTestId("lore-graph-list");
      await expect(list.getByTestId("lore-graph-edge")).toHaveCount(3);
      await expect(player.getByTestId("lore-graph")).not.toContainText(
        "Sealed Vault",
      );
      await player
        .getByTestId("lore-graph-filters")
        .getByRole("button", { name: "member of" })
        .click();
      await expect(list.getByTestId("lore-graph-edge")).toHaveCount(1);
      await player.getByRole("button", { name: "Clear all" }).click();
      await expect(list.getByTestId("lore-graph-edge")).toHaveCount(3);
    });

    await test.step("an open graph hears of a new relationship", async () => {
      await relate(page, {
        sourceEntryId: order,
        targetEntryId: wren,
        type: "ally_of",
      });
      await expect(
        player.getByTestId("lore-graph-list").getByTestId("lore-graph-edge"),
      ).toHaveCount(4, { timeout: 15_000 });
    });

    await test.step("a world type made, renamed, retired and moved", async () => {
      await page.goto(`/world/${worldId}/lore`);
      const types = page.getByTestId("lore-relationship-types");
      await types.locator("summary").click();
      await types
        .getByLabel("How it reads from the first entry")
        .fill("sworn to");
      await types
        .getByLabel("How it reads from the second entry")
        .fill("holds the oath of");
      await types.getByRole("button", { name: "Add" }).click();
      await expect(types.getByTestId("lore-relationship-type")).toHaveCount(1);
      const sworn = await must<{
        worldLoreRelationshipTypes: { key: string; forward: string }[];
      }>(
        page,
        `query ($worldId: UUID!) { worldLoreRelationshipTypes(worldId: $worldId) { key forward } }`,
        { worldId },
      );
      const key = sworn.worldLoreRelationshipTypes.find(
        (t) => t.forward === "sworn to",
      )!.key;
      await relate(page, {
        sourceEntryId: wren,
        targetEntryId: order,
        type: key,
      });

      // Two prompts, one after the other: each answer in its turn.
      const answers = ["bound to", "holds the bond of"];
      const answer = (d: import("@playwright/test").Dialog) => {
        const next = answers.shift();
        if (answers.length === 0) page.off("dialog", answer);
        void d.accept(next);
      };
      page.on("dialog", answer);
      await types.getByRole("button", { name: "Rename" }).click();
      await expect(types).toContainText("bound to / holds the bond of");
      await types.getByRole("button", { name: "Retire" }).click();
      await expect(types).toContainText("Retired");
      await types
        .getByLabel("Move bound to relationships to")
        .selectOption({ label: "serves" });
      await types.getByRole("button", { name: "Delete bound to" }).click();
      await expect(types.getByTestId("lore-relationship-type")).toHaveCount(0);
      await page.goto(`/world/${worldId}/lore/${wren}/view`);
      await expect(page.getByTestId("lore-relationships")).toContainText(
        "serves",
      );
    });

    await test.step("deleting an entry takes its relationships", async () => {
      await must(
        page,
        `mutation ($id: UUID!) { deleteLoreEntry(loreEntryId: $id) }`,
        { id: wren },
      );
      await page.goto(`/world/${worldId}/lore/graph`);
      await expect(page.getByTestId("lore-graph")).not.toContainText("Wren");
    });
    await player.close();
  });
});
