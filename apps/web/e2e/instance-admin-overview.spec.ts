import { expect, test, type Page } from "./fixtures/test";
import { openAdminPage } from "./fixtures/admin";
import { freshCredentials, graphql, register } from "./fixtures/helpers";

/**
 * Spec 115 US1 (quickstart scenario 1): the overview says what needs the
 * administrator, then whether each part is working, then usage, in that
 * order on a desktop and on a phone.
 */

let admin: Page;

test.beforeAll(async ({ browser }) => {
  admin = await openAdminPage(browser);
});

test.afterAll(async () => {
  await admin?.context().close();
});

for (const width of [1280, 390]) {
  test(`needs attention, health, then usage, at ${width} px`, async () => {
    await admin.setViewportSize({ width, height: 900 });
    await admin.goto("/admin");
    const overview = admin.getByTestId("admin-overview");
    await expect(overview).toBeVisible({ timeout: 20_000 });

    // This harness sets no mail server, so mail is something to attend to.
    const attention = overview.getByTestId("attention-list");
    await expect(attention).toBeVisible({ timeout: 20_000 });
    await expect(
      attention.getByTestId("attention-CAPABILITY_GAP").first(),
    ).toBeVisible();

    const health = overview.getByTestId("health-list");
    await expect(health.getByTestId("health-DATABASE")).toHaveAttribute(
      "data-state",
      "OK",
      { timeout: 20_000 },
    );
    // State in words, not colour alone.
    await expect(health.getByTestId("health-DATABASE")).toContainText(
      "Working",
    );
    await expect(health.getByTestId("health-TELEMETRY")).toHaveAttribute(
      "data-state",
      "OFF",
    );

    const top = async (id: string) =>
      (await overview.getByTestId(id).boundingBox())?.y ?? Number.NaN;
    const usage = (
      await overview.getByRole("heading", { name: "Usage" }).boundingBox()
    )?.y;
    expect(await top("attention-list")).toBeLessThan(await top("health-list"));
    expect(await top("health-list")).toBeLessThan(usage ?? Number.NaN);
  });
}

test("a member is refused attention and health", async ({ page }) => {
  await register(page, freshCredentials("e2eadminov"));
  for (const query of [
    "{ adminAttention { kind } }",
    "{ adminHealth { part } }",
  ]) {
    const result = await graphql<{ errors?: { message: string }[] }>(
      page,
      `query ${query}`,
      {},
    );
    expect(result.errors?.[0]?.message, query).toContain(
      "Admin privileges required",
    );
  }
});
