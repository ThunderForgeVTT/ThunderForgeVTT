/**
 * Spec 107: an assistant connection for e2e, without the OAuth dance.
 *
 * `POST /api/test/assistant-connection` exists only in a debug server run
 * with `THUNDERFORGE_E2E_MINT_ASSISTANT=1` (both e2e harnesses set it), and
 * mints only for the signed-in person, into worlds and with perspectives
 * that person has.
 */
import type { Browser, Page } from "@playwright/test";

import { openAdminPage, writeSettingOrThrow } from "./admin";
import { McpClient } from "./mcpClient";

export interface MintWorld {
  worldId: string;
  perspective: "game_master" | "character";
  actorId?: string;
}

export interface Minted {
  accessToken: string;
  connectionId: string;
}

/** Turns assistants on for the instance, as its administrator. */
export async function switchAssistantsOn(browser: Browser): Promise<void> {
  const admin = await openAdminPage(browser);
  try {
    await writeSettingOrThrow(admin, "feature.ai_assistants", "true");
  } finally {
    await admin.context().close();
  }
}

export async function mintAssistant(
  page: Page,
  scopes: string,
  worlds: MintWorld[],
  clientName?: string,
): Promise<Minted> {
  const csrfToken = (await page.context().cookies()).find(
    (cookie) => cookie.name === "csrf_token",
  )?.value;
  const response = await page.request.post("/api/test/assistant-connection", {
    headers: {
      "Content-Type": "application/json",
      ...(csrfToken ? { "x-csrf-token": csrfToken } : {}),
    },
    data: { scopes, worlds, clientName },
  });
  if (!response.ok()) {
    throw new Error(
      `minting an assistant failed (${response.status()}): ${await response.text()}`,
    );
  }
  return (await response.json()) as Minted;
}

/** A connected MCP client for `page`'s person, initialised. */
export async function connectAssistant(
  page: Page,
  scopes: string,
  worlds: MintWorld[],
  clientName?: string,
): Promise<McpClient> {
  const { accessToken } = await mintAssistant(page, scopes, worlds, clientName);
  const client = new McpClient({
    origin: new URL(page.url()).origin,
    token: accessToken,
  });
  await client.initialize();
  return client;
}
