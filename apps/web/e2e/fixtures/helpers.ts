import { expect, test, type Browser, type Page } from "@playwright/test";
import fs from "node:fs";
import { ADMIN_SECOND_FACTOR_PATH, ADMIN_USER } from "./global-setup";
import { totpAt } from "./totp";

/**
 * Shared UI-driven e2e helpers, extracted from the near-identical
 * register/registerAndCreateWorld duplicated across most spec files.
 * New specs should import from here instead of re-implementing these.
 */

/**
 * What a world's first scene is called — `STARTER_SCENE_NAME` on the server
 * (`graphql/mutations_worlds.rs`).
 *
 * It used to be the world's own name, and three specs located the starter
 * scene that way. Spec 026 FR-009f changed it: a scene named after its world
 * discloses that world's name to anyone the scene is shared with, through the
 * member's own title, which the collection preview cannot redact.
 *
 * Kept here rather than repeated, so the next rename is one edit and not a
 * hunt through the suite.
 */
export const STARTER_SCENE_NAME = "Starting Scene";

export function uniqueSuffix(): string {
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
}

export interface Credentials {
  username: string;
  email: string;
  password: string;
}

export function freshCredentials(prefix: string): Credentials {
  const suffix = uniqueSuffix();
  const username = `${prefix}${suffix}`;
  return {
    username,
    email: `${username}@example.test`,
    password: "Sup3r-Secret-Passphrase!",
  };
}

/** Logs in an already-existing user (e.g. the SQL-seeded demo user from
 * crates/thunderforge-server/seeds/e2e_demo.sql) by identifier (username or email) +
 * password. */
export async function login(
  page: Page,
  identifier: string,
  password: string,
): Promise<void> {
  await page.goto("/login");
  await page.locator("#login-identifier").fill(identifier);
  await page.locator("#login-password").fill(password);
  await page.getByRole("button", { name: /sign in/i }).click();
}

/**
 * Sign in as the seeded administrator, second factor and all.
 *
 * # Why every admin login has to go through here
 *
 * Spec 041 FR-027, as of 2026-09-09: an administrator must hold a second
 * factor, computed from `is_admin` rather than stored, so there is no
 * administrator anywhere that signs in on a password alone. Before that,
 * `login(page, ADMIN_USER...)` was enough; now it leaves the page sitting on
 * the challenge step, and the symptom is whatever the spec asked for next
 * failing to appear — which reads like a broken admin page rather than an
 * unfinished sign-in.
 *
 * The secret comes from `global-setup`, which enrols the administrator once per
 * run and writes it down. It cannot be seeded in SQL, because the stored secret
 * is encrypted with the instance's own key.
 */
/**
 * The most the spent-code retry below can take: three attempts, each up to one
 * TOTP step of waiting plus the eight-second check, after the first challenge
 * appears. A budget, not an expectation — a first code that works returns in a
 * second.
 */
const ADMIN_SIGN_IN_BUDGET_MS = 140_000;

export async function loginAsAdmin(page: Page): Promise<void> {
  // The retry can outlast a hook's default thirty seconds, and eight specs sign
  // in as the administrator from a `beforeAll` that inherits exactly that. When
  // one follows another admin sign-in inside the same step, the first code is
  // spent, the retry waits for the next step, and the hook times out mid-wait —
  // a failure that depends only on which spec ran before it. Extending whatever
  // is running (a test or a hook) covers all eight and the next one. A timeout
  // of 0 means "none", and is left alone rather than turned into one.
  const info = test.info();
  if (info.timeout > 0) {
    info.setTimeout(info.timeout + ADMIN_SIGN_IN_BUDGET_MS);
  }

  await login(page, ADMIN_USER.identifier, ADMIN_USER.password);

  const code = page.locator("#login-two-factor");
  await expect(
    code,
    "an administrator must be challenged for a second factor (FR-027)",
  ).toBeVisible({ timeout: 20_000 });

  const { secret } = JSON.parse(
    fs.readFileSync(ADMIN_SECOND_FACTOR_PATH, "utf-8"),
  ) as { secret: string };

  // Retried across step boundaries, because the administrator is one account
  // signed in by many tests. FR-016 spends the step a code matched, so two
  // admin sign-ins inside the same thirty seconds mean the second offers a
  // code the server has already seen — correctly refused, and nothing to do
  // with what the spec is testing. Waiting for the next step and trying again
  // is what a person would do, and it is the only thing that can work.
  const STEP_SECONDS = 30;
  for (let attempt = 0; attempt < 3; attempt += 1) {
    await code.fill(totpAt(secret, Date.now() / 1000));
    await page.getByRole("button", { name: /^verify$/i }).click();
    try {
      await page.waitForURL((url) => !url.pathname.startsWith("/login"), {
        timeout: 8_000,
        waitUntil: "commit",
      });
      return;
    } catch {
      // Still on /login. If the code was refused because its step was spent,
      // the next step's code is a different code.
      const secondsIntoStep = (Date.now() / 1000) % STEP_SECONDS;
      await new Promise((resolve) =>
        setTimeout(resolve, (STEP_SECONDS - secondsIntoStep + 1) * 1000),
      );
    }
  }

  throw new Error(
    "The administrator could not complete the second-factor step after three " +
      "attempts across three separate TOTP steps. That is not a spent code; " +
      "look at the secret `global-setup` wrote and at whether the seed reset " +
      "the administrator's factor.",
  );
}

