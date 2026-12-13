import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  clickPlay,
  graphql,
  inviteAndJoinAsPlayer,
  openDockTab,
  registerAndCreateWorld,
  seatPlayer,
  uniqueSuffix,
} from "./fixtures/helpers";
import { waitForPlayView } from "./fixtures/rolls";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 2: the party sees
 * its objectives. Shown to the party, an objective reaches every player's
 * play dock and home without a reload, its hidden step absent; a step shown
 * to one character reaches that player alone; withdrawn, it is gone.
 */

type Gql<T> = { data?: T; errors?: unknown[] };

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<Gql<T>>(page, query, variables);
  expect(result.errors, JSON.stringify(result.errors)).toBeUndefined();
  return result.data as T;
}

async function myCharacter(page: Page, worldId: string): Promise<string> {
  const { myCharacters } = await must<{ myCharacters: { id: string }[] }>(
    page,
    `query ($w: UUID!) { myCharacters(worldId: $w) { id } }`,
    { w: worldId },
  );
  expect(myCharacters.length).toBeGreaterThan(0);
  return myCharacters[0].id;
}

test.describe("objectives: show", () => {
  test("a shown objective reaches the party in play and at home, its hidden step for one character only", async ({
    page,
    browser,
  }) => {
    test.setTimeout(300_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Show ${suffix}`,
    );
    const wren = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjsw",
    );
    const bram = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjsb",
    );
    try {
      await seatPlayer(page, wren, worldId, "Wren");
      await seatPlayer(page, bram, worldId, "Bram");
      const wrenId = await myCharacter(wren, worldId);

      const { createObjective } = await must<{
        createObjective: { id: string };
      }>(
        page,
        `mutation ($w: UUID!) { createObjective(worldId: $w, input: { title: "Clear the chapel" }) { id } }`,
        { w: worldId },
      );
      const objective = createObjective.id;
      await must(
        page,
        `mutation ($o: UUID!) { addObjectiveTask(objectiveId: $o, input: { title: "Find the relic" }) { id } }`,
        { o: objective },
      );
      const { addObjectiveTask } = await must<{
        addObjectiveTask: { tasks: { id: string; title: string }[] };
      }>(
        page,
        `mutation ($o: UUID!) { addObjectiveTask(objectiveId: $o, input: { title: "Lift the curse", hidden: true }) { tasks { id title } } }`,
        { o: objective },
      );
      const hidden = addObjectiveTask.tasks.find(
        (t) => t.title === "Lift the curse",
      )!.id;

      await test.step("before it is shown, the players' dock holds nothing", async () => {
        await clickPlay(page);
        await wren.goto(`/world/${worldId}/play`);
        await bram.goto(`/world/${worldId}/play`);
        await Promise.all([waitForPlayView(wren), waitForPlayView(bram)]);
        for (const player of [wren, bram]) {
          await openDockTab(player, "objectives");
          await expect(player.getByTestId("objectives-panel")).toContainText(
            "Nothing has been shared with you yet.",
            { timeout: 20_000 },
          );
        }
      });

      await test.step("the Game Master shows it to the party; both docks follow without a reload", async () => {
        await page.goto(`/world/${worldId}/objectives/${objective}`);
        const control = page
          .getByTestId("objective-reveal")
          .getByTestId("reveal-control");
        await control.getByTestId("reveal-party").click();
        await expect(control.getByTestId("reveal-chip-party")).toBeVisible({
          timeout: 15_000,
        });
        for (const player of [wren, bram]) {
          const card = player.getByTestId(`objectives-panel-${objective}`);
          await expect(card).toContainText("Clear the chapel", {
            timeout: 20_000,
          });
          await expect(card).toContainText("Find the relic");
          await expect(card).not.toContainText("Lift the curse");
        }
      });

      await test.step("the hidden step, shown to Wren alone, reaches only her", async () => {
        const row = page.getByTestId(`objective-task-${hidden}`);
        await row.getByTestId("objective-task-reveal-toggle").click();
        const control = row.getByTestId("reveal-control");
        await control.getByTestId("reveal-some").click();
        await control.getByTestId(`reveal-pick-${wrenId}`).check();
        await control.getByTestId("reveal-some-confirm").click();
        await expect(control.getByTestId(`reveal-chip-${wrenId}`)).toBeVisible({
          timeout: 15_000,
        });

        await expect(
          wren.getByTestId(`objectives-panel-task-${hidden}`),
        ).toContainText("only you", { timeout: 20_000 });
        await expect(
          bram.getByTestId(`objectives-panel-task-${hidden}`),
        ).toHaveCount(0);
      });

      await test.step("the players' homes list it too", async () => {
        await bram.goto(`/world/${worldId}`);
        await expect(bram.getByTestId("objectives-section-list")).toContainText(
          "Clear the chapel",
          { timeout: 20_000 },
        );
        await bram.goto(`/world/${worldId}/objectives/${objective}`);
        await expect(bram.getByTestId("objective-tasks")).not.toContainText(
          "Lift the curse",
          { timeout: 20_000 },
        );
      });

      await test.step("withdrawn from the party, it is gone again", async () => {
        await page
          .getByTestId("objective-reveal")
          .getByTestId("reveal-withdraw-party")
          .click();
        await expect(
          wren.getByTestId(`objectives-panel-${objective}`),
        ).toHaveCount(0, { timeout: 20_000 });
        await bram.goto(`/world/${worldId}/objectives/${objective}`);
        await expect(bram.getByTestId("objective-not-found")).toBeVisible({
          timeout: 20_000,
        });
      });
    } finally {
      await wren.context().close();
      await bram.context().close();
    }
  });
});
