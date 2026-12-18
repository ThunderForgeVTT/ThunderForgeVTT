import { expect, test, type Page } from "./fixtures/test";
import {
  openAdminPage,
  readSetting,
  writeSettingOrThrow,
} from "./fixtures/admin";
import { graphql } from "./fixtures/helpers";
import {
  clearInbox,
  mailpitSmtpPort,
  waitForMessage,
} from "./fixtures/mailpit";

/**
 * Spec 115 US4 (quickstart scenario 4): guided mail. Pick a preset, point it
 * at the stack's own Mailpit, test it before anything is saved, review, and
 * Apply: one change set, and the mail gap leaves the overview. A failing
 * test says why, and leaving part-way writes nothing.
 *
 * The failing case uses a closed port rather than a wrong password: Mailpit
 * accepts any credentials, so a wrong one would not fail. Either way the
 * point is the same, a readable reason and nothing written.
 */

test.describe.configure({ mode: "serial" });

const MAIL_KEYS = [
  "mail.enabled",
  "mail.host",
  "mail.port",
  "mail.security",
  "mail.username",
  "mail.password",
  "mail.from_address",
  "mail.from_name",
] as const;

const FROM_ADDRESS = "guided@thunderforge-e2e.example.org";
const RECIPIENT = "guided-operator@thunderforge-e2e.example.org";
const WRONG_PASSWORD = "guided-wrong-password-41c9";
const CLOSED_PORT = "65533";

let admin: Page;
const original: Record<string, string | null> = {};

test.beforeAll(async ({ browser }) => {
  admin = await openAdminPage(browser);
  for (const key of MAIL_KEYS) {
    const setting = await readSetting(admin, key);
    test.skip(
      setting.source === "ENVIRONMENT",
      `${key} is fixed by the environment`,
    );
    original[key] = setting.value;
  }
  // Mail off and unconfigured: the gap the overview should report.
  await writeSettingOrThrow(admin, "mail.enabled", "false");
  for (const key of ["mail.host", "mail.from_address", "mail.username"]) {
    await writeSettingOrThrow(admin, key, null);
  }
});

test.afterAll(async () => {
  if (!admin) return;
  for (const key of MAIL_KEYS) {
    if (key === "mail.password") {
      await writeSettingOrThrow(admin, key, null);
      continue;
    }
    await writeSettingOrThrow(admin, key, original[key]);
  }
  await admin.context().close();
});

/** Walk the three questions with the values given. */
async function answer(
  guided: ReturnType<Page["getByTestId"]>,
  values: { port: string; password?: string },
) {
  await guided.getByTestId("guided-preset").selectOption("local");
  await guided.getByTestId("setup-setting-mail.host").fill("127.0.0.1");
  await guided.getByTestId("setup-setting-mail.port").fill(values.port);
  await expect(guided.getByTestId("setup-setting-mail.security")).toHaveValue(
    "none",
  );
  await guided.getByTestId("guided-next").click();

  await expect(guided.getByTestId("guided-step-title")).toHaveText(
    "Sign in to it",
  );
  if (values.password) {
    await guided.getByTestId("setup-setting-mail.username").fill("guided");
    await guided
      .getByTestId("setup-setting-mail.password")
      .fill(values.password);
  }
  await guided.getByTestId("guided-next").click();

  await expect(guided.getByTestId("guided-step-title")).toHaveText(
    "Who mail comes from",
  );
  await guided
    .getByTestId("setup-setting-mail.from_address")
    .fill(FROM_ADDRESS);
  await guided.getByTestId("guided-next").click();
  await expect(guided.getByTestId("guided-step-title")).toHaveText("Try it");
}

test("a failing test says why, and leaving writes nothing", async () => {
  // Mail is off, so its section is hidden: the address lands on its card,
  // with the guided setup open there.
  await admin.goto("/admin/mail?guided=mail");
  await expect(admin).toHaveURL(/\/admin\/features\?off=mail&guided=mail/, {
    timeout: 20_000,
  });
  const guided = admin.getByTestId("guided-setup-mail");
  await expect(guided).toBeVisible({ timeout: 20_000 });

  await answer(guided, { port: CLOSED_PORT, password: WRONG_PASSWORD });
  await guided.getByTestId("guided-test-to").fill(RECIPIENT);
  await guided.getByTestId("guided-test-run").click();
  const result = guided.getByTestId("guided-test-result");
  await expect(result).toHaveAttribute("data-ok", "false", {
    timeout: 30_000,
  });
  await expect(result).not.toBeEmpty();
  // The test tried the entered server: it failed on the closed port, not on
  // mail still being off.
  await expect(result).not.toContainText("no mail server configured");
  await expect(result).not.toContainText(WRONG_PASSWORD);

  await guided.getByTestId("guided-leave").click();
  await expect(guided).toHaveCount(0);
  expect((await readSetting(admin, "mail.host")).value).toBeNull();
  expect((await readSetting(admin, "mail.enabled")).value).toBe("false");
  expect((await readSetting(admin, "mail.password")).secretState).not.toBe(
    "SET",
  );
});

test("preset, test, review and one Apply: one change set, and the gap goes", async () => {
  await clearInbox();
  await admin.goto("/admin");
  const fromOverview = admin.getByTestId("attention-guided-mail");
  await expect(fromOverview).toBeVisible({ timeout: 20_000 });
  await fromOverview.click();

  const guided = admin.getByTestId("guided-setup-mail");
  await expect(guided).toBeVisible({ timeout: 20_000 });
  await answer(guided, { port: String(mailpitSmtpPort()) });

  await guided.getByTestId("guided-test-to").fill(RECIPIENT);
  await guided.getByTestId("guided-test-run").click();
  await expect(guided.getByTestId("guided-test-result")).toHaveAttribute(
    "data-ok",
    "true",
    { timeout: 30_000 },
  );
  await waitForMessage(RECIPIENT);
  // Tested, still not written.
  expect((await readSetting(admin, "mail.host")).value).toBeNull();

  await guided.getByTestId("guided-next").click();
  await expect(guided.getByTestId("guided-review-mail.host")).toContainText(
    "Not set → 127.0.0.1",
  );
  await expect(guided.getByTestId("guided-review-mail.enabled")).toContainText(
    "→ true",
  );
  await guided.getByTestId("guided-apply").click();
  await expect(guided.getByTestId("guided-done")).toContainText("Mail is on", {
    timeout: 20_000,
  });

  // One change set for everything Apply wrote.
  const history = async (key: string) =>
    (
      await graphql<{
        data: {
          instanceSettingChanges: { changeSetId: string | null }[];
        };
      }>(
        admin,
        `
          query History($key: String!) {
            instanceSettingChanges(key: $key, limit: 1) {
              changeSetId
            }
          }
        `,
        { key },
      )
    ).data.instanceSettingChanges[0]?.changeSetId;
  const hostSet = await history("mail.host");
  expect(hostSet).toBeTruthy();
  expect(await history("mail.enabled")).toBe(hostSet);
  expect(await history("mail.from_address")).toBe(hostSet);

  await admin.goto("/admin");
  await expect(
    admin
      .getByTestId("attention-list")
      .or(admin.getByTestId("attention-empty")),
  ).toBeVisible({ timeout: 20_000 });
  await expect(admin.getByTestId("attention-guided-mail")).toHaveCount(0);
});