/**
 * Spec 039 FR-001: the version identity a publish must echo back.
 *
 * Read from the server, the way the dialog does. A test that hard-coded an
 * identity would be a test that passes against words nobody shipped — and the
 * server refuses an identity it never archived, so a made-up one fails for the
 * right reason but tells you nothing about the path under test.
 */
export async function currentSharingTermsVersion(page: Page): Promise<string> {
  const result = await graphql<{
    data?: { sharingTerms?: { versionId: string } };
    errors?: { message: string }[];
  }>(
    page,
    `
      query {
        sharingTerms {
          versionId
        }
      }
    `,
    {},
  );
  const versionId = result.data?.sharingTerms?.versionId;
  if (!versionId) {
    throw new Error(
      `sharingTerms did not answer: ${JSON.stringify(result.errors ?? result)}`,
    );
  }
  return versionId;
}

export async function register(page: Page, creds: Credentials): Promise<void> {
  await page.goto("/register");
  await page.locator("#register-username").fill(creds.username);
  await page.locator("#register-email").fill(creds.email);
  await page.locator("#register-password").fill(creds.password);
  await page.locator("#register-password-confirmation").fill(creds.password);
  await page.getByRole("button", { name: "Create account" }).click();
  // Wait for the post-registration redirect before returning: a caller
  // that immediately does its own page.goto() (a full navigation, not a
  // SPA route change) can otherwise race/abort the register mutation's
  // still-in-flight fetch/cookie-set, landing on /login instead — found
  // live while writing genie-resource-trade.spec.ts. Existing callers
  // that already wait for a more specific URL right after this
  // (registerAndCreateWorld's own `/worlds/create$` wait, etc.) are
  // unaffected — this resolves immediately once already past /register.
  // `waitUntil: "commit"` (rather than the default "load"): WelcomePage
  // immediately client-side-redirects a zero-world account straight to
  // /worlds/create (see WelcomePage.tsx's zero-worlds redirect), so a
  // freshly registered account can chain two navigations
  // (/register → /welcome → /worlds/create) within milliseconds. Waiting
  // for the "load" lifecycle event of a navigation that gets superseded
  // by the next one before it fires left this hanging until timeout even
  // though the URL predicate was already satisfied — most reproducible
  // under load (many concurrent contexts/requests, as most multi-account
  // specs have). "commit" only waits for navigation to start, which is
  // enough to observe the URL change and is not racy the same way.
  await page.waitForURL((url) => !url.pathname.startsWith("/register"), {
    timeout: 15_000,
    waitUntil: "commit",
  });
}

/** Registers a fresh user (prefixed for readability in failure output) and
 * creates a world, leaving no game system explicitly selected so it picks
 * up the server-side "genie" default. Returns the new world's id. */
export async function registerAndCreateWorld(
  page: Page,
  worldName: string,
  credentialPrefix = "e2e",
): Promise<string> {
  await register(page, freshCredentials(credentialPrefix));
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  await page.locator("#world-name").fill(worldName);
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  const match = /\/world\/([^/]+)$/.exec(new URL(page.url()).pathname);
  if (!match) {
    throw new Error(`Could not extract world id from URL: ${page.url()}`);
  }
  return match[1];
}

