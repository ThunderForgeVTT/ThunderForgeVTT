/**
 * Spec 117: an assistant works through a world's lore with the light tools,
 * as a stock MCP client calls them: it finds entries, reads one, edits it
 * by quoting, tries an edit first, compares revisions and reads a section,
 * and the person sees the edit as ordinary lore.
 */
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import { registerAndCreateWorld, uniqueSuffix } from "./fixtures/helpers";
import { expect, test } from "./fixtures/test";

interface Summary {
  id: string;
  title: string;
  currentRevisionId: string | null;
  hasCover: boolean;
  excerpt: string | null;
}
interface Page {
  nodes: Summary[];
  nextCursor: string | null;
}
interface Entry {
  id: string;
  title: string;
  content: string;
  currentRevisionId: string;
}
interface Edit {
  saved: boolean;
  applied: number;
  currentRevisionId: string;
  diff: string;
  addedLinks: { target: string; entryId: string | null; broken: boolean }[];
}

const QUARTER = [
  "# The Tower Quarter",
  "",
  "Three bridges cross the canal.",
  "",
  "## Trade",
  "",
  "Wool, mostly.",
  "",
  "## People",
  "",
  "Weavers and their guild.",
  "",
].join("\n");

test("an assistant finds, reads and edits lore without loading it all", async ({
  page,
  browser,
}) => {
  await switchAssistantsOn(browser);
  const suffix = uniqueSuffix();
  const worldId = await registerAndCreateWorld(
    page,
    `Lore Tools ${suffix}`,
    "e2elortools",
  );
  const assistant = await connectAssistant(
    page,
    "world:read lore:write",
    [{ worldId, perspective: "game_master" }],
    "Claude",
  );

  const tools = (await assistant.listTools()).map((t) => t.name);
  expect(tools).toEqual(
    expect.arrayContaining([
      "loreEntryById",
      "searchLoreEntries",
      "loreEntryIndex",
      "loreEntriesByIds",
      "editLoreEntry",
      "loreRevisionDiff",
      "loreEntrySection",
    ]),
  );
  expect(tools).not.toContain("searchLore");

  const quarterWrite = await assistant.callJson<Record<string, unknown>>(
    "createLoreEntry",
    { input: { worldId, title: "Tower Quarter", content: QUARTER } },
  );
  // A write answers lightly: never the text back.
  expect(quarterWrite).not.toHaveProperty("content");
  expect(quarterWrite).not.toHaveProperty("renderedHtml");
  await assistant.callJson("createLoreEntry", {
    input: { worldId, title: "Guild of Weavers", content: "Old." },
  });

  const found = await assistant.callJson<Page>("searchLoreEntries", {
    worldId,
    query: "bridges",
  });
  expect(found.nodes.map((n) => n.title)).toEqual(["Tower Quarter"]);
  expect(found.nodes[0].excerpt).toContain("Three bridges");
  expect(found.nodes[0]).not.toHaveProperty("content");
  const quarterId = found.nodes[0].id;

  const index = await assistant.callJson<Page>("loreEntryIndex", {
    worldId,
    imagery: "NO_COVER",
  });
  expect(index.nodes.map((n) => n.title)).toEqual([
    "Guild of Weavers",
    "Tower Quarter",
  ]);

  const read = await assistant.callJson<Entry>("loreEntryById", {
    worldId,
    id: quarterId,
  });
  expect(read.content).toBe(QUARTER);
  const before = read.currentRevisionId;

  const dry = await assistant.callJson<Edit>("editLoreEntry", {
    input: {
      loreEntryId: quarterId,
      baseRevisionId: before,
      replacements: [
        {
          oldText: "Weavers and their guild.",
          newText: "The [[Guild of Weavers]].",
        },
      ],
      dryRun: true,
    },
  });
  expect(dry.saved).toBe(false);
  expect(dry.diff).toContain("+The [[Guild of Weavers]].");
  expect(dry.addedLinks).toEqual([
    expect.objectContaining({ target: "Guild of Weavers", broken: false }),
  ]);

  const saved = await assistant.callJson<Edit>("editLoreEntry", {
    input: {
      loreEntryId: quarterId,
      baseRevisionId: before,
      replacements: [
        { oldText: "Three bridges", newText: "Four bridges" },
        {
          oldText: "Weavers and their guild.",
          newText: "The [[Guild of Weavers]].",
        },
      ],
    },
  });
  expect(saved.saved).toBe(true);
  expect(saved.applied).toBe(2);
  expect(saved).not.toHaveProperty("content");

  // Editing from the old revision again is refused, not merged.
  const stale = await assistant.callTool("editLoreEntry", {
    input: {
      loreEntryId: quarterId,
      baseRevisionId: before,
      replacements: [{ oldText: "Wool", newText: "Salt" }],
    },
  });
  expect(stale.isError).toBe(true);

  const diff = await assistant.callJson<{ diff: string }>("loreRevisionDiff", {
    worldId,
    fromRevisionId: before,
  });
  expect(diff.diff).toContain("-Three bridges cross the canal.");
  expect(diff.diff).toContain("+Four bridges cross the canal.");

  const section = await assistant.callJson<{
    found: boolean;
    markdown: string;
  }>("loreEntrySection", { worldId, loreEntryId: quarterId, heading: "trade" });
  expect(section).toEqual(
    expect.objectContaining({
      found: true,
      markdown: "## Trade\n\nWool, mostly.\n\n",
    }),
  );

  const batch = await assistant.callJson<{
    entries: Summary[];
    notFound: string[];
  }>("loreEntriesByIds", {
    worldId,
    ids: [quarterId, "00000000-0000-7000-8000-000000000000"],
  });
  expect(batch.entries.map((e) => e.currentRevisionId)).toEqual([
    saved.currentRevisionId,
  ]);
  expect(batch.notFound).toEqual(["00000000-0000-7000-8000-000000000000"]);
  await assistant.close();

  // The person sees the edit as ordinary lore, linked.
  await page.goto(`/world/${worldId}/lore/${quarterId}/view`);
  await expect(page.getByText("Four bridges cross the canal.")).toBeVisible();
  await expect(
    page
      .getByTestId("lore-markdown-rendered")
      .getByRole("link", { name: "Guild of Weavers" }),
  ).toBeVisible();
});
