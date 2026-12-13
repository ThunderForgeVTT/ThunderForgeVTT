import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 3: the Game
 * Master marks progress. Steps are cleared, failed and reopened; a hidden
 * step cleared is shown to players and one failed stays hidden unless the
 * Game Master says otherwise; completing leaves optional steps as they
 * are; a player can settle nothing.
 */

type Gql<T> = { data?: T; errors?: { message: string }[] };

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<Gql<T>>(page, query, variables);
  expect(result.errors, JSON.stringify(result.errors)).toBeUndefined();
  return result.data as T;
}

test.describe("objectives: progress", () => {
  test("the Game Master settles steps and objectives; players follow and cannot", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Progress ${suffix}`,
    );
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjp",
    );
    try {
      const { createObjective } = await must<{
        createObjective: { id: string };
      }>(
        page,
        `mutation ($w: UUID!) { createObjective(worldId: $w, input: { title: "Clear the chapel" }) { id } }`,
        { w: worldId },
      );
      const objective = createObjective.id;
      const add = async (input: Record<string, unknown>) => {
        const { addObjectiveTask } = await must<{
          addObjectiveTask: { tasks: { id: string; title: string }[] };
        }>(
          page,
          `mutation ($o: UUID!, $input: ObjectiveTaskInput!) { addObjectiveTask(objectiveId: $o, input: $input) { tasks { id title } } }`,
          { o: objective, input },
        );
        return addObjectiveTask.tasks.find((t) => t.title === input.title)!.id;
      };
      const relic = await add({ title: "Find the relic" });
      const priest = await add({ title: "Spare the priest", optional: true });
      const curse = await add({ title: "Lift the curse", hidden: true });
      const secret = await add({ title: "Read the warding", hidden: true });
      await must(
        page,
        `mutation ($w: UUID!, $id: UUID!) { reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id } }`,
        { w: worldId, id: objective },
      );

      await test.step("a player can settle nothing", async () => {
        const refused = await graphql<Gql<unknown>>(
          player,
          `
            mutation ($t: UUID!) {
              settleObjectiveTask(taskId: $t, status: CLEARED) {
                id
              }
            }
          `,
          { t: relic },
        );
        expect(refused.errors?.[0]?.message).toContain("Game Master");
        await player.goto(`/world/${worldId}/objectives/${objective}`);
        await expect(player.getByTestId("objective-title")).toHaveText(
          "Clear the chapel",
          { timeout: 20_000 },
        );
        await expect(player.getByTestId("objective-task-clear")).toHaveCount(0);
      });

      await test.step("the Game Master clears a step, and the player sees it done without a reload", async () => {
        await page.goto(`/world/${worldId}/objectives/${objective}`);
        await page
          .getByTestId(`objective-task-${relic}`)
          .getByTestId("objective-task-clear")
          .click();
        await expect(
          page.getByTestId(`objective-task-${relic}`),
        ).toHaveAttribute("data-status", "CLEARED", { timeout: 15_000 });
        await expect(
          player.getByTestId(`objective-task-${relic}`),
        ).toHaveAttribute("data-status", "CLEARED", { timeout: 20_000 });
        await expect(player.getByTestId("objective-progress")).toHaveText(
          "1 of 1 done",
        );
      });

      await test.step("a hidden step cleared is shown; one failed stays hidden; reopened, it is open again", async () => {
        await page
          .getByTestId(`objective-task-${curse}`)
          .getByTestId("objective-task-clear")
          .click();
        await page
          .getByTestId(`objective-task-${secret}`)
          .getByTestId("objective-task-fail")
          .click();
        await expect(
          player.getByTestId(`objective-task-${curse}`),
        ).toHaveAttribute("data-status", "CLEARED", { timeout: 20_000 });
        await expect(
          player.getByTestId(`objective-task-${secret}`),
        ).toHaveCount(0);

        await page
          .getByTestId(`objective-task-${relic}`)
          .getByTestId("objective-task-reopen")
          .click();
        await expect(
          player.getByTestId(`objective-task-${relic}`),
        ).toHaveAttribute("data-status", "OPEN", { timeout: 20_000 });
      });

      await test.step("completing leaves the optional step open; reopening the objective is possible", async () => {
        await page.getByTestId("objective-complete").click();
        await expect(page.getByTestId("objective-status")).toHaveText(
          "Completed",
          { timeout: 15_000 },
        );
        await expect(
          page.getByTestId(`objective-task-${priest}`),
        ).toHaveAttribute("data-status", "OPEN");
        await expect(player.getByTestId("objective-status")).toHaveText(
          "Completed",
          { timeout: 20_000 },
        );
        await page.getByTestId("objective-reopen").click();
        await expect(page.getByTestId("objective-status")).toHaveText(
          "Active",
          { timeout: 15_000 },
        );
      });
    } finally {
      await player.context().close();
    }
  });
});
