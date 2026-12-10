import type { Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { WORLDS_DIR } from "./record";
import type { Screen } from "./screens";

/**
 * Spec 104 T013/T018: world pages render from the demo's in-browser backend,
 * which reads its world from `localStorage` before it would build the seed.
 * The worlds are the demo's own seed per content set, written as JSON by
 * `apps/demo/scripts/layout-worlds.mjs` in this suite's global setup; an app
 * may not import another app's code (spec 065), so this reads the files.
 */

/** The seeded world's id (`seedId(2, 1)` in `apps/demo/src/seed/world.ts`). */
export const DEMO_WORLD = "d0000000-0000-4000-0002-000000000001";

const STORAGE_KEY = "thunderforge-demo:v4";
const worlds = new Map<string, string>();

function world(content: Screen["content"]): string {
  let json = worlds.get(content);
  if (!json) {
    json = readFileSync(join(WORLDS_DIR, `${content}.json`), "utf8");
    const id = (JSON.parse(json) as { world: { id: string } }).world.id;
    if (id !== DEMO_WORLD) {
      throw new Error(
        `the demo's seeded world is ${id}, not ${DEMO_WORLD}: update DEMO_WORLD`,
      );
    }
    worlds.set(content, json);
  }
  return json;
}

/** Writes the world for `screen.content` before the page's first script. */
export async function seedDemoWorld(page: Page, screen: Screen): Promise<void> {
  await page.addInitScript(
    ([key, value, viewer]) => {
      // Once per tab: a reload keeps what the page itself saved since.
      if (!sessionStorage.getItem("layout-fit:seeded")) {
        localStorage.setItem(key, value);
        sessionStorage.setItem("layout-fit:seeded", "1");
      }
      // The demo renders for the GM or the seeded player (spec 081 R7).
      sessionStorage.setItem("thunderforge-demo:viewer", viewer);
    },
    [
      STORAGE_KEY,
      world(screen.content),
      screen.role === "player" ? "player" : "gm",
    ] as const,
  );
}
