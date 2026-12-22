/**
 * Spec 114: the Connections page. One place in the profile for everything
 * connected to an account (assistants and local AI suites), reached from
 * the header menu's Connections entry directly above Your account (owner,
 * 2026-12-17); the old addresses redirect to its sections; a switched-off
 * kind's section is hidden. Spec 118 US9: kinds are grouped by purpose,
 * and each shows a status and one primary action.
 */
import type { Browser, Page } from "@playwright/test";

import { openAdminPage, readSetting, writeSetting } from "./fixtures/admin";
import { mintAssistant } from "./fixtures/assistants";
import {
  freshCredentials,
  register,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";
import { createKey } from "./fixtures/localAi";
import { expect, test } from "./fixtures/test";

const ASSISTANTS = "feature.ai_assistants";
const IMAGES = "feature.image_generation";

/** 60 characters, one word: the longest name either kind takes. */
const LONG = "Ashenvalethornlanternhollowembercrownmiregalerookcindermarsh";

let admin: Page;
const originals = new Map<string, string | null>();
let fixed = false;

async function setFlag(key: string, on: boolean): Promise<void> {
  const result = await writeSetting(admin, key, on ? "true" : "false");
  if (result.errors?.length) {
    throw new Error(`${key}: ${JSON.stringify(result.errors)}`);
  }
}

async function openMenu(page: Page) {
  await page.getByRole("button", { name: "Menu" }).click();
  const items = page.getByRole("menuitem");
  await expect(items.first()).toBeVisible();
  return items;
}

/**
 * A fresh person with a world: the welcome page sends a person with no world
 * to create one, so every test here has one.
 */
async function withConnections(page: Page, prefix: string) {
  const worldName = `Connections ${uniqueSuffix()}`;
  const worldId = await registerAndCreateWorld(page, worldName, prefix);
  return { worldId, worldName };
}

/** As `withConnections`, keeping the credentials to sign in again. */
async function withCredentials(page: Page, prefix: string) {
  const creds = freshCredentials(prefix);
  await register(page, creds);
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  await page.locator("#world-name").fill(`Connections ${uniqueSuffix()}`);
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  return creds;
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }: { browser: Browser }) => {
  admin = await openAdminPage(browser);
  for (const key of [ASSISTANTS, IMAGES]) {
    const found = await readSetting(admin, key);
    if (found.source === "ENVIRONMENT") fixed = true;
    originals.set(key, found.source === "INSTANCE" ? found.value : null);
  }
  test.skip(fixed, "a connection flag is fixed by the environment");
  await setFlag(ASSISTANTS, true);
  await setFlag(IMAGES, true);
});

test.afterAll(async () => {
  if (!admin) return;
  if (!fixed) {
    for (const [key, value] of originals) await writeSetting(admin, key, value);
  }
  await admin.context().close();
});

