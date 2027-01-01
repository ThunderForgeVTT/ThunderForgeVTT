import { expect, test, type Page } from "./fixtures/test";
import { expectNoAxeViolations } from "./fixtures/axe";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";
import { expectNoSidewaysScroll } from "./fixtures/layout";

/**
 * Spec 132, part 2: where an actor is from and whom it belongs to.
 *
 * A Game Master sets several at once from the gallery, a player sets their
 * own character's, and a place's lore page lists who lives there. A player
 * never reads the name of an entry, or of an NPC, that is hidden from them.
 */

const PHONE = { width: 390, height: 844 };
const SECRET_BAND = "The Ashen Hand";

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<{ data?: T; errors?: { message: string }[] }>(
    page,
    query,
    variables,
  );
  if (result.errors?.length || !result.data) {
    throw new Error(`refused: ${JSON.stringify(result.errors ?? result)}`);
  }
  return result.data;
}

async function makeActor(
  gm: Page,
  worldId: string,
  label: string,
  isNpc: boolean,
) {
  const { createActor } = await must<{ createActor: { id: string } }>(
    gm,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label, isNpc } },
  );
  return createActor.id;
}

async function makeEntry(
  gm: Page,
  worldId: string,
  title: string,
  kind: "location" | "faction",
  hidden = false,
) {
  const { createLoreEntry } = await must<{ createLoreEntry: { id: string } }>(
    gm,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, content: `About ${title}.`, hidden } },
  );
  await must(
    gm,
    `mutation ($input: SetLoreEntryKindInput!) { setLoreEntryKind(input: $input) { id } }`,
    { input: { loreEntryId: createLoreEntry.id, kind } },
  );
  return createLoreEntry.id;
}

async function openActors(page: Page, worldId: string, choice = "") {
  await page.goto(`/world/${worldId}/actors${choice}`);
  await expect(page.getByTestId("actors-gallery")).toBeVisible({
    timeout: 15_000,
  });
}

const cardOf = (page: Page, actorId: string) =>
  page.getByTestId(`actor-${actorId}`);

async function openWorld(gm: Page) {
  const worldId = await registerAndCreateWorld(
    gm,
    `Belonging ${uniqueSuffix()}`,
    "belonggm",
  );
  return {
    worldId,
    rook: await makeActor(gm, worldId, "Rook", false),
    innkeeper: await makeActor(gm, worldId, "Mirella Brandt", true),
    lurker: await makeActor(gm, worldId, "Vorlaine the Unseen", true),
    harbor: await makeEntry(gm, worldId, "Gull Harbor", "location"),
    band: await makeEntry(gm, worldId, SECRET_BAND, "faction", true),
  };
}

test("home towns and factions are set in the gallery and reach a player only as far as they may read", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(150_000);
  const world = await openWorld(gm);
  await must(
    gm,
    `mutation ($actorId: UUID!) {
      setActorVisibleToPlayers(actorId: $actorId, visible: true) { id }
    }`,
    { actorId: world.innkeeper },
  );
  const player = await inviteAndJoinAsPlayer(
    browser,
    gm,
    world.worldId,
    "belongpc",
  );

  await test.step("several actors get a home town from the lore at once", async () => {
    await openActors(gm, world.worldId);
    await gm.getByTestId("actors-select").click();
    for (const name of ["Rook", "Mirella Brandt", "Vorlaine the Unseen"]) {
      await gm.getByRole("checkbox", { name: `Select ${name}` }).check();
    }
    await gm.getByTestId("actors-set-home").click();
    const dialog = gm.getByTestId("set-affiliation-dialog");
    await dialog.getByTestId("affiliation-home").fill("gull");
    await expect(dialog.getByRole("option")).toHaveText(["Gull Harbor"]);
    await gm.keyboard.press("ArrowDown");
    await gm.keyboard.press("Enter");
    await expect(dialog.getByTestId("affiliation-home-hint")).toContainText(
      "Linked to the lore entry",
    );
    await expectNoAxeViolations(gm);
    await dialog.getByTestId("set-affiliation-confirm").click();
    await expect(dialog).toHaveCount(0);
    await expect(cardOf(gm, world.rook).getByTestId("actor-home")).toHaveText(
      /Gull Harbor/,
    );
  });

  await test.step("a faction only the Game Master may read stays theirs", async () => {
    await must(
      gm,
      `mutation ($input: SetActorsAffiliationInput!) { setActorsAffiliation(input: $input) }`,
      {
        input: {
          actorIds: [world.innkeeper],
          kind: "FACTION",
          loreEntryId: world.band,
        },
      },
    );
    await expect(
      cardOf(gm, world.innkeeper).getByTestId("actor-faction"),
    ).toHaveText(new RegExp(SECRET_BAND));

    const heard: string[] = [];
    player.on("response", async (response) => {
      if (response.url().includes("/graphql")) {
        heard.push(await response.text().catch(() => ""));
      }
    });
    await openActors(player, world.worldId);
    const card = cardOf(player, world.innkeeper);
    await expect(card.getByTestId("actor-home")).toHaveText(/Gull Harbor/);
    await expect(card.getByTestId("actor-faction")).toHaveCount(0);
    await expect(player.getByTestId("actors-select")).toHaveCount(0);

    await player.goto(`/world/${world.worldId}/lore/${world.harbor}/view`);
    await expect(player.getByTestId("lore-residents")).toContainText(
      "Mirella Brandt",
    );
    expect(heard.join("\n")).toContain("Gull Harbor");
    expect(heard.join("\n")).not.toContain(SECRET_BAND);
    expect(heard.join("\n")).not.toContain("Vorlaine");
  });

  await test.step("the place lists everyone for the Game Master, and leads to them", async () => {
    await gm.goto(`/world/${world.worldId}/lore/${world.harbor}/view`);
    const residents = gm.getByTestId("lore-residents");
    await expect(residents.getByRole("link")).toHaveCount(3);
    await residents.getByRole("link", { name: "Rook" }).click();
    await expect(gm).toHaveURL(new RegExp(`/actor/${world.rook}/view$`));
    await expect(gm.getByTestId("actor-home")).toHaveText("Gull Harbor");
  });

  await test.step("search and the address find who is from there", async () => {
    await openActors(gm, world.worldId);
    await gm.getByTestId("actors-search").fill("ashen");
    await expect(gm.getByTestId("actors-count")).toHaveText("1 of 3 actors");
    await openActors(gm, world.worldId, "?sort=home&group=home");
    await expect(
      gm.getByRole("heading", { name: /^Gull Harbor/ }).first(),
    ).toBeVisible();
  });
});