/**
 * Put a world on a game system, as its Game Master.
 *
 * `registerAndCreateWorld` leaves the create page's picker alone, so its world
 * is on the realm's default. A spec about another system has to move the world
 * before it makes a character: the server refuses a character on a system its
 * world does not play.
 */
export async function setWorldSystem(
  page: Page,
  worldId: string,
  gameSystemId: string,
): Promise<void> {
  const result = await graphql<{
    data?: { updateWorldGameSystem?: { gameSystemId: string | null } };
    errors?: { message: string }[];
  }>(
    page,
    `
      mutation ($input: UpdateWorldGameSystemInput!) {
        updateWorldGameSystem(input: $input) {
          gameSystemId
        }
      }
    `,
    { input: { worldId, gameSystemId } },
  );
  if (result.data?.updateWorldGameSystem?.gameSystemId !== gameSystemId) {
    throw new Error(
      `could not put the world on ${gameSystemId}: ${JSON.stringify(result.errors ?? result)}`,
    );
  }
}

/**
 * A GraphQL call made as the signed-in browser, but not *from* the page.
 *
 * # Why this does not use `page.evaluate`
 *
 * It used to. The request was a `fetch` running inside the page's own JS
 * context, which meant it shared that context's lifetime — and a context dies
 * the moment the page navigates. The full sweep on 2026-09-04 caught it:
 *
 * ```
 * Error: page.evaluate: Execution context was destroyed,
 * most likely because of a navigation.
 *   at graphql (e2e/fixtures/helpers.ts:100)
 * ```
 *
 * That failure landed on `interactive-secrets`, but nothing about it was
 * specific to secrets — this helper is shared by most specs in this directory,
 * and any of them could have drawn it. It reproduced 0 times in 5 isolated
 * runs and passed on the shard rerun, which is exactly the signature of a race
 * that needs contention to lose: under four parallel shards everything is
 * slower, and the window between "navigation starts" and "evaluate finishes"
 * widens until something falls in.
 *
 * # Why a retry would have been the wrong fix
 *
 * The obvious repair is to catch "Execution context was destroyed" and try
 * again. It is wrong here, because this helper carries **mutations** as well
 * as queries — `activateInteractive` among them — and a destroyed context
 * tells you nothing about whether the server already applied the mutation. The
 * request may have completed and the reply been lost with the context. Retrying
 * would turn a rare flake into a rare double-apply, which is far worse: it
 * fails as a wrong assertion somewhere unrelated instead of an obvious error.
 *
 * # What this does instead
 *
 * `page.request` issues the call from Playwright, outside the page. It shares
 * the browser context's cookie jar, so it is the same authenticated user, and
 * it is unaffected by anything the page does while the request is open. The
 * race is not narrowed, it is gone — there is no page-side context left to
 * destroy.
 *
 * CSRF still has to be satisfied by hand, and can be: `require_csrf_for_session`
 * is a double-submit check comparing the `csrf_token` cookie against the
 * `x-csrf-token` header, with no Origin or Referer condition. Reading the
 * cookie from the context and echoing it in the header is exactly what the
 * page's own code did.
 */
export async function graphql<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const csrfToken = (await page.context().cookies()).find(
    (cookie) => cookie.name === "csrf_token",
  )?.value;

  const response = await page.request.post("/api/graphql", {
    headers: {
      "Content-Type": "application/json",
      ...(csrfToken ? { "x-csrf-token": csrfToken } : {}),
    },
    data: { query, variables },
  });

  const text = await response.text();
  try {
    return JSON.parse(text) as T;
  } catch {
    // Same message as before, deliberately: an HTML error page or a proxy
    // failure is the usual cause, and the first 500 characters say which.
    throw new Error(
      `Non-JSON response (status ${response.status()}): ${text.slice(0, 500)}`,
    );
  }
}

/** The Play dock's Settings section (scene switcher, map import, "back to
 * setup") is collapsed by default — open it if it isn't already. */
