import { expect, test, type Browser, type Page } from "./fixtures/test";
import { expectNoAxeViolations } from "./fixtures/axe";
import { chooseActorAction } from "./fixtures/content";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import { expectNoSidewaysScroll } from "./fixtures/layout";

/**
 * Spec 132: everyone in the world in one gallery.
 *
 * It began with a Game Master who could not find the character nobody played,
 * so that is the first test: from the page to the character in the player's
 * hands. The rest is what the gallery promises around it: conversion both
 * ways, a choice that survives in the address, and nothing about a hidden NPC
 * reaching a player.
 */

const PHONE = { width: 390, height: 844 };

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

/** An actor with as much of a sheet as the gallery reads. */
async function makeActor(
  gm: Page,
  worldId: string,
  label: string,
  isNpc: boolean,
  traits?: Record<string, unknown>,
): Promise<string> {
  const { createActor } = await must<{ createActor: { id: string } }>(
    gm,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label, isNpc, gameSystemId: "dnd5e" } },
  );
  if (traits) {
    await must(
      gm,
      `mutation ($input: GraphQLUpdateActorSystemDataInput!) {
        updateActorSystemData(input: $input) { id }
      }`,
      {
        input: {
          actorId: createActor.id,
          gameSystemId: "dnd5e",
          dataType: "trait_data",
          data: traits,
        },
      },
    );
  }
  return createActor.id;
}

interface Cast {
  worldId: string;
  rook: string;
  wren: string;
  innkeeper: string;
  lurker: string;
}

/** Two characters nobody plays, an NPC players know and one they don't. */
async function openCast(gm: Page): Promise<Cast> {
  const worldId = await registerAndCreateWorld(
    gm,
    `Actors ${uniqueSuffix()}`,
    "actorsgm",
  );
  await setWorldSystem(gm, worldId, "dnd5e");
  const rook = await makeActor(gm, worldId, "Rook", false, {
    level: 5,
    class: "Rogue",
    race: "Halfling",
  });
  const wren = await makeActor(gm, worldId, "Wren", false, {
    level: 2,
    class: "Wizard",
    race: "Elf",
  });
  const innkeeper = await makeActor(gm, worldId, "Mirella Brandt", true);
  const lurker = await makeActor(gm, worldId, "Vorlaine the Unseen", true);
  await must(
    gm,
    `mutation ($actorId: UUID!) {
      setActorVisibleToPlayers(actorId: $actorId, visible: true) { id }
    }`,
    { actorId: innkeeper },
  );
  return { worldId, rook, wren, innkeeper, lurker };
}

async function openActors(page: Page, worldId: string, choice = "") {
  await page.goto(`/world/${worldId}/actors${choice}`);
  await expect(page.getByTestId("actors-gallery")).toBeVisible({
    timeout: 15_000,
  });
}

const cardOf = (page: Page, actorId: string) =>
  page.getByTestId(`actor-${actorId}`);

async function seatPlayer(browser: Browser, gm: Page, worldId: string) {
  return inviteAndJoinAsPlayer(browser, gm, worldId, "actorspc");
}

