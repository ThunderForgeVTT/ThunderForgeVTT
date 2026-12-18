/**
 * Spec 118 US3 and US8: the D&D Beyond section of Connections. A username is
 * saved, changed and removed; a sign-in is saved write-only (only its last
 * four characters come back) and removed with the connection. US9: the
 * card's status follows it (not set, connected), it says what it keeps,
 * and the kind is not drawn while its flag is off.
 */
import { openAdminPage, writeSettingOrThrow } from "./fixtures/admin";
import { registerAndCreateWorld, uniqueSuffix } from "./fixtures/helpers";
import {
  connectUsername,
  DNDBEYOND_FLAG,
  STUB,
  withDndBeyondOn,
} from "./fixtures/dndBeyond";
import { must } from "../playtest/table";
import { expect, test } from "./fixtures/test";

test.describe.configure({ mode: "serial" });
withDndBeyondOn();

for (const [label, viewport] of [
  ["desktop", { width: 1280, height: 800 }],
  ["375 px", { width: 375, height: 812 }],
] as const) {
  test.describe(`Spec 118: the D&D Beyond connection (${label})`, () => {
    test.use({ viewport });

    test("save, change and remove the username; the sign-in is write-only", async ({
      page,
    }) => {
      test.setTimeout(120_000);
      await registerAndCreateWorld(page, `E2E DDB ${uniqueSuffix()}`, "e2eddb");

      // US9: not set, under accounts at other services; it says what it
      // keeps, the sign-in as a write-only secret; the one action leads to
      // the username.
      await page.goto("/settings/connections#dndbeyond");
      const state = page.getByTestId("connections-status-dndbeyond");
      await expect(state).toHaveAttribute("data-state", "not_set", {
        timeout: 15_000,
      });
      await expect(
        page
          .getByTestId("connections-group-accounts")
          .getByTestId("connections-section-dndbeyond"),
      ).toBeVisible();
      await expect(
        page.getByTestId("connections-holds-dndbeyond"),
      ).toContainText("Secret, write-only");
      await page.getByTestId("connections-action-dndbeyond").click();
      await expect(page.getByTestId("dndbeyond-username")).toBeFocused();

      await connectUsername(page, "first_name");
      await expect(state).toHaveAttribute("data-state", "connected");
      await expect(page.getByTestId("dndbeyond-username")).toHaveValue(
        "first_name",
      );

      // Changed.
      await page.getByTestId("dndbeyond-username").fill("second.name");
      await page.getByTestId("dndbeyond-username-save").click();
      await expect(page.getByTestId("dndbeyond-username-save")).toBeDisabled();
      await page.reload();
      await expect(page.getByTestId("dndbeyond-username")).toHaveValue(
        "second.name",
        { timeout: 15_000 },
      );

      // The warning is there before anything is pasted.
      await expect(page.getByTestId("dndbeyond-session-warning")).toContainText(
        "full sign-in",
      );
      await page.getByTestId("dndbeyond-session").fill(STUB.session);
      await page.getByTestId("dndbeyond-session-save").click();
      const status = page.getByTestId("dndbeyond-session-status");
      await expect(status).toContainText(STUB.session.slice(-4));
      await expect(status).not.toContainText(STUB.session.slice(0, 10));
      await expect(page.getByTestId("dndbeyond-session")).toHaveValue("");

      // Nothing the client can ask for carries the value.
      const { myDndBeyondConnection } = await must<{
        myDndBeyondConnection: unknown;
      }>(
        page,
        `query { myDndBeyondConnection { username session { savedAt hint } } }`,
        {},
      );
      expect(JSON.stringify(myDndBeyondConnection)).not.toContain(
        STUB.session.slice(0, 10),
      );

      // Removing the connection removes the sign-in too.
      page.once("dialog", (d) => void d.accept());
      await page.getByTestId("dndbeyond-remove").click();
      await expect(page.getByTestId("dndbeyond-username")).toHaveValue("");
      await expect(page.getByTestId("dndbeyond-session-status")).toHaveCount(0);
      await expect(state).toHaveAttribute("data-state", "not_set");
      const after = await must<{
        myDndBeyondConnection: { username: string | null; session: unknown };
      }>(
        page,
        `query { myDndBeyondConnection { username session { hint } } }`,
        {},
      );
      expect(after.myDndBeyondConnection).toEqual({
        username: null,
        session: null,
      });
    });
  });
}

// US9 (FR-133, ADR-125 section 6): a kind whose flag is off is not drawn,
// nor its emptied group, and its address says it is off here.
test("with its flag off, D&D Beyond is not on Connections", async ({
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  await registerAndCreateWorld(
    page,
    `E2E DDB Off ${uniqueSuffix()}`,
    "e2eddboff",
  );
  const admin = await openAdminPage(browser);
  try {
    await writeSettingOrThrow(admin, DNDBEYOND_FLAG, "false");
    await page.goto("/settings/connections#dndbeyond");
    await expect(page.getByTestId("connections-kind-off")).toHaveText(
      "D&D Beyond is switched off on this instance.",
    );
    await expect(page.getByTestId("connections-section-dndbeyond")).toHaveCount(
      0,
    );
    await expect(page.getByTestId("connections-group-accounts")).toHaveCount(0);
    await expect(page.getByTestId("connections-nav-dndbeyond")).toHaveCount(0);
  } finally {
    await writeSettingOrThrow(admin, DNDBEYOND_FLAG, "true");
    await admin.context().close();
  }
});
