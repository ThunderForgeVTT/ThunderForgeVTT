import type { ChildProcess } from "node:child_process";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 124 US5: a player reports a Game Master's generated lore cover from
 * its "Generated" mark. The administrator's panel shows counts and the
 * report, never a description until the record is opened from the report;
 * then the Game Master's standing page says their description was read.
 */

let restore: (() => Promise<void>) | null = null;
let admin: Page | null = null;
let worker: ChildProcess | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  test.skip(
    !workerBuilt(),
    `build the worker first: cargo build -p thunderforge-local-ai (${workerBinary()})`,
  );
  const on = await flagOnForSpec(browser);
  test.skip(on.fixed, "feature.image_generation is fixed by the environment");
  restore = on.restore;
  admin = on.admin;
});

test.afterAll(async () => {
  await stopWorker(worker);
  if (restore) await restore();
});

test("a reported picture's description opens only from its report, and its maker is told", async ({
  page,
  browser,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Reported Lore");
  const created = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    {
      input: { worldId, title: "The Hollow King", content: "He waits." },
    },
  );
  const entryId = created.data.createLoreEntry.id;
  const key = await createKey(page, "e2e report desktop");
  worker = startWorker(baseURL!, key);

  await page.goto(`/world/${worldId}/lore/${entryId}/edit`);
  const generate = page.getByTestId("generate-image-lore_entry-cover");
  await expect(generate).toBeEnabled({ timeout: 30_000 });
  await generate.click();
  const dialog = page.getByTestId("generate-image-dialog");
  const description = "a hollow crown on a stone throne";
  await dialog.getByTestId("generate-image-prompt").fill(description);
  await dialog.getByTestId("generate-image-submit").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();

  // The player reports it from the mark.
  const player = await inviteAndJoinAsPlayer(browser, page, worldId);
  await player.goto(`/world/${worldId}/lore/${entryId}/view`);
  await expect(player.getByTestId("lore-view-cover-generated")).toBeVisible({
    timeout: 15_000,
  });
  await player.getByTestId("lore-view-cover-generated-report").click();
  const report = player.getByTestId("lore-view-cover-generated-report-dialog");
  await expect(report).toBeVisible();
  const reason = "It frightened my players' children";
  await report
    .getByTestId("lore-view-cover-generated-report-reason")
    .fill(reason);
  await report.getByTestId("lore-view-cover-generated-report-submit").click();
  await expect(
    report.getByTestId("lore-view-cover-generated-report-sent"),
  ).toBeVisible();
  await player.context().close();

  // The administrator: counts and the report, no description yet.
  const panel = admin!;
  await panel.goto("/admin/image-generation");
  const section = panel.getByTestId("admin-image-generation");
  await expect(section).toBeVisible({ timeout: 20_000 });
  const item = section
    .getByTestId("admin-picture-report")
    .filter({ hasText: reason });
  await expect(item).toBeVisible({ timeout: 20_000 });
  await expect(section).not.toContainText(description);
  await item.getByTestId("admin-picture-report-open").click();
  await expect(item).toContainText("will be told");
  await item.getByTestId("admin-picture-report-open-confirm").click();
  await expect(
    item.getByTestId("admin-image-generation-record-prompt"),
  ).toHaveText(description);

  // The Game Master is told.
  await page.goto("/settings/standing");
  const told = page
    .getByTestId("standing-notice")
    .and(page.locator('[data-kind="prompt_viewed"]'));
  await expect(told).toBeVisible({ timeout: 20_000 });
  await expect(told).toContainText("Reported Lore");

  // Closing the report leaves nothing to open.
  await item.getByTestId("admin-picture-report-close").click();
  await expect(
    section.getByTestId("admin-picture-report").filter({ hasText: reason }),
  ).toHaveCount(0, { timeout: 20_000 });
});
