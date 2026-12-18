/**
 * Spec 118 US2: the GM's placeholder for a player is filled from D&D Beyond.
 * The player types the name they want and clears the placeholder's
 * description; the claim stays; the GM's rollback puts the description back.
 */
import {
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  connectUsername,
  startFromLink,
  STUB,
  withDndBeyondOn,
} from "./fixtures/dndBeyond";
import { claimNamedCharacter, openImport } from "./fixtures/sheetImport";
import { must } from "../playtest/table";
import { expect, test, type Page } from "./fixtures/test";

test.describe.configure({ mode: "serial" });
withDndBeyondOn();

const PLACEHOLDER = "A quiet apprentice; the GM will fill this in.";

async function actorNow(page: Page, worldId: string, actorId: string) {
  const { worldActors } = await must<{
    worldActors: { id: string; label: string; description: string | null }[];
  }>(
    page,
    `query ($worldId: UUID!) { worldActors(worldId: $worldId) { id label description } }`,
    { worldId },
  );
  return worldActors.find((a) => a.id === actorId)!;
}

test("a placeholder is filled with a typed name and a cleared description; rollback restores it", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(300_000);
  const worldId = await registerAndCreateWorld(
    gm,
    `E2E DDB Placeholder ${uniqueSuffix()}`,
  );
  await setWorldSystem(gm, worldId, "dnd5e");
  const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
  try {
    await must(
      gm,
      `mutation ($input: UpdateActorInput!) { updateActor(input: $input) { id } }`,
      { input: { actorId, description: PLACEHOLDER } },
    );

    await connectUsername(player, `e2e_${uniqueSuffix()}`.slice(0, 30));
    await openImport(player, worldId, actorId);
    await startFromLink(player, STUB.fighter);
    await expect(player.getByTestId("sheet-import-fields")).toBeVisible({
      timeout: 60_000,
    });

    // The name: typed, as a correction. The description: cleared.
    await player.getByTestId("sheet-import-type-name").fill("Ex");
    await player.getByTestId("sheet-import-use-name").click();
    await expect(
      player.getByTestId("sheet-import-field-identity.name"),
    ).toHaveAttribute("data-certainty", "corrected", { timeout: 15_000 });
    await expect(player.getByTestId("sheet-import-placeholder")).toContainText(
      PLACEHOLDER,
    );
    await player.getByTestId("sheet-import-clear-description").check();
    await player.getByTestId("sheet-import-accept").click();
    await player.waitForURL(new RegExp(`/actor/${actorId}/view`), {
      timeout: 60_000,
    });

    const filled = await actorNow(gm, worldId, actorId);
    expect(filled.label).toBe("Ex");
    expect(filled.description).toBeNull();
    const { myActorClaim } = await must<{
      myActorClaim: { actorId: string } | null;
    }>(
      player,
      `query ($worldId: UUID!) { myActorClaim(worldId: $worldId) { actorId } }`,
      { worldId },
    );
    expect(myActorClaim?.actorId).toBe(actorId);

    // The GM rolls the import back: the placeholder's words return.
    await gm.goto(`/world/${worldId}/actor/${actorId}/view`);
    const newest = gm.getByTestId("import-history-row").first();
    await expect(newest).toBeVisible({ timeout: 15_000 });
    await newest.getByTestId("import-history-rollback").click();
    await newest.getByTestId("import-history-confirm-rollback").click();
    await expect(gm.getByTestId("import-history-row").first()).toHaveAttribute(
      "data-kind",
      "rollback",
      { timeout: 15_000 },
    );
    expect((await actorNow(gm, worldId, actorId)).description).toBe(
      PLACEHOLDER,
    );
  } finally {
    await player.context().close();
  }
});