test("the menu's Connections, above Your account, opens one page with both kinds", async ({
  page,
}) => {
  const { worldId, worldName } = await withConnections(page, "e2econn");
  await mintAssistant(
    page,
    "world:read lore:write",
    [{ worldId, perspective: "game_master" }],
    "Claude",
  );
  await createKey(page, "desktop");

  await page.goto("/welcome");
  const items = await openMenu(page);
  const labels = (await items.allTextContents()).map((t) => t.trim());
  const at = labels.indexOf("Connections");
  expect(at).toBeGreaterThan(-1);
  expect(labels[at + 1]).toBe("Your account");
  // The connections icon sits in the entry; the label names it.
  const entry = page.getByRole("menuitem", { name: "Connections" });
  await expect(entry.locator("svg")).toHaveCount(1);
  await entry.click();
  await expect(page).toHaveURL(/\/settings\/connections$/);

  const main = page.getByTestId("connections-page");
  await expect(main.getByRole("heading", { level: 1 })).toHaveText(
    "Connections",
  );
  const nav = page.getByTestId("connections-nav");
  await expect(nav.getByRole("link")).toHaveCount(2);
  await expect(nav.getByTestId("connections-nav-assistants")).toContainText(
    "AI assistants",
  );
  await expect(nav.getByTestId("connections-nav-local-ai")).toContainText(
    "Local AI suites",
  );

  // US9: each kind under its purpose (FR-131), with a status in words and
  // one primary action (FR-134, FR-135); D&D Beyond's group is not drawn
  // while its flag is off.
  await expect(page.getByTestId("connections-group-assistants")).toBeVisible();
  await expect(page.getByTestId("connections-group-worker")).toBeVisible();
  await expect(page.getByTestId("connections-group-accounts")).toHaveCount(0);
  for (const anchor of ["assistants", "local-ai"]) {
    await expect(
      page.getByTestId(`connections-status-${anchor}`),
    ).toHaveAttribute("data-state", "connected");
    await expect(
      page.getByTestId(`connections-nav-status-${anchor}`),
    ).toHaveAttribute("data-state", "connected");
    await expect(page.getByTestId(`connections-action-${anchor}`)).toHaveCount(
      1,
    );
  }
  await expect(page.getByTestId("connections-status-assistants")).toContainText(
    "Connected",
  );
  // The primary action moves focus to what it names (FR-135).
  // The key is paired but no suite is running here, so the action leads to
  // how to start one.
  const action = page.getByTestId("connections-action-local-ai");
  await expect(action).toHaveText("How to start it");
  await action.click();
  await expect(page.locator("#local-ai-how")).toBeFocused();

  const assistants = page.getByTestId("connections-section-assistants");
  const listed = assistants.getByTestId("assistant-connection");
  await expect(listed).toHaveCount(1);
  await expect(listed).toContainText("Claude");
  // Collapsed to its summary row; Details opens what it reaches.
  const toggle = listed.getByTestId("assistant-details-toggle");
  await expect(listed.getByTestId("assistant-summary")).toContainText(
    "1 world",
  );
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(listed.getByTestId("assistant-details")).toBeHidden();
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await expect(listed.getByTestId("assistant-details")).toBeVisible();
  await expect(listed).toContainText(worldName);
  await expect(listed).toContainText("as Game Master");

  // An address naming the card opens it.
  const cardId = await listed.getAttribute("id");
  await page.goto("/welcome");
  await page.goto(`/settings/connections#${cardId}`);
  await expect(listed.getByTestId("assistant-details-toggle")).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  await expect(listed.getByTestId("assistant-details")).toBeVisible();

  const local = page.getByTestId("connections-section-local-ai");
  await expect(local.getByTestId("local-ai-key")).toHaveCount(1);
  await expect(local.getByTestId("local-ai-key")).toContainText("desktop");

  // Disconnect is named for what it disconnects (FR-011). Cancel keeps it.
  page.once("dialog", (d) => void d.dismiss());
  await page.getByRole("button", { name: "Disconnect Claude" }).click();
  await expect(listed).toHaveCount(1);
  page.once("dialog", (d) => void d.accept());
  await page.getByRole("button", { name: "Disconnect Claude" }).click();
  await expect(assistants.getByTestId("assistants-none")).toBeVisible();

  // A new key's secret is shown once.
  await local.getByTestId("local-ai-key-name").fill("laptop");
  await local.getByTestId("local-ai-key-create").click();
  await expect(local.getByTestId("local-ai-key-secret-value")).toContainText(
    /^tfai_/,
  );
  await expect(local.getByTestId("local-ai-key")).toHaveCount(2);

  page.once("dialog", (d) => void d.accept());
  await page.getByRole("button", { name: "Disconnect desktop" }).click();
  await expect(local.getByTestId("local-ai-key")).toHaveCount(1);
  await expect(local.getByTestId("local-ai-key")).toContainText("laptop");
});

test("the menu entry works from the keyboard", async ({ page }) => {
  await withConnections(page, "e2econnkey");
  await page.goto("/settings/account");
  await expect(page.getByTestId("account-settings")).toBeVisible();
  const trigger = page.getByRole("button", { name: "Menu" });
  await trigger.focus();
  await expect(trigger).toBeFocused();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  // The menu takes focus a frame or more after it opens. A key pressed
  // before that goes to the trigger and is lost, so wait for focus to be in
  // the menu, and after each ArrowDown wait for it to move, rather than
  // pressing on a guess (this failed under load once).
  const focused = () =>
    page.evaluate(() => {
      const el = document.activeElement;
      const inMenu = !!el?.closest('[role="menu"]');
      return inMenu ? (el?.textContent ?? "") : null;
    });
  await expect.poll(focused).not.toBeNull();
  const entry = menu.getByRole("menuitem", { name: "Connections" });
  for (let i = 0; i < 12; i++) {
    if (await entry.evaluate((el) => el === document.activeElement)) break;
    const before = await focused();
    await page.keyboard.press("ArrowDown");
    await expect.poll(focused).not.toBe(before);
  }
  await expect(entry).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/settings\/connections$/);
  await expect(page.getByTestId("connections-page")).toBeVisible();
});

