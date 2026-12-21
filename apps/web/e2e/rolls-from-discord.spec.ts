import { execFileSync } from "node:child_process";

import { expect, test, type Page } from "./fixtures/test";
import { openAdminPage, readSetting, writeSetting } from "./fixtures/admin";
import {
  clickPlay,
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";
import { openChat, waitForPlayView } from "./fixtures/rolls";

/**
 * Spec 123 US7 and US8, in the app: a roll asked from Discord lands on the
 * table marked "from Discord"; the Game Master starts and ends sessions in
 * the world frame; a recap is posted to the world's Discord channel from
 * the recap page.
 *
 * No Discord here. The companion's side is played by rows written as the
 * companion and the registration story would write them: the world's
 * registration, the Game Master's link, and a request in `discord_requests`
 * that the running server decides.
 */

const FLAG = "feature.discord_companion";
const UUID = /^[0-9a-f-]{36}$/;

/** SQL against the stack's database, as `fixtures/playPause.ts` runs it. */
function psql(sql: string): string {
  const container =
    process.env.THUNDERFORGE_POSTGRES_CONTAINER ?? "thunderforge-postgres";
  const database = process.env.THUNDERFORGE_DB_NAME ?? "thunderforge";
  const dbUser = process.env.THUNDERFORGE_DB_USER ?? "postgres";
  return execFileSync(
    "docker",
    [
      "exec",
      "-i",
      container,
      "psql",
      "-U",
      dbUser,
      "-d",
      database,
      "-v",
      "ON_ERROR_STOP=1",
      "-t",
      "-A",
    ],
    { input: sql, encoding: "utf-8", stdio: ["pipe", "pipe", "inherit"] },
  );
}

async function myId(page: Page): Promise<string> {
  const me = await graphql<{ data: { me: { id: string } } }>(
    page,
    `
      query {
        me {
          id
        }
      }
    `,
    {},
  );
  return me.data.me.id;
}

/** The world registered in a channel, its Game Master linked. */
function register(worldId: string, gmId: string, suffix: string) {
  if (!UUID.test(worldId) || !UUID.test(gmId) || !/^\w+$/.test(suffix)) {
    throw new Error("refusing to write SQL from unexpected ids");
  }
  psql(
    `INSERT INTO discord_registrations (world_id, guild_id, channel_id, registered_by, post_choices)
       VALUES ('${worldId}', 'g${suffix}', 'c${suffix}', '${gmId}',
               '{"rolls": true, "sessions": true, "recaps": true, "joins": false}');
     INSERT INTO discord_links (user_id, discord_user_id) VALUES ('${gmId}', 'd${suffix}');`,
  );
}

function posts(worldId: string): string[] {
  return psql(
    `SELECT kind FROM discord_posts WHERE world_id = '${worldId}' ORDER BY id;`,
  )
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
}

let admin: Page | null = null;
let original: string | null = null;

test.beforeAll(async ({ browser }) => {
  admin = await openAdminPage(browser);
  const found = await readSetting(admin, FLAG);
  test.skip(
    found.source === "ENVIRONMENT" && found.value !== "true",
    `${FLAG} is fixed off by ${found.fixedBy}`,
  );
  original = found.source === "INSTANCE" ? found.value : null;
  if (found.source !== "ENVIRONMENT") await writeSetting(admin, FLAG, "true");
});

test.afterAll(async () => {
  if (!admin) return;
  await writeSetting(admin, FLAG, original);
  await admin.context().close();
});

test("a roll from Discord, a session and a recap reach the table and the channel", async ({
  page,
  browser,
}) => {
  test.setTimeout(240_000);
  const suffix = uniqueSuffix().replace(/\W/g, "");
  const worldId = await registerAndCreateWorld(
    page,
    `Discord ${suffix}`,
    "e2ediscord",
  );
  const gmId = await myId(page);
  register(worldId, gmId, suffix);
  const player = await inviteAndJoinAsPlayer(
    browser,
    page,
    worldId,
    "e2ediscordp",
  );

  try {
    await test.step("the Game Master starts and ends a session in the world frame", async () => {
      await page.goto(`/world/${worldId}`);
      const toggle = page.getByTestId("world-session-toggle");
      await expect(toggle).toHaveText("Start session");
      await toggle.click();
      await expect(toggle).toHaveText("End session");
      await expect(toggle).toHaveAttribute("data-in-progress", "true");
      await toggle.click();
      await expect(toggle).toHaveText("Start session");

      await player.goto(`/world/${worldId}`);
      await expect(player.getByTestId("play-button")).toBeVisible();
      await expect(player.getByTestId("world-session-toggle")).toHaveCount(0);
    });

    await test.step("a roll asked from Discord is on the table, from Discord", async () => {
      await clickPlay(page);
      await waitForPlayView(page);
      await openChat(page);
      psql(
        `INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
           VALUES (gen_random_uuid(), 'i${suffix}', 'roll', 'd${suffix}', 'g${suffix}', 'c${suffix}',
                   '{"expression": "1d20+3", "secret_to_gm": false}');
         SELECT pg_notify('discord_requests', 'wake');`,
      );
      const entry = page.getByTestId("roll-entry");
      await expect(entry).toHaveCount(1, { timeout: 20_000 });
      await expect(entry.getByTestId("roll-source")).toHaveText("from Discord");
    });

    await test.step("the Game Master posts a recap to Discord, once", async () => {
      await page.goto(`/world/${worldId}/lore/recaps`);
      await page.getByTestId("lore-recap-new").click();
      const form = page.getByTestId("lore-recap-form");
      await form.getByTestId("lore-recap-title").fill("Into the crypt");
      await form.getByTestId("lore-recap-body").fill("We went down.");
      await form.getByTestId("lore-recap-save").click();
      await expect(form).toHaveCount(0);

      const post = page.getByTestId("lore-recap-post-discord");
      await post.click();
      const status = page.getByTestId("lore-recap-post-discord-status");
      await expect(status).toHaveText("Posted to Discord.");
      await post.click();
      await expect(status).toHaveText("Already posted to Discord.");

      await player.goto(`/world/${worldId}/lore/recaps`);
      await expect(player.getByTestId("lore-recap")).toHaveCount(1);
      await expect(player.getByTestId("lore-recap-post-discord")).toHaveCount(
        0,
      );
    });

    expect(posts(worldId)).toEqual([
      "session_started",
      "session_ended",
      "roll",
      "recap",
    ]);
  } finally {
    await player.context().close();
  }
});