export async function ensureSidebarOpen(page: Page): Promise<void> {
  const switcher = page.getByTestId("scene-switcher");
  if (await switcher.isVisible().catch(() => false)) {
    return;
  }
  // Escape deselects a token, or — with nothing selected, on the select
  // tool — opens Settings itself (owner request 2026-10-06), so look again
  // before clicking the tab, which would close what Escape opened.
  await page.keyboard.press("Escape");
  await page.waitForTimeout(200);
  if (await switcher.isVisible().catch(() => false)) {
    return;
  }
  await page.getByTestId("world-dock-tab-settings").dispatchEvent("click");
  await expect(switcher).toBeVisible({ timeout: 10_000 });
}

export async function clickPlay(page: Page): Promise<void> {
  await page.getByTestId("play-button").click();
  await page.waitForURL(/\/world\/[^/]+\/play$/, { timeout: 15_000 });
}

/**
 * Gives a joined player a character of their own, so the world's overview
 * lets them in: it sends a player without one to Actor Selection (spec 017
 * FR-001, spec 100 US2.5). The Game Master allows player-made characters
 * and the player makes one, both through the server — a test using this is
 * about what the player sees once seated, not how they got the character.
 */
export async function seatPlayer(
  gmPage: Page,
  playerPage: Page,
  worldId: string,
  name = "Wren",
): Promise<void> {
  const allowed = await graphql<{ errors?: { message: string }[] }>(
    gmPage,
    `
      mutation ($input: UpdateWorldAllowPlayerCreatedActorsInput!) {
        updateWorldAllowPlayerCreatedActors(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, allow: true } },
  );
  if (allowed.errors) {
    throw new Error(
      `Could not allow player characters: ${JSON.stringify(allowed.errors)}`,
    );
  }
  const claimed = await graphql<{ errors?: { message: string }[] }>(
    playerPage,
    `
      mutation ($worldId: UUID!, $name: String!) {
        createAndClaimActor(worldId: $worldId, name: $name) {
          actorId
        }
      }
    `,
    { worldId, name },
  );
  if (claimed.errors) {
    throw new Error(
      `Could not make a character: ${JSON.stringify(claimed.errors)}`,
    );
  }
}

/**
 * Invite a fresh registered user into `worldId` as a Player, and return their
 * logged-in `Page` in its own browser context.
 *
 * The two sessions are genuinely independent — separate cookies, separate tab,
 * separate engine instance — because that is what the specs using this are
 * about: what a Game Master sees against what a player sees, at the same
 * moment, on the same scene.
 *
 * # Why membership is created over GraphQL rather than clicked
 *
 * It used to drive the whole invite flow through the UI: click "Generate Join
 * Link", read the code out of a readonly input, register, visit `/join/:code`,
 * click "Join Campaign". Two of those buttons intermittently never appeared
 * under suite load, and the test then died on a 300-second timeout.
 *
 * That made this helper the single largest source of noise in the suite, and
 * the noise *moved*: across four full runs it took out `interactive-prop`
 * (twice, at two different buttons), `genie-resource-trade`, and
 * `invite-membership`. Whichever spec happened to be holding it when the
 * machine was busy failed, so the failure list looked broad and unrelated and
 * changed between runs. Run alone, its victims passed in seconds.
 *
 * The deeper problem was that roughly twenty specs were paying to exercise the
 * invite *UI* when none of them are about it. Exactly one spec is —
 * `invite-membership.spec.ts` — and it still clicks every button, because that
 * is its subject. Everything else gets its player the short way.
 *
 * Still real in every way that matters to the callers: a real second account,
 * a real registration, a real session cookie, and a real `joinWorld` mutation
 * with the server enforcing membership exactly as it would have.
 *
 * # Which fixture to reach for (spec 036 FR-019)
 *
 * This one when the two clients are **two people** — a GM and a player, who
 * see different things because the server decides they may. That is what it
 * is for and it stays as it is.
 *
 * `openAnotherClient` in `./clients.ts` when the two clients are **one
 * person** — a table on one screen and a character sheet on another, or a
 * second window of the same account. Before ADR-073 that was impossible, so
 * every such test had to register a second account and pretend, which made
 * "what a second window sees" untestable and quietly inflated the number of
 * accounts a run creates.
 */
export async function inviteAndJoinAsPlayer(
  browser: Browser,
  gmPage: Page,
  worldId: string,
  credentialPrefix = "e2eplayer",
): Promise<Page> {
  const invite = await graphql<{
    data?: { generateInviteCode?: { inviteCode: string } };
    errors?: { message: string }[];
  }>(
    gmPage,
    `
      mutation ($input: GenerateInviteCodeInput!) {
        generateInviteCode(input: $input) {
          inviteCode
        }
      }
    `,
    { input: { worldId, maxUses: 10 } },
  );
  const inviteCode = invite.data?.generateInviteCode?.inviteCode;
  if (!inviteCode) {
    throw new Error(
      `Could not generate an invite: ${JSON.stringify(invite.errors ?? invite)}`,
    );
  }

  const playerContext = await browser.newContext();
  const playerPage = await playerContext.newPage();
  await register(playerPage, freshCredentials(credentialPrefix));

  const joined = await graphql<{
    data?: { joinWorld?: { id: string } };
    errors?: { message: string }[];
  }>(
    playerPage,
    `
      mutation ($input: JoinWorldInput!) {
        joinWorld(input: $input) {
          id
        }
      }
    `,
    { input: { inviteCode } },
  );
  if (!joined.data?.joinWorld?.id) {
    throw new Error(
      `Could not join the world: ${JSON.stringify(joined.errors ?? joined)}`,
    );
  }

  // Left on the world, as the clicked flow left it, so callers that go
  // straight to asserting on the page still work.
  await playerPage.goto(`/world/${worldId}`);
  return playerPage;
}

/**
 * Spec 022: launches `sceneName` from the Scenes section — the one way
 * to select what's being played (FR-002/FR-002a). `page` must belong to
 * a GM/Owner of `worldId`.
 */
export async function launchSceneByName(
  page: Page,
  worldId: string,
  sceneName: string,
): Promise<string> {
  await page.goto(`/world/${worldId}/scenes`);
  // The Scenes section's table: the Overview above it names scenes too.
  await page
    .getByTestId("scenes-table")
    .getByRole("link", { name: sceneName })
    .click();
  await page.waitForURL(new RegExp(`/world/${worldId}/scenes/[^/]+$`), {
    timeout: 10_000,
  });
  // Captured before the launch click, because the detail route's path is the
  // only place the new scene's id is stated plainly. Callers need it to build
  // a `/play?sceneId=` URL: several specs read the scene under test out of
  // that query parameter, and a bare `/play` leaves them querying whichever
  // scene the server considers active — which is not always this one, and
  // fails as "the token I just made does not exist".
  const sceneId = /\/scenes\/([^/?#]+)/.exec(new URL(page.url()).pathname)?.[1];
  if (!sceneId) {
    throw new Error(`could not read a scene id from ${page.url()}`);
  }
  await page.getByTestId("launch-scene-button").click();
  // Launch enters play (spec 031 FR-021), so arriving at the play view *is*
  // the confirmation. It used to leave the GM on the scene page with a "Scene
  // launched." message, which is what this waited for — and which meant the
  // players were looking at a map the person who launched it was not.
  await page.waitForURL(new RegExp(`/world/${worldId}/play`), {
    timeout: 15_000,
  });
  return sceneId;
}

export async function waitForEngineReady(
  page: Page,
  { timeout = 15_000 }: { timeout?: number } = {},
): Promise<void> {
  const canvas = page.locator("canvas");
  await expect(canvas).toBeVisible({ timeout });
  await page.waitForTimeout(3_000);
  await canvas.scrollIntoViewIfNeeded();
  const box = await canvas.boundingBox();
  if (box) {
    // A focusing click only. Under the select tool a click on empty board
    // deselects and nothing more, and Escape is not a no-op any longer: on
    // the select tool it opens Settings (owner request 2026-10-06).
    await page.mouse.click(box.x + box.width - 40, box.y + box.height - 40);
    await page.waitForTimeout(200);
  }
}

/** The GM's authoring tools, as the left-hand rail names them. */
/**
 * Re-exported from the rail itself rather than restated.
 *
 * This was a hand-written copy — `"walls" | "lights" | "shapes" | "tokens"` —
 * and it had drifted: the rail has grown `select` and `interactions` since,
 * and nothing noticed because `e2e/` was outside the typechecked set. A test
 * that armed either one was a type error nobody was told about.
 *
 * `openGmTool` below still only works for tools that *have* a panel, which is
 * a runtime property rather than a type one: Select renders no flyout by
 * design, so waiting for `gm-tool-panel-select` waits forever. That is a
 * caller's problem to know, and is documented on the function.
 */
export type { GmToolId } from "@/components/world/GmToolRail/GmToolRail";
import type { GmToolId } from "@/components/world/GmToolRail/GmToolRail";

/**
 * Open one of the GM's authoring tools and wait for its panel.
 *
 * # Why every spec that touches a tool has to call this
 *
 * The rail mounts **only the open tool's content** — deliberately, so that a
 * tool the GM is not using does not leave listeners attached to the canvas
 * (ShapeTool's text sub-tool is the case that forced it). So `wall-tool`,
 * `shape-tool` and the rest are simply not in the DOM until their icon is
 * clicked, and a spec that asserts one is visible straight after the engine
 * loads is describing the layout this replaced.
 *
 * Idempotent: clicking an already-open tool would close it, so this checks
 * first. That matters because the rail is a toggle, and a helper that blindly
 * clicked would turn "make sure this is open" into "flip it".
 */
export async function openGmTool(page: Page, tool: GmToolId): Promise<void> {
  const panel = page.getByTestId(`gm-tool-panel-${tool}`);
  if (await panel.isVisible().catch(() => false)) {
    return;
  }
  await page.getByTestId(`gm-tool-${tool}`).click();
  await expect(panel).toBeVisible({ timeout: 10_000 });
}

/**
 * Open one of the right-hand dock's sections — `chat`, `actors`, `combat`,
 * `system` (the game system's own, when it has one), `settings`.
 *
 * Same shape and same reason as `openGmTool`: the dock is a toggle, and its
 * sections are what "the sidebar" used to be.
 */
export async function openDockTab(page: Page, tab: string): Promise<void> {
  const trigger = page.getByTestId(`world-dock-tab-${tab}`);
  await expect(trigger).toBeVisible({ timeout: 10_000 });
  if ((await trigger.getAttribute("aria-expanded")) === "true") {
    return;
  }
  await trigger.click();
}

/**
 * Wait until the engine's world store holds at least `atLeast` walls.
 *
 * # Why a reload needs this and a first load does not
 *
 * `waitForEngineReady` waits for the canvas and then settles for a fixed few
 * seconds — which is enough for the engine to start, and says nothing about
 * whether the *scene's content* has arrived. On a first load there is nothing
 * to arrive. After a reload there is, and it comes over a separate round trip:
 * the walls are fetched and dispatched into the store after the canvas is
 * already up.
 *
 * Clicking in that window selects nothing, because the wall the click is aimed
 * at does not exist yet on this client. The symptom is a "Selected wall" panel
 * that never appears, which reads exactly like selection being broken — it
 * cost a long debugging session to find that the store, the props and the DOM
 * were all correct and simply arrived later than the click.
 *
 * Polling the store rather than sleeping longer, because "how long does a
 * refetch take" is not a constant and a fixed wait is either flaky or slow.
 */
export async function waitForWallsLoaded(
  page: Page,
  atLeast = 1,
): Promise<void> {
  await expect
    .poll(
      async () =>
        page.evaluate(async () => {
          const bevy = (await import(
            /* @vite-ignore */ "/src/engine/bevy/index.ts"
          )) as typeof import("../../src/engine/bevy/index");
          const state = bevy.getBoundWorldStore()?.getState();
          return Object.keys(state?.walls ?? {}).length;
        }),
      {
        message: `the scene's walls should reach this client (expected at least ${atLeast})`,
        timeout: 30_000,
      },
    )
    .toBeGreaterThanOrEqual(atLeast);
}

/** As `waitForWallsLoaded`, for shapes. */
export async function waitForShapesLoaded(
  page: Page,
  atLeast = 1,
): Promise<void> {
  await expect
    .poll(
      async () =>
        page.evaluate(async () => {
          const bevy = (await import(
            /* @vite-ignore */ "/src/engine/bevy/index.ts"
          )) as typeof import("../../src/engine/bevy/index");
          const state = bevy.getBoundWorldStore()?.getState();
          return Object.keys(state?.shapes ?? {}).length;
        }),
      {
        message: `the scene's shapes should reach this client (expected at least ${atLeast})`,
        timeout: 30_000,
      },
    )
    .toBeGreaterThanOrEqual(atLeast);
}