test("a Game Master finds the character nobody plays and gives it to a player", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(150_000);
  const cast = await openCast(gm);
  const player = await seatPlayer(browser, gm, cast.worldId);

  await test.step("an old link to the NPCs page lands on Actors", async () => {
    await gm.goto(`/world/${cast.worldId}/npcs`);
    await expect(gm).toHaveURL(
      new RegExp(`/world/${cast.worldId}/actors(\\?.*)?$`),
    );
    await expect(
      gm.getByRole("heading", { name: "Actors", exact: true }),
    ).toBeVisible();
  });

  await test.step("each card says what it is", async () => {
    await openActors(gm, cast.worldId);
    const rook = cardOf(gm, cast.rook);
    await expect(rook.getByTestId("actor-kind")).toHaveText("Player character");
    await expect(rook.getByTestId("actor-played-by")).toHaveText("Unassigned");
    await expect(rook).toContainText("Level 5 Halfling Rogue");
    const lurker = cardOf(gm, cast.lurker);
    await expect(lurker.getByTestId("actor-kind")).toHaveText("NPC");
    await expect(lurker.getByTestId("actor-seen")).toHaveText(
      "Hidden from players",
    );
    await expect(
      cardOf(gm, cast.innkeeper).getByTestId("actor-seen"),
    ).toHaveText("Players can see this");
  });

  await test.step("one tap leaves the unassigned characters, and the address keeps it", async () => {
    await gm.getByRole("button", { name: /^Unassigned characters/ }).click();
    await expect(gm.getByTestId("actors-count")).toHaveText("2 of 4 actors");
    await expect(cardOf(gm, cast.innkeeper)).toHaveCount(0);
    await gm.reload();
    await expect(gm.getByTestId("actors-count")).toHaveText("2 of 4 actors");
  });

  await test.step("giving it to the player assigns it", async () => {
    await gm.getByTestId(`actor-give-${cast.rook}`).click();
    await gm.getByTestId("give-actor-player").click();
    await expect(gm.getByTestId("give-actor-dialog")).toHaveCount(0);
    // It has a player now, so it leaves the unassigned ones.
    await expect(gm.getByTestId("actors-count")).toHaveText("1 of 4 actors");
    await openActors(gm, cast.worldId, "?show=characters");
    await expect(
      cardOf(gm, cast.rook).getByTestId("actor-played-by"),
    ).toContainText("actorspc");
  });

  await test.step("the party on the overview opens the character, for the player too", async () => {
    await player.goto(`/world/${cast.worldId}`);
    await player
      .getByTestId("party-seat-link")
      .filter({ hasText: "Rook" })
      .click();
    await expect(player).toHaveURL(new RegExp(`/actor/${cast.rook}/view$`));
  });

  await test.step("a character with a player can't become an NPC, and the server says what to do", async () => {
    const refused = await graphql<{ errors?: { message: string }[] }>(
      gm,
      `
        mutation ($actorId: UUID!) {
          convertActor(actorId: $actorId, isNpc: true) {
            id
          }
        }
      `,
      { actorId: cast.rook },
    );
    expect(refused.errors?.[0]?.message).toContain(
      "Free it from its player first",
    );
    const byPlayer = await graphql<{ errors?: { message: string }[] }>(
      player,
      `
        mutation ($actorId: UUID!) {
          convertActor(actorId: $actorId, isNpc: true) {
            id
          }
        }
      `,
      { actorId: cast.rook },
    );
    expect(byPlayer.errors?.[0]?.message).toContain("Only the Game Master");
  });

  await player.context().close();
});

test("a character becomes an NPC and comes back whole, while a player watches", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(150_000);
  const cast = await openCast(gm);
  const player = await seatPlayer(browser, gm, cast.worldId);
  await openActors(player, cast.worldId);
  await expect(cardOf(player, cast.wren)).toBeVisible();
  await openActors(gm, cast.worldId);

  await test.step("turned into an NPC, it leaves the player's gallery by itself", async () => {
    await chooseActorAction(gm, cast.wren, "convert");
    await expect(gm.getByTestId("convert-actor-dialog")).toContainText(
      "Players will no longer see Wren",
    );
    await gm.getByTestId("convert-actor-confirm").click();
    const card = cardOf(gm, cast.wren);
    await expect(card.getByTestId("actor-kind")).toHaveText("NPC");
    await expect(card.getByTestId("actor-seen")).toHaveText(
      "Hidden from players",
    );
    await expect(cardOf(player, cast.wren)).toHaveCount(0, {
      timeout: 15_000,
    });
  });

  await test.step("turned back, it is offered with its sheet as it was", async () => {
    await chooseActorAction(gm, cast.wren, "convert");
    await gm.getByTestId("convert-actor-confirm").click();
    const card = cardOf(gm, cast.wren);
    await expect(card.getByTestId("actor-kind")).toHaveText("Player character");
    await expect(card).toContainText("Level 2 Elf Wizard");
    await expect(cardOf(player, cast.wren)).toBeVisible({ timeout: 15_000 });
  });

  await player.context().close();
});

