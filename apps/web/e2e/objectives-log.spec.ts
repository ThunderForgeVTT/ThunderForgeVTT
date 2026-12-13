import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 5: the log of
 * what happened. The Game Master reads every step; a player reads the
 * steps of what they were shown, never what was written or withdrawn, and
 * nothing of an objective still hidden from them.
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

async function objective(page: Page, worldId: string, title: string) {
  const { createObjective } = await must<{ createObjective: { id: string } }>(
    page,
    `mutation ($w: UUID!, $t: String!) { createObjective(worldId: $w, input: { title: $t }) { id } }`,
    { w: worldId, t: title },
  );
  return createObjective.id;
}

test.describe("objectives: log", () => {
  test("the Game Master reads every step; a player reads what they were shown", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Log ${suffix}`,
    );
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjl",
    );
    try {
      const chapel = await objective(page, worldId, "Clear the chapel");
      await objective(page, worldId, "The abbot's secret");
      await must(
        page,
        `mutation ($w: UUID!, $id: UUID!) { reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id } }`,
        { w: worldId, id: chapel },
      );
      await must(
        page,
        `mutation ($o: UUID!) { setObjectiveStatus(objectiveId: $o, status: COMPLETED) { id } }`,
        { o: chapel },
      );

      await test.step("the Game Master's log has every step, newest first", async () => {
        await page.goto(`/world/${worldId}/objectives/log`);
        const log = page.getByTestId("objective-log");
        await expect(log.locator("li")).toHaveCount(4, { timeout: 20_000 });
        await expect(log.locator("li").first()).toContainText(
          "completed Clear the chapel",
        );
        await expect(page.getByTestId("objective-log-written")).toHaveCount(2);
      });

      await test.step("a player reads the showing and the completion, nothing written and nothing hidden", async () => {
        await player.goto(`/world/${worldId}/objectives/log`);
        const log = player.getByTestId("objective-log");
        await expect(log.locator("li")).toHaveCount(2, { timeout: 20_000 });
        await expect(player.getByTestId("objective-log-written")).toHaveCount(
          0,
        );
        await expect(log).not.toContainText("abbot");
        const { objectiveLog } = await must<{
          objectiveLog: { entries: { action: string }[] };
        }>(
          player,
          `query ($w: UUID!) { objectiveLog(worldId: $w) { entries { action } } }`,
          { w: worldId },
        );
        expect(objectiveLog.entries.map((e) => e.action)).toEqual([
          "COMPLETED",
          "SHOWN",
        ]);
      });

      await test.step("an objective's page carries its own history", async () => {
        await page.goto(`/world/${worldId}/objectives/${chapel}`);
        await expect(
          page.getByTestId("objective-log").locator("li"),
        ).toHaveCount(3, { timeout: 20_000 });
      });
    } finally {
      await player.context().close();
    }
  });
});
