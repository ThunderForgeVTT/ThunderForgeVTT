import { execFileSync, type ChildProcess } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import type { Locator, Page, TestInfo } from "@playwright/test";
import { expect, test } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  REFERENCES_FLAG,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";
import { ONE_PIXEL_PNG } from "./fixtures/tokenAuthoring";

/**
 * Spec 129: pictures painted from approved references. What the generator
 * was really given is read from the test worker's own log.
 */

const restores: (() => Promise<void>)[] = [];
let worker: ChildProcess | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  test.skip(
    !workerBuilt(),
    `build the worker first: cargo build -p thunderforge-local-ai (${workerBinary()})`,
  );
  for (const flag of [undefined, REFERENCES_FLAG]) {
    const on = await flagOnForSpec(browser, flag);
    test.skip(on.fixed, "a switch is fixed by the environment");
    restores.push(on.restore);
  }
});

test.afterEach(async () => {
  await stopWorker(worker);
  worker = null;
});

test.afterAll(async () => {
  for (const restore of restores.reverse()) await restore();
});

async function createActor(page: Page, worldId: string, label: string) {
  const result = await graphql<{ data: { createActor: { id: string } } }>(
    page,
    `
      mutation ($input: CreateActorInput!) {
        createActor(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, label, isNpc: false } },
  );
  return result.data.createActor.id;
}

/** How many reference pictures each request so far carried, in order. */
function given(log: string): number[] {
  if (!existsSync(log)) return [];
  return readFileSync(log, "utf8")
    .trim()
    .split("\n")
    .map((line) => (JSON.parse(line) as { references: string[] }).references)
    .map((references) => references.length);
}

function logFile(info: TestInfo): string {
  return info.outputPath("requests.jsonl");
}

/** Asks in the open dialog, and waits for the finished picture. */
async function generate(page: Page, words: string) {
  const dialog = page.getByTestId("generate-image-dialog");
  await dialog.getByTestId("generate-image-prompt").fill(words);
  await dialog.getByTestId("generate-image-submit").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
}

/** Spec 131: "Is the character a woman, a man or something else?" */
async function answer(within: Locator, choice: string, words?: string) {
  await within.getByRole("radio", { name: choice, exact: true }).check();
  if (words)
    await within.getByLabel("In your own words (optional)").fill(words);
}

/** Every request's words so far, as the generator was given them. */
function painted(log: string): string[] {
  return readFileSync(log, "utf8")
    .trim()
    .split("\n")
    .map((line) => (JSON.parse(line) as { prompt: string }).prompt);
}

/** A sheet from before the question was asked; nothing in the product can
 * make one any more. */
function forgetAnswer(actorId: string) {
  if (!/^[0-9a-f-]{36}$/i.test(actorId)) throw new Error("not an id");
  execFileSync(
    "docker",
    [
      "exec",
      process.env.THUNDERFORGE_POSTGRES_CONTAINER ?? "thunderforge-postgres",
      "psql",
      "-U",
      process.env.THUNDERFORGE_DB_USER ?? "postgres",
      "-d",
      process.env.THUNDERFORGE_DB_NAME ?? "thunderforge",
      "-v",
      "ON_ERROR_STOP=1",
      "-c",
      `UPDATE actor_reference_sheets SET depicted_as = NULL, depicted_words = NULL WHERE actor_id = '${actorId}'`,
    ],
    { stdio: "pipe" },
  );
}

async function uploadSheet(page: Page, subject: string) {
  const panel = page.getByTestId("reference-sheet-panel");
  await panel.getByTestId("reference-sheet-subject").fill(subject);
  await answer(panel, "Something else");
  await panel.getByTestId("reference-sheet-input").setInputFiles({
    name: "sheet.png",
    mimeType: "image/png",
    buffer: ONE_PIXEL_PNG,
  });
  await expect(panel.getByTestId("reference-sheet-picture")).toBeVisible({
    timeout: 15_000,
  });
}

test("a character's sheet is drawn and approved, and its portraits are painted from it", async ({
  page,
  baseURL,
}, info) => {
  const log = logFile(info);
  const worldId = await registerAndCreateWorld(page, "Same Faces");
  const actorId = await createActor(page, worldId, "Maren Vale");
  worker = startWorker(baseURL!, await createKey(page, "e2e sheets"), { log });
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);

  const panel = page.getByTestId("reference-sheet-panel");
  await expect(panel.getByTestId("reference-sheet-none")).toBeVisible();
  const draw = panel.getByTestId("generate-image-actor_sheet-image");
  await expect(draw).toBeEnabled({ timeout: 30_000 });
  await draw.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await dialog
    .getByTestId("generate-image-subject")
    .fill("a tall red head in dented silver plate");
  // The clothes and pose may stay empty; the answer may not.
  const submit = dialog.getByTestId("generate-image-submit");
  await dialog.getByLabel("Clothes and pose (optional)").fill("");
  await expect(submit).toBeDisabled();
  await answer(dialog, "Woman");
  await expect(submit).toBeEnabled();
  await generate(page, "");
  // Finished, and not the character's until it is approved.
  await expect(panel.getByTestId("reference-sheet-picture")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Approve as reference" }).click();
  await expect(dialog).toBeHidden();
  await expect(panel.getByTestId("reference-sheet-picture")).toBeVisible({
    timeout: 15_000,
  });
  await expect(panel.getByTestId("reference-sheet-version")).toHaveText(
    "Version 1",
  );
  expect(given(log)).toEqual([0]);

  // The portrait starts from the sheet without being asked to.
  await page.getByTestId("generate-image-actor-portrait").click();
  const chips = dialog.getByTestId("reference-chip");
  await expect(chips).toHaveCount(1);
  await expect(chips).toContainText("Maren Vale");
  await generate(page, "by the fire");
  expect(given(log)).toEqual([0, 1]);
  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();
  await expect(page.getByTestId("actor-imagery-preview-portrait")).toBeVisible({
    timeout: 15_000,
  });

  // Turned off, the next one carries nothing.
  await page.getByTestId("generate-image-actor-token").click();
  await expect(chips).toHaveCount(1);
  await dialog.getByTestId("reference-chip-remove").click();
  await expect(chips).toHaveCount(0);
  await generate(page, "in the rain");
  expect(given(log)).toEqual([0, 1, 0]);
  // Said once, and in the sheet and the portrait painted from it alike.
  const said = painted(log);
  for (const words of said.slice(0, 2))
    expect(words).toContain("woman, a tall red head in dented silver plate");
  expect(said[2]).not.toContain("woman");
});

test("a sheet from before the question is answered without a new version, and the next picture says it", async ({
  page,
  baseURL,
}, info) => {
  const log = logFile(info);
  const worldId = await registerAndCreateWorld(page, "Older Faces");
  const actorId = await createActor(page, worldId, "Unit Nine");
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await uploadSheet(page, "a tall figure with glowing eyes");
  forgetAnswer(actorId);
  await page.reload();

  const panel = page.getByTestId("reference-sheet-panel");
  const unanswered = panel.getByTestId("reference-sheet-unanswered");
  await expect(unanswered).toBeVisible();
  await expect(panel.getByRole("radio", { checked: true })).toHaveCount(0);

  // A description that says otherwise is pointed out, and refuses nothing.
  const subject = panel.getByTestId("reference-sheet-subject");
  const notice = panel.getByTestId("reference-sheet-depicted-notice");
  await subject.fill("a tall woman with glowing eyes");
  await answer(panel, "Man");
  await expect(notice).toContainText("says otherwise than the answer");
  await subject.fill("a tall figure with glowing eyes");
  await answer(panel, "Something else", "a brass construct");
  await expect(notice).toBeEmpty();
  await panel.getByTestId("reference-sheet-subject-save").click();
  await expect(unanswered).toHaveCount(0);
  await expect(panel.getByTestId("reference-sheet-version")).toHaveText(
    "Version 1",
  );
  await page.reload();
  await expect(
    panel.getByRole("radio", { name: "Something else" }),
  ).toBeChecked();

  worker = startWorker(baseURL!, await createKey(page, "e2e older"), { log });
  const token = page.getByTestId("generate-image-actor-token");
  await expect(token).toBeEnabled({ timeout: 30_000 });
  await token.click();
  await generate(page, "at the gate");
  expect(given(log)).toEqual([1]);
  expect(painted(log)[0]).toContain(
    "brass construct, a tall figure with glowing eyes",
  );
});

test("an uploaded sheet is replaced and removed, and a player never sees it", async ({
  page,
  browser,
}) => {
  const worldId = await registerAndCreateWorld(page, "Uploaded Faces");
  const actorId = await createActor(page, worldId, "Issarel");
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  const panel = page.getByTestId("reference-sheet-panel");
  // Nothing to upload to before the character is described.
  await expect(panel.getByTestId("reference-sheet-input")).toBeDisabled();
  await uploadSheet(page, "an elf with braided white hair");
  const picture = panel.getByTestId("reference-sheet-picture");
  const first = await picture.getAttribute("src");

  const player = await inviteAndJoinAsPlayer(browser, page, worldId);
  try {
    expect((await page.request.get(first!)).status()).toBe(200);
    expect((await player.request.get(first!)).status()).toBe(404);
    const read = await graphql<{ errors?: { message: string }[] }>(
      player,
      `
        query ($actorId: UUID!) {
          actorReferenceSheet(actorId: $actorId) {
            subject
          }
        }
      `,
      { actorId },
    );
    expect(read.errors?.length).toBe(1);
  } finally {
    await player.context().close();
  }

  await uploadSheet(page, "an elf with braided white hair");
  await expect(panel.getByTestId("reference-sheet-version")).toHaveText(
    "Version 2",
  );
  await expect(picture).not.toHaveAttribute("src", first!);

  await panel.getByTestId("reference-sheet-remove").click();
  await expect(panel.getByTestId("reference-sheet-none")).toBeVisible();
  // The words stay for the next sheet.
  await expect(panel.getByTestId("reference-sheet-subject")).toHaveValue(
    "an elf with braided white hair",
  );
});

test("a generator that cannot use pictures says so, and is asked without them", async ({
  page,
  baseURL,
}, info) => {
  const log = logFile(info);
  const worldId = await registerAndCreateWorld(page, "Plain Generators");
  const actorId = await createActor(page, worldId, "Odo");
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await uploadSheet(page, "a stout baker");
  worker = startWorker(baseURL!, await createKey(page, "e2e plain"), {
    log,
    noReferences: true,
  });
  const button = page.getByTestId("generate-image-actor-portrait");
  await expect(button).toBeEnabled({ timeout: 30_000 });
  await button.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await dialog.getByTestId("generate-image-prompt").fill("at the oven");
  await expect(dialog.getByTestId("generate-image-cannot")).toBeVisible();
  await expect(dialog.getByTestId("generate-image-submit")).toBeDisabled();
  await dialog.getByTestId("generate-image-without-references").click();
  await expect(dialog.getByTestId("reference-chip")).toHaveCount(0);
  await generate(page, "at the oven");
  expect(given(log)).toEqual([0]);
});

async function setKind(page: Page, loreEntryId: string, kind: string) {
  await graphql(
    page,
    `
      mutation ($input: SetLoreEntryKindInput!) {
        setLoreEntryKind(input: $input) {
          id
        }
      }
    `,
    { input: { loreEntryId, kind } },
  );
}

/** A location, made through the API, open on its edit page. */
async function openPlace(page: Page, worldId: string, title: string) {
  const made = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title, content: "" } },
  );
  const entryId = made.data.createLoreEntry.id;
  await setKind(page, entryId, "location");
  await page.goto(`/world/${worldId}/lore/${entryId}/edit`);
  return entryId;
}

async function addView(page: Page, name: string, words: string) {
  const editor = page.getByTestId("place-views");
  await editor.getByTestId("place-view-new").fill(name);
  await editor.getByTestId("place-view-new-words").fill(words);
  await editor.getByTestId("place-view-add").click();
  await expect(
    editor.getByTestId("place-view").last().getByTestId("place-view-name"),
  ).toHaveValue(name);
}

test("a location's views are drawn, ordered and painted from", async ({
  page,
  baseURL,
}, info) => {
  const log = logFile(info);
  const worldId = await registerAndCreateWorld(page, "Same Places");
  await openPlace(page, worldId, "Hollow Keep");
  worker = startWorker(baseURL!, await createKey(page, "e2e views"), { log });

  await addView(page, "The gate", "an iron gate between two leaning towers");
  await addView(page, "The yard", "a cobbled yard with a dry well");
  const views = page.getByTestId("place-view");
  const names = page.getByTestId("place-view-name");
  await expect(views.getByTestId("place-view-none")).toHaveCount(2);

  // Drawn from the view's own words, and the view's once approved.
  const draw = views.nth(0).getByTestId("generate-image-place_view-image");
  await expect(draw).toBeEnabled({ timeout: 30_000 });
  await draw.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await expect(dialog.getByTestId("generate-image-prompt")).toHaveValue(
    "an iron gate between two leaning towers",
  );
  await generate(page, "an iron gate, half open");
  await expect(page.getByTestId("place-view-picture")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Approve as reference" }).click();
  await expect(dialog).toBeHidden();
  await expect(views.nth(0).getByTestId("place-view-picture")).toBeVisible({
    timeout: 15_000,
  });
  await expect(views.nth(0).getByTestId("place-view-words")).toHaveValue(
    "an iron gate, half open",
  );
  await views.nth(1).getByTestId("place-view-input").setInputFiles({
    name: "yard.png",
    mimeType: "image/png",
    buffer: ONE_PIXEL_PNG,
  });
  await expect(views.nth(1).getByTestId("place-view-picture")).toBeVisible({
    timeout: 15_000,
  });

  // The first view is the one a picture of the place starts from.
  await views.nth(1).getByTestId("place-view-up").click();
  await expect(names.first()).toHaveValue("The yard");
  await page.getByTestId("generate-image-lore_entry-cover").click();
  const chips = dialog.getByTestId("reference-chip");
  await expect(chips).toHaveCount(1);
  await expect(chips).toContainText("The yard");
  await dialog
    .getByTestId("reference-view-choice")
    .selectOption({ label: "The gate" });
  await expect(chips).toHaveCount(1);
  await expect(chips).toContainText("The gate");
  await generate(page, "in the snow");
  expect(given(log)).toEqual([0, 1]);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();

  await views.first().getByTestId("place-view-remove").click();
  await expect(views).toHaveCount(1);
  await expect(names.first()).toHaveValue("The gate");
  await page.reload();
  await expect(names).toHaveCount(1);
  await expect(names.first()).toHaveValue("The gate");
});

test("a location takes twelve views, and an entry of another kind shows none", async ({
  page,
}) => {
  const worldId = await registerAndCreateWorld(page, "Counted Places");
  const entryId = await openPlace(page, worldId, "Long Road");
  for (let n = 1; n <= 12; n += 1)
    await graphql(
      page,
      `
        mutation ($entryId: UUID!, $name: String!) {
          addPlaceView(entryId: $entryId, name: $name, words: "a milestone") {
            id
          }
        }
      `,
      { entryId, name: `Mile ${n}` },
    );
  await page.reload();
  await expect(page.getByTestId("place-view")).toHaveCount(12);
  await expect(page.getByTestId("place-views-full")).toBeVisible();
  await expect(page.getByTestId("place-view-add")).toBeDisabled();

  await setKind(page, entryId, "item");
  await page.reload();
  await expect(page.getByTestId("lore-imagery-editor")).toBeVisible();
  await expect(page.getByTestId("place-views")).toHaveCount(0);
});

/** Uploads a sheet for `actorId` from its own page. */
async function giveSheet(page: Page, worldId: string, actorId: string) {
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await uploadSheet(page, "someone in a grey cloak");
}

test("a scene is painted from three characters and a place, and its record names them", async ({
  page,
  baseURL,
}, info) => {
  const log = logFile(info);
  const worldId = await registerAndCreateWorld(page, "The Full Cast");
  const cast = ["Anwen", "Brakk", "Corin", "Dagna"];
  const ids: string[] = [];
  for (const name of cast) ids.push(await createActor(page, worldId, name));
  for (const id of ids.slice(0, 3)) await giveSheet(page, worldId, id);
  await openPlace(page, worldId, "The Great Hall");
  await addView(page, "The dais", "a stone dais under torn banners");
  await page.getByTestId("place-view-input").setInputFiles({
    name: "dais.png",
    mimeType: "image/png",
    buffer: ONE_PIXEL_PNG,
  });
  await expect(page.getByTestId("place-view-picture")).toBeVisible({
    timeout: 15_000,
  });
  const recap = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title: "The argument", content: "" } },
  );
  worker = startWorker(baseURL!, await createKey(page, "e2e cast"), { log });
  await page.goto(
    `/world/${worldId}/lore/${recap.data.createLoreEntry.id}/edit`,
  );
  const cover = page.getByTestId("generate-image-lore_entry-cover");
  await expect(cover).toBeEnabled({ timeout: 30_000 });
  await cover.click();

  const dialog = page.getByTestId("generate-image-dialog");
  const choice = dialog.getByTestId("reference-add-choice");
  const chips = dialog.getByTestId("reference-chip");
  const add = async (name: string) => {
    await choice.selectOption({ label: name });
    await dialog.getByTestId("reference-add").click();
  };

  // One without a sheet is not added, and says where to draw one.
  await add("Dagna");
  const needed = dialog.getByTestId("reference-needed");
  await expect(needed).toContainText("Dagna has no approved reference sheet");
  await expect(needed.getByRole("link")).toHaveAttribute(
    "href",
    `/world/${worldId}/actor/${ids[3]}/edit`,
  );
  await expect(chips).toHaveCount(0);

  for (const [n, name] of cast.slice(0, 3).entries()) {
    await add(name);
    await expect(chips).toHaveCount(n + 1);
  }
  // No fourth character; a place still.
  await expect(dialog.getByTestId("reference-limit")).toBeVisible();
  await expect(choice.locator("option", { hasText: "Dagna" })).toHaveCount(0);
  await add("The Great Hall");
  await expect(chips).toHaveCount(4);

  await generate(page, "Anwen, Brakk and Corin argue in the great hall");
  expect(given(log)).toEqual([4]);
  await expect(dialog.getByTestId("generate-image-painted-from")).toContainText(
    "Anwen, sheet version 1; Brakk, sheet version 1; Corin, sheet version 1; The dais, view version 1",
  );
  await expect(dialog.getByTestId("generate-image-hidden")).toHaveCount(0);
  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();
});

test("a hidden character is used where players look only after a yes", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "The Hooded One");
  const made = await graphql<{ data: { createActor: { id: string } } }>(
    page,
    `
      mutation ($input: CreateActorInput!) {
        createActor(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, label: "The Hooded One", isNpc: true } },
  );
  await giveSheet(page, worldId, made.data.createActor.id);
  worker = startWorker(baseURL!, await createKey(page, "e2e hidden"));
  await openPlace(page, worldId, "The crossroads");
  const cover = page.getByTestId("generate-image-lore_entry-cover");
  await expect(cover).toBeEnabled({ timeout: 30_000 });
  await cover.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await dialog
    .getByTestId("reference-add-choice")
    .selectOption({ label: "The Hooded One" });
  await dialog.getByTestId("reference-add").click();
  await expect(dialog.getByTestId("reference-chip")).toHaveCount(1);
  await generate(page, "waiting under the gallows");

  const notice = dialog.getByTestId("generate-image-hidden");
  await expect(notice).toContainText("Players can't see The Hooded One yet");
  const use = dialog.getByTestId("generate-image-accept");
  await use.click();
  // Asked, not used.
  await expect(notice).toContainText("Use it anyway?");
  await expect(dialog).toBeVisible();
  await expect(use).toHaveText("Use it anyway");
  await use.click();
  await expect(dialog).toBeHidden();
});
