/**
 * Spec 107: assistant connections for e2e: minted without the OAuth dance,
 * or (`connectThroughConsent`) through it, as a stock client would.
 *
 * `POST /api/test/assistant-connection` exists only in a debug server run
 * with `THUNDERFORGE_E2E_MINT_ASSISTANT=1` (both e2e harnesses set it), and
 * mints only for the signed-in person, into worlds and with perspectives
 * that person has.
 */
import { request, type Browser, type Page } from "@playwright/test";

import { openAdminPage, writeSettingOrThrow } from "./admin";
import { McpClient, codeChallengeS256, codeVerifier } from "./mcpClient";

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

/** Where the e2e client says it listens; Playwright answers for it. */
export const OAUTH_REDIRECT = "http://127.0.0.1:33418/callback";

export interface OAuthClient {
  clientId: string;
  resource: string;
  origin: string;
}

/**
 * Registers a public client the way a stock MCP client does: from outside
 * the browser, with no cookies.
 */
export async function registerOAuthClient(
  page: Page,
  clientName = "E2E Assistant",
): Promise<OAuthClient> {
  const origin = new URL(page.url()).origin;
  const api = await request.newContext({ baseURL: origin });
  try {
    const resource = (await (
      await api.get("/.well-known/oauth-protected-resource")
    ).json()) as { resource: string };
    const registered = await api.post("/oauth/register", {
      data: {
        client_name: clientName,
        redirect_uris: [OAUTH_REDIRECT],
        token_endpoint_auth_method: "none",
      },
    });
    if (registered.status() !== 201) {
      throw new Error(
        `registration failed (${registered.status()}): ${await registered.text()}`,
      );
    }
    const { client_id } = (await registered.json()) as { client_id: string };
    return { clientId: client_id, resource: resource.resource, origin };
  } finally {
    await api.dispose();
  }
}

export interface Authorised {
  page: Page;
  verifier: string;
  /** Where the consent page sent the browser back to. */
  returned: () => Promise<URL>;
}

/**
 * Starts authorising `client` in `page`'s browser and stops on the consent
 * page. `returned()` waits for the decision's redirect, which Playwright
 * answers in place of the client.
 */
export async function beginAuthorise(
  page: Page,
  client: OAuthClient,
  scopes: string,
): Promise<Authorised> {
  const verifier = codeVerifier();
  let resolve: (url: URL) => void = () => {};
  const back = new Promise<URL>((r) => (resolve = r));
  await page.route(`${OAUTH_REDIRECT}**`, async (route) => {
    resolve(new URL(route.request().url()));
    await route.fulfill({ status: 200, body: "back at the client" });
  });
  const query = new URLSearchParams({
    response_type: "code",
    client_id: client.clientId,
    redirect_uri: OAUTH_REDIRECT,
    state: "e2e-state",
    code_challenge: codeChallengeS256(verifier),
    code_challenge_method: "S256",
    scope: scopes,
    resource: client.resource,
  });
  await page.goto(`/oauth/authorize?${query.toString()}`);
  await page.waitForURL(/\/connect\/assistant\?request=/);
  return { page, verifier, returned: () => back };
}

export interface TokenPair {
  access_token: string;
  refresh_token: string;
  scope: string;
}

/** Exchanges the code a decision returned with. */
export async function exchangeCode(
  client: OAuthClient,
  returned: URL,
  verifier: string,
): Promise<TokenPair> {
  const code = returned.searchParams.get("code");
  if (!code) throw new Error(`no code in ${returned.toString()}`);
  const api = await request.newContext({ baseURL: client.origin });
  try {
    const response = await api.post("/oauth/token", {
      form: {
        grant_type: "authorization_code",
        code,
        redirect_uri: OAUTH_REDIRECT,
        client_id: client.clientId,
        code_verifier: verifier,
      },
    });
    if (!response.ok()) {
      throw new Error(
        `token exchange failed (${response.status()}): ${await response.text()}`,
      );
    }
    return (await response.json()) as TokenPair;
  } finally {
    await api.dispose();
  }
}

/** Chooses `option` for the world named `worldName` on the consent page. */
export async function chooseWorld(
  page: Page,
  worldName: string,
  option: string,
): Promise<void> {
  await page
    .locator(`[data-testid="consent-world"][data-world-name="${worldName}"]`)
    .selectOption({ label: option });
}

/** Connects through the whole flow: register, consent as GM, exchange. */
export async function connectThroughConsent(
  page: Page,
  worldName: string,
  option: string,
  scopes: string,
): Promise<{ client: McpClient; tokens: TokenPair }> {
  const oauth = await registerOAuthClient(page);
  const flow = await beginAuthorise(page, oauth, scopes);
  await chooseWorld(page, worldName, option);
  await page.getByTestId("consent-approve").click();
  const tokens = await exchangeCode(
    oauth,
    await flow.returned(),
    flow.verifier,
  );
  const client = new McpClient({
    origin: oauth.origin,
    token: tokens.access_token,
  });
  await client.initialize();
  return { client, tokens };
}
