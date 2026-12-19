import { mkdirSync } from "node:fs";
import path from "node:path";
import { expect, type Page } from "./test";
import { must } from "../../playtest/table";

/**
 * Spec 120: what the `actor-modes-*` specs share. A character made through
 * the API, its sheet slots written directly, and the one-place screenshot
 * switch (`SPEC120_SHOTS=<dir>`), so the owner can look at the pages the
 * specs proved.
 */

/** Notes a player might write, and two things nobody should be able to run. */
export const MARKDOWN_NOTES = [
  "## Allies",
  "",
  "**Mirt** owes us a favour; *Laeral* does not.",
  "",
  "- the Yawning Portal",
  "- [ ] find the map",
  "",
  '<img src="x" onerror="window.__spec120Pwned = 1">',
  "<script>window.__spec120Pwned = 2</script>",
].join("\n");

export async function createCharacter(
  page: Page,
  worldId: string,
  input: { label: string; isNpc?: boolean; gameSystemId: string },
): Promise<string> {
  const { createActor } = await must<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, isNpc: false, ...input } },
  );
  return createActor.id;
}

export async function writeSlot(
  page: Page,
  actorId: string,
  dataType: string,
  data: Record<string, unknown>,
  gameSystemId = "dnd5e",
): Promise<void> {
  await must(
    page,
    `mutation ($input: GraphQLUpdateActorSystemDataInput!) {
      updateActorSystemData(input: $input) { id }
    }`,
    { input: { actorId, gameSystemId, dataType, data } },
  );
}

/** A 5e character with notes, a backstory and a purse; no spells. */
export async function fillFifthEdition(
  page: Page,
  actorId: string,
): Promise<void> {
  await writeSlot(page, actorId, "trait_data", {
    class: "Fighter",
    level: 3,
    notes: MARKDOWN_NOTES,
    backstory:
      "Raised on the **Sword Coast**, she left the guild after the fire. A very long unbroken word follows: Thisisaveryveryveryveryveryveryveryverylongwordthatmustwrap.",
    ideals: "Freedom.",
  });
}

export async function slotOf(
  page: Page,
  actorId: string,
  slot: "resourceData" | "traitData",
): Promise<Record<string, unknown>> {
  const { actorSystemData } = await must<{
    actorSystemData: Record<string, unknown> | null;
  }>(
    page,
    `query ($actorId: UUID!) {
      actorSystemData(actorId: $actorId) { resourceData traitData }
    }`,
    { actorId },
  );
  const value = actorSystemData?.[slot] ?? {};
  return (typeof value === "string" ? JSON.parse(value) : value) as Record<
    string,
    unknown
  >;
}

export async function actorOf(
  page: Page,
  worldId: string,
  actorId: string,
): Promise<{ label: string; description: string | null }> {
  const { worldActors } = await must<{
    worldActors: { id: string; label: string; description: string | null }[];
  }>(
    page,
    `query ($worldId: UUID!) {
      worldActors(worldId: $worldId) { id label description }
    }`,
    { worldId },
  );
  const actor = worldActors.find((found) => found.id === actorId);
  if (!actor) throw new Error(`actor ${actorId} not in the roster`);
  return actor;
}

/** Open a character page in a mode and wait for its header. */
export async function openCharacter(
  page: Page,
  worldId: string,
  actorId: string,
  mode: "view" | "edit",
): Promise<void> {
  await page.goto(`/world/${worldId}/actor/${actorId}/${mode}`);
  await expect(page.getByTestId("actor-header")).toBeVisible({
    timeout: 15_000,
  });
}

/** Write a full-page screenshot when `SPEC120_SHOTS` names a directory. */
export async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.SPEC120_SHOTS;
  if (!dir) return;
  mkdirSync(dir, { recursive: true });
  await page.screenshot({
    path: path.join(dir, `${name}.png`),
    fullPage: true,
  });
}

/**
 * Record every passage layer the page draws (spec 120 US6), with its motion,
 * so a spec can assert on a fade that lasts less than a second.
 */
export async function watchPassages(page: Page): Promise<void> {
  await page.evaluate(() => {
    const seen: string[] = [];
    (window as unknown as { __passages: string[] }).__passages = seen;
    const note = (el: Element) => {
      const id = el.getAttribute("data-testid");
      if (id?.startsWith("character-passage-")) {
        seen.push(`${id}:${el.getAttribute("data-motion")}`);
      }
    };
    new MutationObserver((records) => {
      for (const record of records) {
        record.addedNodes.forEach((node) => {
          if (node instanceof Element) {
            note(node);
            node.querySelectorAll("[data-testid]").forEach(note);
          }
        });
      }
    }).observe(document.body, { childList: true, subtree: true });
  });
}

export function passagesSeen(page: Page): Promise<string[]> {
  return page.evaluate(
    () => (window as unknown as { __passages?: string[] }).__passages ?? [],
  );
}
