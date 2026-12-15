/**
 * Spec 107 US5: an assistant brings source material in through its person.
 *
 * It cannot send a PDF; it asks for a link, and the person opens it in their
 * own browser, where the ordinary import reads the book. The link works for
 * that person alone, once. The assistant then reads the book through the
 * tagged compendium reads, and writes its own notes into a collection.
 *
 * The book is built here rather than shipped, as in `library-book-list`: a
 * real book is copyrighted, and a binary fixture tells nobody what it holds.
 */
import type { Page } from "@playwright/test";

import {
  connectThroughConsent,
  switchAssistantsOn,
} from "./fixtures/assistants";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import { expect, test } from "./fixtures/test";

function pdfOf(lines: string[]): string {
  const content = lines.join("\n");
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let pdf = "%PDF-1.4\n";
  const offsets: number[] = [];
  objects.forEach((body, index) => {
    offsets.push(pdf.length);
    pdf += `${index + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = pdf.length;
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets) {
    pdf += `${offset.toString().padStart(10, "0")} 00000 n \n`;
  }
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return pdf;
}

/** One creature, as the dnd5e creature pattern declares it. */
const BESTIARY = pdfOf([
  "BT /F1 18 Tf 72 720 Td (GOBLIN) Tj ET",
  "BT /F1 9 Tf 72 700 Td (Small humanoid, neutral evil) Tj ET",
  "BT /F1 9 Tf 72 686 Td (Armor Class 15) Tj ET",
  "BT /F1 9 Tf 72 672 Td (Hit Points 7) Tj ET",
]);
const BOOK = "Abbey Bestiary.pdf";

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
  if (result.errors) throw new Error(JSON.stringify(result.errors));
  return result.data as T;
}

test("an assistant's import link brings a book in through its person, who alone may open it, once", async ({
  page,
  browser,
}) => {
  test.setTimeout(300_000);
  await switchAssistantsOn(browser);
  const worldName = `Assistant Source ${uniqueSuffix()}`;
  const worldId = await registerAndCreateWorld(page, worldName, "e2eassistsrc");
  await setWorldSystem(page, worldId, "dnd5e");
  const { client } = await connectThroughConsent(
    page,
    worldName,
    "As Game Master",
    "world:read source:write",
  );

  // A tool answers its field's value.
  const link = await client.callJson<{ url: string; expiresAt: string }>(
    "assistantImportLink",
    { worldId },
  );
  const url = new URL(link.url);
  expect(url.pathname).toBe("/library");
  expect(url.searchParams.get("world")).toBe(worldId);
  const path = `${url.pathname}${url.search}`;

  await test.step("another person's session gets the refusal", async () => {
    const stranger = await inviteAndJoinAsPlayer(browser, page, worldId);
    try {
      await stranger.goto(path);
      await expect(stranger.getByTestId("assistant-import-refused")).toHaveText(
        "This import link is not one of yours.",
      );
    } finally {
      await stranger.context().close();
    }
  });

  await test.step("its person opens it to the import, with the world named, once", async () => {
    await page.goto(path);
    await expect(page.getByTestId("assistant-import-world")).toHaveText(
      worldName,
    );
    await expect(page).toHaveURL(/\/library$/);
    const again = await page.context().newPage();
    await again.goto(path);
    await expect(again.getByTestId("assistant-import-refused")).toHaveText(
      "This import link has already been used.",
    );
    await again.close();
  });

  let compendiumId = "";
  await test.step("the book is read in the browser, recorded, and switched on in the world", async () => {
    await page.getByTestId("import-system").selectOption("dnd5e");
    await page.getByTestId("import-file").setInputFiles({
      name: BOOK,
      mimeType: "application/pdf",
      buffer: Buffer.from(BESTIARY, "latin1"),
    });
    await expect(page.getByTestId("found-total")).toBeVisible({
      timeout: 120_000,
    });
    await page.getByTestId("submit-import").click();
    await expect(page.getByTestId("library-shelf")).toContainText(BOOK, {
      timeout: 60_000,
    });
    await page.getByTestId("assistant-import-switch-on").click();
    await expect(page.getByTestId("assistant-import-done")).toContainText(
      worldName,
    );
    const href = await page
      .getByTestId("library-shelf")
      .getByTestId("open-book")
      .first()
      .getAttribute("href");
    compendiumId = /\/library\/([^/]+)$/.exec(href ?? "")?.[1] ?? "";
    expect(compendiumId).not.toBe("");

    const { myAssistantConnections } = await must<{
      myAssistantConnections: { usage: { bytesWritten: number } }[];
    }>(page, `{ myAssistantConnections { usage { bytesWritten } } }`, {});
    expect(myAssistantConnections[0]!.usage.bytesWritten).toBeGreaterThan(0);
  });

  await test.step("the assistant reads the book", async () => {
    const compendiumEntries = await client.callJson<{
      entries: { name: string }[];
    }>("compendiumEntries", { compendiumId });
    expect(
      compendiumEntries.entries.map((e) => e.name.toLowerCase()),
    ).toContain("goblin");
  });

  await test.step("it writes tagged entries into a collection", async () => {
    const { createShelfCollection } = await must<{
      createShelfCollection: { id: string };
    }>(
      page,
      `mutation ($title: String!, $systemId: String!) {
         createShelfCollection(title: $title, systemId: $systemId) { id }
       }`,
      { title: "Abbey notes", systemId: "dnd5e" },
    );
    const collectionId = createShelfCollection.id;
    await client.callJson("writeShelfCollectionEntry", {
      collectionId,
      kind: "creature",
      name: "Crypt Ghoul",
      proseText: "It waits beneath the chapel.",
    });
    const { compendiumEntries } = await must<{
      compendiumEntries: {
        entries: { name: string; aiAssisted: { client: string } | null }[];
      };
    }>(
      page,
      `query ($id: UUID!) {
         compendiumEntries(compendiumId: $id) {
           entries {
             name
             aiAssisted {
               client
             }
           }
         }
       }`,
      { id: collectionId },
    );
    const ghoul = compendiumEntries.entries.find(
      (e) => e.name === "Crypt Ghoul",
    );
    expect(ghoul?.aiAssisted?.client).toBe("E2E Assistant");
  });
});
