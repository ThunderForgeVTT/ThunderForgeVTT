import { expect, test, type Page } from "./test";
import {
  openAdminPage,
  readSetting,
  writeSetting,
  writeSettingOrThrow,
} from "./admin";
import { SHEET_IMPORT_FLAG } from "./sheetImport";

/**
 * Spec 118: what the D&D Beyond import specs share. Sheets come from the
 * stand-in (`scripts/dndbeyond-stub.mjs`), never dndbeyond.com.
 */

export const DNDBEYOND_FLAG = "feature.dndbeyond_import";

/** Characters the stand-in serves from the start. */
export const STUB = {
  fighter: "170000001",
  cleric: "170000002",
  /** Needs a sign-in. */
  privateWizard: "170000003",
  notASheet: "170000009",
  /** The one sign-in the stand-in accepts until told otherwise. */
  session: "stub-cobalt-session-value-0001",
} as const;

export function characterLink(id: string): string {
  return `https://www.dndbeyond.com/characters/${id}`;
}

function stubUrl(): string {
  const url = process.env.THUNDERFORGE_E2E_DNDBEYOND_STUB;
  if (!url) {
    throw new Error(
      "THUNDERFORGE_E2E_DNDBEYOND_STUB is unset: run through scripts/e2e-parallel.mjs",
    );
  }
  return url;
}

/** Tell the stand-in something (`/_control/<what>`). */
export async function stubControl(
  what: string,
  body: unknown = {},
): Promise<void> {
  const res = await fetch(`${stubUrl()}/_control/${what}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  expect(res.ok).toBe(true);
}

/** What reached the stand-in. */
export async function stubCalls(): Promise<
  { method: string; path: string; withSession: boolean }[]
> {
  const res = await fetch(`${stubUrl()}/_control/calls`);
  return (await res.json()) as {
    method: string;
    path: string;
    withSession: boolean;
  }[];
}

/**
 * Both flags on for this file's run (D&D Beyond import needs sheet import),
 * the stand-in reset, and what was found put back afterwards.
 */
export function withDndBeyondOn(): void {
  let admin: Page | null = null;
  const original: Record<string, string | null> = {};

  test.beforeAll(async ({ browser }) => {
    admin = await openAdminPage(browser);
    for (const key of [SHEET_IMPORT_FLAG, DNDBEYOND_FLAG]) {
      const found = await readSetting(admin, key);
      test.skip(
        found.source === "ENVIRONMENT" && found.value !== "true",
        `${key} is fixed off by ${found.fixedBy}`,
      );
      original[key] = found.source === "INSTANCE" ? found.value : null;
      if (found.source !== "ENVIRONMENT") {
        await writeSettingOrThrow(admin, key, "true");
      }
    }
    await stubControl("reset");
  });

  test.afterAll(async () => {
    if (!admin) return;
    for (const [key, value] of Object.entries(original)) {
      await writeSetting(admin, key, value);
    }
    await admin.context().close();
  });
}

/** Save a D&D Beyond username on Connections, through the page. */
export async function connectUsername(
  page: Page,
  username: string,
): Promise<void> {
  await page.goto("/settings/connections#dndbeyond");
  const field = page.getByTestId("dndbeyond-username");
  await expect(field).toBeVisible({ timeout: 15_000 });
  await field.fill(username);
  await page.getByTestId("dndbeyond-username-save").click();
  await expect(page.getByTestId("dndbeyond-remove")).toBeVisible();
}

/** Start an import from a link on the open import page. */
export async function startFromLink(page: Page, id: string): Promise<void> {
  await page.getByTestId("dndbeyond-link").fill(characterLink(id));
  await page.getByTestId("dndbeyond-link-start").click();
}
