import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import { freshCredentials, register } from "./fixtures/helpers";
import {
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 112 US4: connecting a local AI suite from the profile, seeing it
 * connected, and revoking it.
 */

let restore: (() => Promise<void>) | null = null;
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
});

test.afterAll(async () => {
  await stopWorker(worker);
  if (restore) await restore();
});

test("connect a generator, see it connected, revoke it", async ({
  page,
  baseURL,
}) => {
  await register(page, freshCredentials("e2elocalai"));
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  // Spec 114: the old address lands on the Connections page's section.
  await page.goto("/settings/local-ai");
  await expect(page).toHaveURL(/\/settings\/connections#local-ai$/);
  await expect(page.getByTestId("local-ai-none")).toBeVisible();

  await page.getByTestId("local-ai-key-name").fill("desktop");
  await page.getByTestId("local-ai-key-create").click();
  const secret = (
    await page.getByTestId("local-ai-key-secret-value").textContent()
  )?.trim();
  expect(secret).toMatch(/^tfai_/);

  const card = page.getByTestId("local-ai-key");
  await expect(card).toHaveAttribute("data-connected", "false");

  worker = startWorker(baseURL!, secret!);
  await expect(card).toHaveAttribute("data-connected", "true", {
    timeout: 20_000,
  });
  await expect(page.getByTestId("local-ai-key-state")).toContainText(
    "Test generator",
  );

  // The secret is never shown again.
  await page.reload();
  await expect(page.getByTestId("local-ai-key-secret")).toHaveCount(0);

  page.once("dialog", (d) => void d.accept());
  // Named for what it disconnects (spec 114 FR-011).
  await page.getByRole("button", { name: "Disconnect desktop" }).click();
  await expect(page.getByTestId("local-ai-none")).toBeVisible();
  // A revoked key is refused: the worker stops on its own.
  await expect.poll(() => worker?.exitCode, { timeout: 30_000 }).not.toBeNull();
});
