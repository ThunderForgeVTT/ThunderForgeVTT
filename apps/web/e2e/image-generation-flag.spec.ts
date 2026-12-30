import { expect, test, type Page } from "./fixtures/test";
import { writeSettingOrThrow } from "./fixtures/admin";
import { graphql, registerAndCreateWorld } from "./fixtures/helpers";
import { FLAG, flagOnForSpec, REFERENCES_FLAG } from "./fixtures/localAi";
import { ONE_PIXEL_PNG } from "./fixtures/tokenAuthoring";

/**
 * Spec 112 US6: `feature.image_generation` off hides Generate and the
 * Local AI suites section of the Connections page (spec 114), and the server
 * refuses; on brings the section back. Generate itself also waits for a
 * connected suite (spec 114 FR-018), which the portrait spec proves.
 *
 * Spec 129 FR-052: `feature.picture_references` is a second switch under it.
 * Off hides reference pictures and keeps them; the rest stays as it was.
 */

let admin: Page;
let restore: (() => Promise<void>) | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  const on = await flagOnForSpec(browser);
  test.skip(on.fixed, `${FLAG} is fixed by the environment`);
  admin = on.admin;
  restore = on.restore;
});

test.afterAll(async () => {
  if (restore) await restore();
});

async function keyRefusal(page: Page): Promise<string> {
  const result = await graphql<{ errors?: { message: string }[] }>(
    page,
    `
      mutation {
        createLocalAiKey(name: "flag check") {
          secret
        }
      }
    `,
    {},
  );
  return (result.errors ?? []).map((e) => e.message).join("; ");
}

async function createActor(page: Page, worldId: string, label: string) {
  const created = await graphql<{ data: { createActor: { id: string } } }>(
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
  return created.data.createActor.id;
}

test("off hides Generate and the connect, and the server refuses; on brings the connect back", async ({
  page,
}) => {
  const worldId = await registerAndCreateWorld(page, "Flagged Pictures");
  const actorId = await createActor(page, worldId, "Brannoc");

  await writeSettingOrThrow(admin, FLAG, "false");
  expect(await keyRefusal(page)).not.toBe("");
  // Spec 114: the one Connections card stays while the flag is off.
  await page.goto("/welcome");
  await expect(page.getByTestId("welcome-connections")).toBeVisible();
  await page.goto("/settings/local-ai");
  await expect(page.getByTestId("connections-kind-off")).toBeVisible();
  await expect(page.getByTestId("connections-section-local-ai")).toHaveCount(0);
  await expect(page.getByTestId("local-ai-key-create")).toHaveCount(0);
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await expect(page.getByTestId("actor-imagery-panel")).toBeVisible();
  await expect(page.getByTestId("generate-image-actor-portrait")).toHaveCount(
    0,
  );

  await writeSettingOrThrow(admin, FLAG, "true");
  expect(await keyRefusal(page)).toBe("");
  // On, but no suite connected: still no Generate (spec 114 FR-018). The
  // portrait spec proves it appears once a suite connects.
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await expect(page.getByTestId("actor-imagery-panel")).toBeVisible();
  await expect(page.getByTestId("generate-image-actor-portrait")).toHaveCount(
    0,
  );
  await page.goto("/settings/local-ai");
  await expect(page.getByTestId("connections-section-local-ai")).toBeVisible();
  await expect(page.getByTestId("local-ai-key-create")).toBeVisible();
  await expect(page.getByTestId("connections-kind-off")).toHaveCount(0);
  await page.goto("/welcome");
  await expect(page.getByTestId("welcome-connections")).toBeVisible();
});

test("reference pictures have their own switch, which hides and keeps them", async ({
  browser,
  page,
}) => {
  const references = await flagOnForSpec(browser, REFERENCES_FLAG);
  try {
    test.skip(
      references.fixed,
      `${REFERENCES_FLAG} is fixed by the environment`,
    );
    await writeSettingOrThrow(admin, FLAG, "true");
    await admin.goto("/admin/image-generation");
    await expect(admin.getByTestId("picture-references-switch")).toBeVisible();

    const worldId = await registerAndCreateWorld(page, "Kept Sheets");
    const actorId = await createActor(page, worldId, "Isolde");
    const edit = `/world/${worldId}/actor/${actorId}/edit`;
    await page.goto(edit);
    const panel = page.getByTestId("reference-sheet-panel");
    await panel.getByTestId("reference-sheet-subject").fill("a tall woman");
    await panel.getByTestId("reference-sheet-input").setInputFiles({
      name: "sheet.png",
      mimeType: "image/png",
      buffer: ONE_PIXEL_PNG,
    });
    await expect(panel.getByTestId("reference-sheet-picture")).toBeVisible();

    // Its own switch off, then the one it sits under: gone either way, and
    // the character's ordinary pictures are as they were.
    for (const flag of [REFERENCES_FLAG, FLAG]) {
      await writeSettingOrThrow(admin, flag, "false");
      await page.goto(edit);
      await expect(page.getByTestId("actor-imagery-panel")).toBeVisible();
      await expect(panel).toHaveCount(0);
      await writeSettingOrThrow(admin, flag, "true");
      await page.goto(edit);
      await expect(panel.getByTestId("reference-sheet-picture")).toBeVisible();
      await expect(panel.getByTestId("reference-sheet-subject")).toHaveValue(
        "a tall woman",
      );
    }
  } finally {
    await references.restore();
  }
});
