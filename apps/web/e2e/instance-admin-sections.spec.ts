import { expect, test, type Page } from "./fixtures/test";
import {
  openAdminPage,
  readSetting,
  writeSettingOrThrow,
} from "./fixtures/admin";

/**
 * Spec 115 US3: settings live in small sections, one per job.
 *
 * Every old address lands on content (SC-007), an old `?group=` link lands
 * on the section that group lives in, the daily picture limit is found and
 * saved where image generation is set up (the owner's report), All settings
 * filters, and a phone never scrolls sideways.
 */

const LIMIT = "imagegen.daily_per_user";
const FLAG = "feature.image_generation";

let admin: Page;
let limitBefore: string | null = null;
let flagBefore: string | null = null;
let mailBefore: string | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  admin = await openAdminPage(browser);
  limitBefore = (await readSetting(admin, LIMIT)).value;
  const flag = await readSetting(admin, FLAG);
  flagBefore = flag.value;
  test.skip(
    flag.source === "ENVIRONMENT",
    `${FLAG} is fixed by the environment`,
  );
  // The section is owned by the image generation feature; on, it shows.
  await writeSettingOrThrow(admin, FLAG, "true");
  mailBefore = (await readSetting(admin, "mail.enabled")).value;
  await writeSettingOrThrow(admin, "mail.enabled", "true");
});

test.afterAll(async () => {
  if (admin) {
    await writeSettingOrThrow(admin, LIMIT, limitBefore);
    await writeSettingOrThrow(admin, FLAG, flagBefore);
    await writeSettingOrThrow(admin, "mail.enabled", mailBefore);
    await admin.context().close();
  }
});

test("every old address lands on content", async () => {
  for (const [old, lands, content] of [
    ["/admin/configuration", /\/admin\/sign-in/, "stream-section-sign-in"],
    ["/admin/instance", /\/admin\/all-settings/, "instance-settings-panel"],
    ["/admin/readiness", /\/admin(#readiness)?$/, "readiness-panel"],
    ["/admin/security", /\/admin\/sign-in/, "stream-section-sign-in"],
    ["/admin/access", /\/admin\/sign-in/, "stream-section-sign-in"],
    ["/admin/oauth", /\/admin\/sign-in/, "stream-section-sign-in"],
    ["/admin/system", /\/admin\/sign-in/, "stream-section-sign-in"],
    ["/admin/analytics", /\/admin$/, "admin-overview"],
    ["/admin/welcome", /\/admin$/, "admin-overview"],
    ["/admin/settings", /\/admin$/, "admin-overview"],
    ["/admin/mail", /\/admin\/mail$/, "mail-panel"],
  ] as const) {
    await admin.goto(old);
    await expect(admin, old).toHaveURL(lands, { timeout: 20_000 });
    await expect(admin.getByTestId(content), old).toBeVisible({
      timeout: 20_000,
    });
  }
});

test("an old group link lands on the section the group lives in", async () => {
  await admin.goto("/admin/instance?group=image-generation");
  await expect(admin).toHaveURL(
    /\/admin\/image-generation#group-image-generation$/,
    {
      timeout: 20_000,
    },
  );
  await expect(
    admin.getByTestId("settings-group-Image generation"),
  ).toBeVisible();
});

test("the daily picture limit is found and saved in Image generation", async () => {
  await admin.goto("/admin");
  await admin.getByTestId("admin-nav-image-generation").first().click();
  await expect(admin).toHaveURL(/\/admin\/image-generation$/);
  const field = admin.getByTestId(`setup-setting-${LIMIT}`);
  await expect(field).toBeVisible({ timeout: 20_000 });
  await field.fill("7");
  await admin.getByTestId(`instance-setting-save-${LIMIT}`).click();
  await expect(admin.getByTestId(`instance-setting-${LIMIT}`)).toContainText(
    "Saved.",
    { timeout: 20_000 },
  );
  expect((await readSetting(admin, LIMIT)).value).toBe("7");
});

test("All settings filters by source, and links each setting to its home", async () => {
  await admin.goto("/admin/all-settings");
  const panel = admin.getByTestId("instance-settings-panel");
  await expect(panel).toBeVisible({ timeout: 20_000 });
  await admin
    .getByTestId("all-settings-source-filter")
    .selectOption("INSTANCE");
  await expect(admin.getByTestId(`instance-setting-${LIMIT}`)).toBeVisible();
  const rows = panel.locator('[data-testid^="instance-setting-"][data-source]');
  for (const source of await rows.evaluateAll((els) =>
    els.map((el) => el.getAttribute("data-source")),
  )) {
    expect(source).toBe("INSTANCE");
  }
  await expect(admin.getByTestId(`all-settings-home-${LIMIT}`)).toHaveAttribute(
    "href",
    `/admin/image-generation#setting-${LIMIT}`,
  );
});

test("at 390 px no admin section scrolls sideways", async () => {
  await admin.setViewportSize({ width: 390, height: 844 });
  for (const path of [
    "/admin",
    "/admin/features",
    "/admin/sign-in",
    "/admin/all-settings",
  ]) {
    await admin.goto(path);
    await expect(admin.locator("main")).toBeVisible({ timeout: 20_000 });
    const overflow = await admin.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(overflow, path).toBeLessThanOrEqual(0);
  }
  await admin.setViewportSize({ width: 1280, height: 900 });
});