test("old addresses and the welcome card land on the right section", async ({
  page,
}) => {
  const creds = await withCredentials(page, "e2econnold");

  await page.goto("/welcome");
  await page.getByTestId("welcome-connections").click();
  await expect(page).toHaveURL(/\/settings\/connections$/);

  await page.goto("/welcome");
  await page.goto("/settings/assistants");
  await expect(page).toHaveURL(/\/settings\/connections#assistants$/);
  await expect(page.locator("#assistants-heading")).toBeFocused();
  // The old address was replaced, so Back skips it.
  await page.goBack();
  await expect(page).toHaveURL(/\/welcome$/);

  await page.goto("/settings/local-ai");
  await expect(page).toHaveURL(/\/settings\/connections#local-ai$/);
  await expect(page.locator("#local-ai-heading")).toBeFocused();
  await expect(page.locator("#local-ai-heading")).toBeInViewport();

  // Signed out: sign in, and come back to the same section.
  await page.context().clearCookies();
  await page.goto("/settings/local-ai");
  await expect(page).toHaveURL(/\/login\?returnTo=/);
  await page.locator("#login-identifier").fill(creds.username);
  await page.locator("#login-password").fill(creds.password);
  await page.getByRole("button", { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/settings\/connections#local-ai$/);
  await expect(page.getByTestId("connections-section-local-ai")).toBeVisible();
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 812 }, hasTouch: true });

  test("on a phone nothing scrolls sideways and Disconnect is a thumb's reach", async ({
    page,
  }) => {
    const { worldId } = await withConnections(page, "e2econnphone");
    await mintAssistant(
      page,
      "world:read lore:write",
      [{ worldId, perspective: "game_master" }],
      LONG,
    );
    await createKey(page, LONG);

    await page.goto("/welcome");
    await openMenu(page);
    const entry = page.getByRole("menuitem", { name: "Connections" });
    const account = page.getByRole("menuitem", { name: "Your account" });
    await expect(entry).toBeVisible();
    const entryBox = await entry.boundingBox();
    const accountBox = await account.boundingBox();
    // As tall as its neighbour, to within a pixel of layout rounding.
    expect(entryBox!.height).toBeGreaterThanOrEqual(accountBox!.height - 1);
    await entry.tap();
    await expect(page).toHaveURL(/\/settings\/connections$/);

    await expect(
      page
        .getByTestId("assistant-connection")
        .getByRole("heading", { name: LONG }),
    ).toBeVisible();
    await expect(
      page.getByTestId("local-ai-key").getByText(LONG),
    ).toBeVisible();
    const overflow = await page.evaluate(
      () => document.scrollingElement!.scrollWidth - window.innerWidth,
    );
    expect(overflow).toBeLessThanOrEqual(0);

    for (const anchor of ["assistants", "local-ai"]) {
      await expect(
        page.getByTestId(`connections-status-${anchor}`),
      ).toHaveAttribute("data-state", "connected");
    }
    for (const button of [
      page.getByTestId("assistant-revoke"),
      page.getByTestId("local-ai-key-revoke"),
      page.getByTestId("connections-action-assistants"),
      page.getByTestId("connections-action-local-ai"),
    ]) {
      await button.scrollIntoViewIfNeeded();
      await expect(button).toBeInViewport();
      const box = await button.boundingBox();
      expect(box!.width).toBeGreaterThanOrEqual(44);
      expect(box!.height).toBeGreaterThanOrEqual(44);
    }
  });
});

test("a switched-off kind is hidden, and with both off the page says so", async ({
  page,
}) => {
  await withConnections(page, "e2econnflag");
  try {
    await setFlag(IMAGES, false);
    await page.goto("/settings/connections");
    await expect(
      page.getByTestId("connections-section-assistants"),
    ).toBeVisible();
    await expect(page.getByTestId("connections-section-local-ai")).toHaveCount(
      0,
    );
    await expect(
      page.getByTestId("connections-nav").getByRole("link"),
    ).toHaveCount(1);
    await expect(page.getByTestId("connections-nav-assistants")).toBeVisible();
    await expect(page.getByTestId("connections-group-worker")).toHaveCount(0);
    await page.goto("/settings/local-ai");
    await expect(page.getByTestId("connections-kind-off")).toHaveText(
      "Local AI suites is switched off on this instance.",
    );

    await setFlag(ASSISTANTS, false);
    await page.goto("/settings/connections");
    await expect(page.getByTestId("connections-none-offered")).toBeVisible();
    await expect(page.getByTestId("connections-nav")).toHaveCount(0);
    await openMenu(page);
    await expect(
      page.getByRole("menuitem", { name: "Connections" }),
    ).toBeVisible();
    await page.keyboard.press("Escape");
    await page.goto("/welcome");
    await expect(page.getByTestId("welcome-connections")).toBeVisible();
  } finally {
    await setFlag(ASSISTANTS, true);
    await setFlag(IMAGES, true);
  }
});
