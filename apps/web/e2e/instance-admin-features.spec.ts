import { expect, test, type Page } from "./fixtures/test";
import {
  openAdminPage,
  readSetting,
  writeSettingOrThrow,
} from "./fixtures/admin";
import { freshCredentials, graphql, register } from "./fixtures/helpers";

/**
 * Spec 115 US2 (quickstart scenario 2): a feature switched off takes its
 * admin section with it, its old address lands on its card, its records stay
 * reachable, and switching it on brings back the limits it had. The switch
 * is also where its settings are, and works from the keyboard alone.
 */

const FLAG = "feature.image_generation";
const LIMIT = "imagegen.daily_per_user";

let admin: Page;
let flagBefore: string | null = null;
let limitBefore: string | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  admin = await openAdminPage(browser);
  const flag = await readSetting(admin, FLAG);
  test.skip(
    flag.source === "ENVIRONMENT",
    `${FLAG} is fixed by the environment`,
  );
  flagBefore = flag.value;
  limitBefore = (await readSetting(admin, LIMIT)).value;
  await writeSettingOrThrow(admin, FLAG, "true");
  await writeSettingOrThrow(admin, LIMIT, "11");
});

test.afterAll(async () => {
  if (admin) {
    await writeSettingOrThrow(admin, LIMIT, limitBefore);
    await writeSettingOrThrow(admin, FLAG, flagBefore);
    await admin.context().close();
  }
});

test("off hides the section, its address lands on the card, records stay", async () => {
  await admin.goto("/admin/features");
  const card = admin.getByTestId("feature-card-image-generation");
  await expect(card).toBeVisible({ timeout: 20_000 });
  await card.getByTestId("feature-switch-image-generation-toggle").click();
  const confirm = card.getByTestId("feature-switch-image-generation-confirm");
  await expect(confirm).toBeVisible();
  await card.getByTestId("feature-switch-image-generation-apply").click();
  await expect(
    card.getByTestId("feature-switch-image-generation"),
  ).toHaveAttribute("data-state", "off", { timeout: 20_000 });

  await expect(admin.getByTestId("admin-nav-image-generation")).toHaveCount(0);
  await admin.goto("/admin/image-generation");
  await expect(admin).toHaveURL(/\/admin\/features\?off=image-generation/, {
    timeout: 20_000,
  });
  await expect(admin.getByTestId("feature-off-notice")).toBeVisible();

  // FR-016: records a duty requires are reachable while it is off.
  await admin.getByTestId("feature-records-image-generation").click();
  await expect(
    admin.getByTestId("feature-card-image-generation"),
  ).toContainText(/generat/i);
});

test("on again, from the keyboard, brings back the limit it had", async () => {
  await admin.goto("/admin/features");
  const toggle = admin.getByTestId("feature-switch-image-generation-toggle");
  await expect(toggle).toBeVisible({ timeout: 20_000 });
  await toggle.focus();
  await admin.keyboard.press("Enter");
  // The confirm's own button takes focus; Enter applies.
  await expect(
    admin.getByTestId("feature-switch-image-generation-apply"),
  ).toBeFocused();
  await admin.keyboard.press("Enter");
  await expect(
    admin.getByTestId("feature-switch-image-generation"),
  ).toHaveAttribute("data-state", "on", { timeout: 20_000 });

  await admin.getByTestId("admin-nav-image-generation").first().click();
  await expect(admin.getByTestId(`setup-setting-${LIMIT}`)).toHaveValue("11", {
    timeout: 20_000,
  });
  // FR-017a: the switch is also beside the settings it governs.
  await expect(
    admin
      .getByTestId("stream-section-image-generation")
      .getByTestId("feature-switch-image-generation"),
  ).toBeVisible();
});

test("a member is refused the feature cards and the bulk write", async ({
  page,
}) => {
  await register(page, freshCredentials("e2eadminfeat"));
  const read = await graphql<{ errors?: { message: string }[] }>(
    page,
    "query { adminFeatures { id } }",
    {},
  );
  expect(read.errors?.[0]?.message).toContain("Admin privileges required");
  const write = await graphql<{ errors?: { message: string }[] }>(
    page,
    `mutation { applyInstanceSettings(changes: [{ key: "${FLAG}", value: "false" }]) { applied } }`,
    {},
  );
  expect(write.errors?.[0]?.message).toContain("Admin privileges required");
});