test("search, filters, sorting and the view narrow the gallery and survive a reload", async ({
  page: gm,
}) => {
  test.setTimeout(120_000);
  const cast = await openCast(gm);
  await openActors(gm, cast.worldId);

  await gm.getByTestId("actors-search").fill("mirella");
  await expect(gm.getByTestId("actors-count")).toHaveText("1 of 4 actors");
  await expect(gm).toHaveURL(/[?&]q=mirella/);

  await gm.getByTestId("actors-search").fill("nobody at all");
  await expect(gm.getByTestId("actors-no-match")).toBeVisible();
  await gm.getByTestId("actors-clear").click();
  await expect(gm.getByTestId("actors-count")).toHaveText("4 actors");

  await gm.getByTestId("actors-filter-class").click();
  await gm.getByRole("checkbox", { name: /Wizard/ }).click();
  await gm.keyboard.press("Escape");
  await expect(gm.getByTestId("actors-count")).toHaveText("1 of 4 actors");
  await gm.reload();
  await expect(gm.getByTestId("actors-count")).toHaveText("1 of 4 actors");
  await expect(gm.getByTestId("actors-active-filter")).toContainText("Wizard");
  await expect(cardOf(gm, cast.wren)).toBeVisible();
  // One tap on the filter's own chip takes it away.
  await gm.getByTestId("actors-active-filter").click();
  await expect(gm.getByTestId("actors-count")).toHaveText("4 actors");

  await gm.getByTestId("actors-sort").click();
  await gm.getByRole("option", { name: "Level" }).click();
  await expect(gm).toHaveURL(/[?&]sort=level/);

  await gm.getByTestId("actors-view-table").click();
  const gallery = gm.getByTestId("actors-gallery");
  await expect(gallery.getByRole("table").first()).toBeVisible();
  await expect(
    cardOf(gm, cast.rook).getByRole("cell", {
      name: "Player character",
      exact: true,
    }),
  ).toBeVisible();
  await gm.getByTestId("actors-portraits").click();
  await expect(gallery.locator("img")).toHaveCount(0);
  await expect(gm.getByTestId("actors-portraits")).toHaveText("Show portraits");
  await gm.reload();
  await expect(gallery.getByRole("table").first()).toBeVisible();
  await expect(gm.getByTestId("actors-portraits")).toHaveText("Show portraits");
});

test("a player's gallery never holds a hidden NPC, nor anything to run the world with", async ({
  page: gm,
  browser,
}) => {
  test.setTimeout(120_000);
  const cast = await openCast(gm);
  const player = await seatPlayer(browser, gm, cast.worldId);
  const received: string[] = [];
  player.on("response", (response) => {
    if (!response.url().includes("graphql")) return;
    void response
      .text()
      .then((body) => received.push(body))
      .catch(() => undefined);
  });

  await openActors(player, cast.worldId);
  await expect(cardOf(player, cast.innkeeper)).toBeVisible();
  await expect(player.getByTestId("actors-count")).toHaveText("3 actors");
  // An address a Game Master shared asks for more than a player gets.
  await player.goto(
    `/world/${cast.worldId}/actors?show=unassigned&visible=no&q=Vor`,
  );
  await expect(player.getByTestId("actors-no-match")).toBeVisible();
  await expect(player.getByTestId("actors-destination")).not.toContainText(
    "Vorlaine",
  );
  // The listener did see the gallery's answers, so the next two mean something.
  await expect.poll(() => received.join("\n")).toContain(cast.innkeeper);
  expect(received.join("\n")).not.toContain("Vorlaine");
  expect(received.join("\n")).not.toContain(cast.lurker);

  await openActors(player, cast.worldId);
  await expect(
    player.getByRole("button", { name: /^Unassigned characters/ }),
  ).toHaveCount(0);
  await expect(player.getByTestId("new-actor")).toHaveCount(0);
  await expect(player.getByTestId("actor-seen")).toHaveCount(0);
  await expect(player.getByTestId(`actor-give-${cast.rook}`)).toHaveCount(0);

  await player.context().close();
});

test("the gallery fits and is accessible on a desktop and on a phone", async ({
  page: gm,
}) => {
  test.setTimeout(120_000);
  const cast = await openCast(gm);
  for (const view of ["grid", "table"] as const) {
    await openActors(gm, cast.worldId);
    await gm.getByTestId(`actors-view-${view}`).click();
    await expectNoSidewaysScroll(gm, `actors, ${view}`);
    await expectNoAxeViolations(gm, '[data-testid="actors-destination"]');
  }
  await gm.getByTestId("actors-view-grid").click();

  await gm.setViewportSize(PHONE);
  await openActors(gm, cast.worldId);
  await expectNoSidewaysScroll(gm, "actors, phone");
  await expectNoAxeViolations(gm, '[data-testid="actors-destination"]');

  await gm.getByTestId("actors-filters-open").click();
  const sheet = gm.getByTestId("actors-filters-sheet");
  await expect(sheet).toBeVisible();
  await expectNoAxeViolations(gm, '[data-testid="actors-filters-sheet"]');
  await sheet.getByRole("checkbox", { name: /Rogue/ }).click();
  await gm.keyboard.press("Escape");
  await expect(sheet).toHaveCount(0);
  await expect(gm.getByTestId("actors-count")).toHaveText("1 of 4 actors");
  await expect(cardOf(gm, cast.rook)).toBeVisible();
});
