/**
 * Spec 118 US1: a player brings their character in from its D&D Beyond link.
 * The server downloads the sheet from the stand-in as a job; the page follows
 * the job to the same review as a file, and accepting applies it.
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
  stubCalls,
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

test.describe("Spec 118: importing from a D&D Beyond link", () => {
  test("no username points to Connections; a link reaches the review, and accepting writes the character", async ({
    page: gm,
    browser,
  }) => {
    test.setTimeout(300_000);
    const worldId = await registerAndCreateWorld(
      gm,
      `E2E DDB Link ${uniqueSuffix()}`,
    );
    await setWorldSystem(gm, worldId, "dnd5e");
    const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
    try {
      await openImport(player, worldId, actorId);
      await expect(player.getByTestId("dndbeyond-no-username")).toBeVisible();

      const username = `e2e_${uniqueSuffix()}`.slice(0, 30);
      await connectUsername(player, username);
      await openImport(player, worldId, actorId);
      await startFromLink(player, STUB.fighter);

      // The job's states arrive from the server; the review is spec 048's.
      await expect(player.getByTestId("dndbeyond-job")).toBeVisible();
      await expect(player.getByTestId("sheet-import-fields")).toBeVisible({
        timeout: 60_000,
      });
      const calls = await stubCalls();
      expect(calls.map((c) => c.path)).toContain(
        `/sheet-pdfs/${username}_${STUB.fighter}.pdf`,
      );
      expect(calls.every((c) => !c.withSession)).toBe(true);

      await player.getByTestId("sheet-import-accept").click();
      await player.waitForURL(new RegExp(`/actor/${actorId}/view`), {
        timeout: 60_000,
      });
      expect(await importsOf(player, actorId)).toHaveLength(1);
    } finally {
      await player.context().close();
    }
  });

  test("an unknown character and a file that is not a sheet fail with their reasons; a job can be cancelled", async ({
    page: gm,
    browser,
  }) => {
    test.setTimeout(300_000);
    const worldId = await registerAndCreateWorld(
      gm,
      `E2E DDB Fail ${uniqueSuffix()}`,
    );
    await setWorldSystem(gm, worldId, "dnd5e");
    const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
    try {
      await connectUsername(player, `e2e_${uniqueSuffix()}`.slice(0, 30));
      await openImport(player, worldId, actorId);

      // Spec 120 FR-032: the steps that make the PDF sit by the link field.
      const steps = player
        .getByTestId("dndbeyond-link-panel")
        .getByTestId("dndbeyond-export-steps");
      await expect(steps).toBeVisible();
      await expect(steps.getByRole("listitem")).toHaveText([
        /anvil icon/,
        "Choose What's Next.",
        "Choose Export as PDF.",
        /Paste the character's link here/,
      ]);

      await startFromLink(player, "170000099");
      const reason = player.getByTestId("dndbeyond-job-reason");
      await expect(reason).toHaveAttribute("data-code", "NOT_FOUND", {
        timeout: 60_000,
      });
      // FR-033: the failure leads with the same steps, then privacy.
      await expect(reason).toContainText(
        "D&D Beyond hasn't made this sheet's PDF yet",
      );
      await expect(reason).toContainText("Export as PDF");

      await startFromLink(player, STUB.notASheet);
      await expect(reason).toHaveAttribute(
        "data-code",
        "SHEET_NOT_RECOGNISED",
        {
          timeout: 60_000,
        },
      );

      // A download that never answers is cancelled by the person.
      await stubControl("mode", { mode: "stall" });
      await startFromLink(player, STUB.cleric);
      await player.getByTestId("dndbeyond-job-cancel").click();
      await expect(player.getByTestId("dndbeyond-job")).toHaveAttribute(
        "data-state",
        "CANCELLED",
        { timeout: 30_000 },
      );
      expect(await importsOf(player, actorId)).toHaveLength(0);
    } finally {
      await stubControl("mode", { mode: "normal" });
      await player.context().close();
    }
  });
});
