/**
 * Spec 118 US5 and US6, through a Game Master's assistant connection: start an
 * import from a D&D Beyond link, read its review, apply it with the plan's
 * fingerprint, set the link; delete an actor no player holds, and be refused
 * on a claimed one. The Game Master deletes the claimed one in the app.
 */
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import {
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  characterLink,
  connectUsername,
  STUB,
  withDndBeyondOn,
} from "./fixtures/dndBeyond";
import {
  claimNamedCharacter,
  createNpc,
  importsOf,
} from "./fixtures/sheetImport";
import { expect, test } from "./fixtures/test";

test.describe.configure({ mode: "serial" });
withDndBeyondOn();

interface Job {
  id: string;
  state: string;
  reasonCode: string | null;
}

test("a Game Master's assistant imports, links and deletes; a claimed actor is refused", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(300_000);
  await switchAssistantsOn(browser);
  const worldId = await registerAndCreateWorld(
    gm,
    `E2E DDB Assistant ${uniqueSuffix()}`,
  );
  await setWorldSystem(gm, worldId, "dnd5e");
  const npc = await createNpc(gm, worldId, "dnd5e");
  const { player, actorId: claimed } = await claimNamedCharacter(
    browser,
    gm,
    worldId,
  );
  await connectUsername(gm, `e2e_${uniqueSuffix()}`.slice(0, 30));

  const assistant = await connectAssistant(
    gm,
    "world:read characters:write content:delete",
    [{ worldId, perspective: "game_master" }],
    "Claude",
  );
  try {
    // Start, wait for the review, read it, apply it.
    const started = await assistant.callJson<Job>("startDndBeyondImport", {
      input: { actorId: npc, link: characterLink(STUB.fighter) },
    });
    let job = started;
    await expect
      .poll(
        async () => {
          job = await assistant.callJson<Job>("dndBeyondImportJob", {
            jobId: started.id,
          });
          return job.state;
        },
        { timeout: 60_000 },
      )
      .toBe("READY_FOR_REVIEW");
    const review = await assistant.callJson<{ planHash: string }>(
      "dndBeyondImportReview",
      { jobId: started.id },
    );
    // Spec 119 FR-060: the assistant reads the plan itself, the same plan
    // the review page shows, and accepts with its fingerprint.
    const plan = await assistant.callJson<{
      planHash: string;
      fields: { target: string }[];
      content: {
        name: string;
        link?: { grantedBy: string[]; quantity: number | null };
      }[];
    }>("dndBeyondImportPlan", { jobId: started.id });
    expect(plan.planHash).toBe(review.planHash);
    expect(plan.fields.length).toBeGreaterThan(0);
    expect(plan.content.length).toBeGreaterThan(0);
    // Each row says how the actor has it (spec 119 T085), so an assistant
    // can show quantities and uses before it accepts.
    expect(plan.content.every((row) => row.link !== undefined)).toBe(true);
    expect(plan.content.some((row) => (row.link?.quantity ?? 0) > 1)).toBe(
      true,
    );
    await assistant.callJson<Job>("acceptDndBeyondImport", {
      input: {
        jobId: started.id,
        planHash: plan.planHash,
        overwritePlayState: [],
        clearDescription: false,
      },
    });
    await expect
      .poll(
        async () =>
          (
            await assistant.callJson<Job>("dndBeyondImportJob", {
              jobId: started.id,
            })
          ).state,
        { timeout: 60_000 },
      )
      .toBe("DONE");
    expect(await importsOf(gm, npc)).toHaveLength(1);

    // The link the import set, changed by the assistant.
    const set = await assistant.callJson<string | null>(
      "setActorDndBeyondLink",
      {
        actorId: npc,
        link: characterLink(STUB.cleric),
      },
    );
    expect(set).toBe(characterLink(STUB.cleric));

    // A claimed character is refused, with the reason.
    const refused = await assistant.callTool("deleteActor", {
      actorId: claimed,
    });
    expect(refused.isError).toBe(true);
    expect(refused.content[0]?.text).toMatch(/holds or has claimed/);

    // One no player holds is deleted.
    expect(
      await assistant.callJson<boolean>("deleteActor", { actorId: npc }),
    ).toBe(true);

    // The player is offered no Delete, even on their own character.
    await player.goto(`/world/${worldId}/actor/${claimed}/view`);
    await expect(player.getByTestId("actor-back")).toBeVisible({
      timeout: 15_000,
    });
    await expect(player.getByTestId("actor-delete")).toHaveCount(0);

    // The Game Master deletes the claimed one in the app, after confirming.
    await gm.goto(`/world/${worldId}/actor/${claimed}/view`);
    gm.once("dialog", (dialog) => {
      expect(dialog.message()).toContain("tokens");
      void dialog.accept();
    });
    await gm.getByTestId("actor-delete").click();
    await gm.waitForURL(new RegExp(`/world/${worldId}$`), { timeout: 15_000 });
  } finally {
    await assistant.close();
    await player.context().close();
  }
});