test("a player says where the character they play is from, and nothing about any other", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(150_000);
  const world = await openWorld(gm);
  const wren = await makeActor(gm, world.worldId, "Wren", false);
  const player = await inviteAndJoinAsPlayer(
    browser,
    gm,
    world.worldId,
    "belongpc",
  );
  await must(
    gm,
    `mutation ($actorId: UUID!) { setActorAvailability(actorId: $actorId, available: true) { __typename } }`,
    { actorId: world.rook },
  );
  await must(
    player,
    `mutation ($worldId: UUID!, $actorId: UUID!) { claimActor(worldId: $worldId, actorId: $actorId) { __typename } }`,
    { worldId: world.worldId, actorId: world.rook },
  );

  await test.step("on a phone, from the character's own page", async () => {
    await player.setViewportSize(PHONE);
    await player.goto(`/world/${world.worldId}/actor/${world.rook}/edit`);
    await player.getByTestId("affiliation-home").fill("The Low Road");
    await player.getByTestId("affiliation-faction").fill("ashen");
    // An entry they may not read is not offered.
    await expect(player.getByTestId("affiliation-faction-option")).toHaveCount(
      0,
    );
    await player.getByTestId("affiliation-faction").fill("");
    await expectNoSidewaysScroll(player);
    await player.getByRole("button", { name: "Save", exact: true }).click();
    await expect(player.getByText("Saved.")).toBeVisible();
    await player.goto(`/world/${world.worldId}/actor/${world.rook}/view`);
    await expect(player.getByTestId("actor-home")).toHaveText("The Low Road");
  });

  await test.step("the Game Master sees it, and the server refuses any other", async () => {
    await openActors(gm, world.worldId);
    await expect(cardOf(gm, world.rook).getByTestId("actor-home")).toHaveText(
      /The Low Road/,
    );
    const attempt = (actorId: string, rest: object) =>
      graphql<{ errors?: { message: string }[] }>(
        player,
        `
          mutation ($input: SetActorsAffiliationInput!) {
            setActorsAffiliation(input: $input)
          }
        `,
        { input: { actorIds: [actorId], kind: "HOME", ...rest } },
      ).then((answer) => answer.errors?.[0]?.message);
    expect(await attempt(wren, { text: "Fen" })).toContain(
      "the character you play, no other",
    );
    expect(await attempt(world.lurker, { text: "Fen" })).toBe(
      "Actor not found",
    );
    expect(await attempt(world.rook, { loreEntryId: world.band })).toBe(
      "Choose a place or faction from this world's lore",
    );
  });

  await test.step("on a touch phone the page keeps its width and a card's menu answers a tap", async () => {
    await must(
      gm,
      `mutation ($input: SetActorsAffiliationInput!) { setActorsAffiliation(input: $input) }`,
      { input: { actorIds: [wren], kind: "HOME", text: "Fen" } },
    );
    // Only a mobile context widens its page for text that escapes a scroller.
    const context = await browser.newContext({
      viewport: PHONE,
      isMobile: true,
      hasTouch: true,
      storageState: await gm.context().storageState(),
    });
    const phone = await context.newPage();
    await phone.goto(gm.url());
    await expect(cardOf(phone, wren).getByTestId("actor-home")).toHaveText(
      /Fen/,
    );
    expect(await phone.evaluate(() => window.innerWidth)).toBe(PHONE.width);
    await phone.getByTestId(`actor-menu-${wren}`).tap();
    await phone.getByTestId("actor-action-convert").tap();
    await expect(phone.getByTestId("convert-actor-dialog")).toBeVisible();
    await context.close();
  });

  await test.step("the Game Master takes it away again", async () => {
    await gm.setViewportSize(PHONE);
    await gm.getByTestId("actors-select").click();
    await gm.getByRole("checkbox", { name: "Select Rook" }).check();
    await gm.getByTestId("actors-set-home").click();
    await gm.getByTestId("affiliation-home").fill("");
    // The open list is above the button: closing it must not lose the press.
    await expect(gm.getByTestId("affiliation-home-option")).toHaveCount(1);
    await gm.getByRole("button", { name: "Remove home town" }).click();
    await expect(gm.getByTestId("set-affiliation-dialog")).toHaveCount(0);
    await expect(cardOf(gm, world.rook).getByTestId("actor-home")).toHaveCount(
      0,
    );
    await expectNoSidewaysScroll(gm);
    await expectNoAxeViolations(gm);
  });
});
