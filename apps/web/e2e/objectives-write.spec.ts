import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 1: the Game
 * Master writes objectives with steps, orders and tags them, and finds them
 * again by status, tag and words. A player sees none of it until it is
 * shown, and every write of theirs is refused.
 */

type Gql<T> = { data?: T; errors?: { message: string }[] };

test.describe("objectives: write", () => {
  test("the Game Master writes and organises objectives; a player sees none of it", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives ${suffix}`,
    );
    const player: Page = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjw",
    );
    try {
      await test.step("the Game Master writes an objective from the list", async () => {
        await page.goto(`/world/${worldId}/objectives`);
        await expect(page.getByTestId("objectives-empty")).toBeVisible({
          timeout: 20_000,
        });
        await page
          .getByTestId("objective-new-title")
          .fill("Clear the chapel of ghouls");
        await page.getByTestId("objective-new-create").click();
        await expect(page.getByTestId("objective-title")).toHaveText(
          "Clear the chapel of ghouls",
          { timeout: 20_000 },
        );
      });

      await test.step("gives it words, tags and steps, one optional and one hidden", async () => {
        await page.getByTestId("objective-edit").click();
        await page
          .getByTestId("objective-edit-body")
          .fill("The ghouls came up from the crypt.");
        await page
          .getByTestId("objective-edit-tags")
          .fill("Main story, hollowmere");
        await page.getByTestId("objective-edit-save").click();
        await expect(page.getByTestId("objective-body")).toContainText(
          "came up from the crypt",
          { timeout: 15_000 },
        );
        await expect(page.getByText("#main story")).toBeVisible();

        const add = async (title: string, flag?: "optional" | "hidden") => {
          await page.getByTestId("objective-task-new-title").fill(title);
          if (flag) {
            await page.getByTestId(`objective-task-new-${flag}`).click();
          }
          await page.getByTestId("objective-task-add").click();
          await expect(
            page
              .getByTestId("objective-tasks")
              .getByText(title, { exact: true }),
          ).toBeVisible({ timeout: 15_000 });
        };
        await add("Find the relic");
        await add("Spare the priest", "optional");
        await add("Lift the curse", "hidden");
        await expect(page.getByTestId("objective-progress")).toHaveText(
          "0 of 2 done",
        );
      });

      await test.step("a second objective, then the order and the filters", async () => {
        await page.goto(`/world/${worldId}/objectives`);
        await page
          .getByTestId("objective-new-title")
          .fill("Escort the caravan");
        await page.getByTestId("objective-new-create").click();
        await expect(page.getByTestId("objective-title")).toHaveText(
          "Escort the caravan",
          { timeout: 20_000 },
        );
        await page.goto(`/world/${worldId}/objectives`);
        const titles = page.getByTestId("objective-row-title");
        await expect(titles).toHaveText([
          "Clear the chapel of ghouls",
          "Escort the caravan",
        ]);
        await page
          .getByRole("button", { name: "Move Escort the caravan up" })
          .click();
        await expect(titles).toHaveText([
          "Escort the caravan",
          "Clear the chapel of ghouls",
        ]);
        await page.reload();
        await expect(titles).toHaveText([
          "Escort the caravan",
          "Clear the chapel of ghouls",
        ]);

        await page
          .getByTestId("objectives-tag-filter")
          .selectOption("hollowmere");
        await expect(titles).toHaveText(["Clear the chapel of ghouls"]);
        await page.getByTestId("objectives-tag-filter").selectOption("");
        await page.getByTestId("objectives-search").fill("crypt");
        await expect(titles).toHaveText(["Clear the chapel of ghouls"]);
        await page.getByTestId("objectives-search").fill("");
        await page
          .getByTestId("objectives-status-filter")
          .selectOption("COMPLETED");
        await expect(page.getByTestId("objectives-empty")).toHaveText(
          "No objective matches.",
        );
      });

      await test.step("the player sees no objective, and cannot write one", async () => {
        await player.goto(`/world/${worldId}/objectives`);
        await expect(player.getByTestId("objectives-empty")).toHaveText(
          "Nothing has been shared with you yet.",
          { timeout: 20_000 },
        );
        await expect(player.getByTestId("objective-new")).toHaveCount(0);

        const { data } = await graphql<Gql<{ objectiveTags: string[] }>>(
          player,
          `
            query ($w: UUID!) {
              objectiveTags(worldId: $w)
            }
          `,
          { w: worldId },
        );
        expect(data?.objectiveTags).toEqual([]);

        const refused = await graphql<Gql<unknown>>(
          player,
          `
            mutation ($w: UUID!) {
              createObjective(worldId: $w, input: { title: "Mine" }) {
                id
              }
            }
          `,
          { w: worldId },
        );
        expect(refused.errors?.[0]?.message).toContain("Game Master");
      });
    } finally {
      await player.context().close();
    }
  });
});
