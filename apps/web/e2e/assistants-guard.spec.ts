/**
 * Spec 107 US6: whatever an assistant is granted, nothing that runs the
 * table or deletes is a tool. ThunderForge never runs a game for anyone;
 * assistants help a human Game Master.
 *
 * The server's surface tests hold the schema to this; this spec checks the
 * served endpoint does too, holding every scope there is.
 */
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import { registerAndCreateWorld, uniqueSuffix } from "./fixtures/helpers";
import { expect, test } from "./fixtures/test";

const ALL_SCOPES =
  "world:read lore:write characters:write items:write objectives:write source:write";

/** Running the table, and deleting outside `content:delete`: never a tool. */
const NEVER = [
  "rollDice",
  "rollCheck",
  "rerollRoll",
  "updateToken",
  "moveOwnToken",
  "advanceTurn",
  "startCombat",
  "setObjectiveStatus",
  "settleObjectiveTask",
  "grantReward",
  "pauseWorldPlay",
  "sendChatMessage",
  "deleteLoreEntry",
  "deleteItem",
  "deleteWorld",
];

test("an assistant holding every write scope is offered nothing that runs the table or deletes", async ({
  page,
  browser,
}) => {
  test.setTimeout(90_000);
  await switchAssistantsOn(browser);
  const worldId = await registerAndCreateWorld(
    page,
    `Assistant Guard ${uniqueSuffix()}`,
    "e2eassistguard",
  );
  const assistant = await connectAssistant(page, ALL_SCOPES, [
    { worldId, perspective: "game_master" },
  ]);
  try {
    const names = (await assistant.listTools()).map((t) => t.name);
    expect(names.length).toBeGreaterThan(0);
    for (const field of NEVER) {
      expect(names, `${field} is offered`).not.toContain(field);
    }
    for (const field of ["rollDice", "deleteLoreEntry"]) {
      const result = await assistant.callTool(field, { worldId });
      expect(result.isError).toBe(true);
      expect(result.content[0]?.text).toBe(`unknown tool: ${field}`);
    }
  } finally {
    await assistant.close();
  }
  // Removal comes only with its own scope, and never reaches a world itself.
  const remover = await connectAssistant(page, "world:read content:delete", [
    { worldId, perspective: "game_master" },
  ]);
  try {
    const names = (await remover.listTools()).map((t) => t.name);
    expect(names).toContain("deleteLoreEntry");
    expect(names).toContain("removeInventoryEntry");
    for (const field of ["deleteWorld", "deleteScene", "deleteToken", "rollDice"]) {
      expect(names, `${field} is offered`).not.toContain(field);
    }
  } finally {
    await remover.close();
  }
});
