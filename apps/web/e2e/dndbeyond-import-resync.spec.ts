/**
 * Spec 118 US7: after an import the character keeps its D&D Beyond link.
 * When the sheet changes on D&D Beyond, Resync downloads it again and the
 * review is a re-import's; clearing the link takes Resync away.
 */
import {
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  characterLink,
  connectUsername,
  startFromLink,
  STUB,
  stubControl,
  withDndBeyondOn,
} from "./fixtures/dndBeyond";
import {
  claimNamedCharacter,
  importsOf,
  openImport,
} from "./fixtures/sheetImport";
import { expect, test } from "./fixtures/test";

test.describe.configure({ mode: "serial" });
withDndBeyondOn();

test("the link is kept, Resync shows what changed, and clearing the link removes Resync", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(300_000);
  const worldId = await registerAndCreateWorld(
    gm,
    `E2E DDB Resync ${uniqueSuffix()}`,
  );
  await setWorldSystem(gm, worldId, "dnd5e");
  const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
  try {
    await connectUsername(player, `e2e_${uniqueSuffix()}`.slice(0, 30));
    await openImport(player, worldId, actorId);
    await startFromLink(player, STUB.fighter);
    await expect(player.getByTestId("sheet-import-fields")).toBeVisible({
      timeout: 60_000,
    });
    await player.getByTestId("sheet-import-accept").click();
    await player.waitForURL(new RegExp(`/actor/${actorId}/view`), {
      timeout: 60_000,
    });

    // The link is on the character, in its edit mode's Sheet panel (spec 120).
    await player.goto(`/world/${worldId}/actor/${actorId}/edit`);
    await expect(player.getByTestId("actor-dndbeyond-link")).toHaveText(
      characterLink(STUB.fighter),
      { timeout: 15_000 },
    );

    // The sheet changes on D&D Beyond; Resync reviews the difference.
    await stubControl("character", {
      id: STUB.fighter,
      fixture: "fighter3-wizard2.pdf",
    });
    await player.getByTestId("actor-dndbeyond-resync").click();
    await expect(player.getByTestId("sheet-import-fields")).toBeVisible({
      timeout: 60_000,
    });
    await expect(
      player.getByRole("heading", { name: "What changes" }),
    ).toBeVisible();
    await player.getByTestId("sheet-import-accept").click();
    // The stand-in now serves another character's sheet (Isolde, not
    // Brannoc), so spec 120 asks before replacing; this resync replaces.
    await player.getByTestId("sheet-import-replace-confirm").click();
    await player.waitForURL(new RegExp(`/actor/${actorId}/view`), {
      timeout: 60_000,
    });
    expect(await importsOf(player, actorId)).toHaveLength(2);

    // Cleared: no link, no Resync.
    await player.goto(`/world/${worldId}/actor/${actorId}/edit`);
    await player.getByTestId("actor-dndbeyond-link-clear").click();
    await expect(player.getByTestId("actor-dndbeyond-link")).toHaveCount(0);
    await expect(player.getByTestId("actor-dndbeyond-resync")).toHaveCount(0);
  } finally {
    await stubControl("reset");
    await player.context().close();
  }
});
