/**
 * Spec 118 US8: a private character. Without a sign-in it is not found; with
 * one saved on Connections it downloads; when D&D Beyond stops accepting the
 * sign-in, the import fails once with the reason, and Connections says it was
 * refused.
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
import { claimNamedCharacter, openImport } from "./fixtures/sheetImport";
import { expect, test } from "./fixtures/test";

test.describe.configure({ mode: "serial" });
withDndBeyondOn();

test("a private character imports with a saved sign-in; an expired one fails with the reason", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(300_000);
  const worldId = await registerAndCreateWorld(
    gm,
    `E2E DDB Private ${uniqueSuffix()}`,
  );
  await setWorldSystem(gm, worldId, "dnd5e");
  const { player, actorId } = await claimNamedCharacter(browser, gm, worldId);
  try {
    await connectUsername(player, `e2e_${uniqueSuffix()}`.slice(0, 30));

    // No sign-in yet: the private character is not found.
    await openImport(player, worldId, actorId);
    await startFromLink(player, STUB.privateWizard);
    const reason = player.getByTestId("dndbeyond-job-reason");
    await expect(reason).toHaveAttribute("data-code", "NOT_FOUND", {
      timeout: 60_000,
    });

    // With one, it downloads (the second request carries it).
    await player.goto("/settings/connections#dndbeyond");
    await player.getByTestId("dndbeyond-session").fill(STUB.session);
    await player.getByTestId("dndbeyond-session-save").click();
    await expect(player.getByTestId("dndbeyond-session-status")).toBeVisible();
    await openImport(player, worldId, actorId);
    await startFromLink(player, STUB.privateWizard);
    await expect(player.getByTestId("sheet-import-fields")).toBeVisible({
      timeout: 60_000,
    });
    expect((await stubCalls()).some((c) => c.withSession)).toBe(true);
    await player.getByTestId("sheet-import-decline").click();

    // D&D Beyond signs the person out: one failure, with the reason.
    await stubControl("session", { value: null });
    await openImport(player, worldId, actorId);
    await startFromLink(player, STUB.privateWizard);
    await expect(reason).toHaveAttribute("data-code", "SESSION_EXPIRED", {
      timeout: 60_000,
    });
    await expect(reason).toHaveText(
      "Sign-in to D&D Beyond expired: update it on Connections.",
    );
    await player.goto("/settings/connections#dndbeyond");
    await expect(player.getByTestId("dndbeyond-session-status")).toContainText(
      "refused",
    );

    // Removed: gone, and nothing comes back.
    await player.getByTestId("dndbeyond-session-remove").click();
    await expect(player.getByTestId("dndbeyond-session-status")).toHaveCount(0);
  } finally {
    await stubControl("reset");
    await player.context().close();
  }
});
