import type { Page } from "@playwright/test";
import type { Screen } from "./screens";

/** Filled in by the demo-host phase (T013, T018). */
export async function seedDemoWorld(page: Page, screen: Screen): Promise<void> {
  throw new Error(
    `demo-hosted routes are not wired yet (${page.url()}, ${screen.content})`,
  );
}
