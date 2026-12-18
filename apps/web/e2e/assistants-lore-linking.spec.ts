/**
 * Spec 113 US4: an assistant brings a Wiki.js export into a world, and
 * links what it wrote, through the MCP tools a stock client would call.
 *
 * The export is the fixture under `fixtures/wikijs/`: a dozen hand-written
 * pages and a hundred and more derived from them (SC-006). Every MCP call
 * the import makes is counted against SC-007's budget of five per page.
 */
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import {
  graphql,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";
import type { McpClient } from "./fixtures/mcpClient";
import { expect, test } from "./fixtures/test";
import {
  PNG_BASE64,
  type WikiPage,
  wikiPages,
} from "./fixtures/wikijs/generate";

interface ImportResult {
  outcome: string;
  entry?: { id: string; currentRevisionId: string | null } | null;
  notes: string[];
}

const SOURCE = "wiki.example";
const BUILT_IN: Record<string, string> = {
  "member of": "member_of",
  "enemy of": "enemy_of",
  "located in": "located_in",
  "parent of": "parent_of",
};

/**
 * Counts every call the server accepted, and waits out the per-connection
 * limit (300 a minute for the import tools, spec 113 FR-040; 60 for the
 * rest, spec 107 FR-032) as a well-behaved client does.
 */
class Counted {
  calls = 0;
  waits = 0;
  constructor(private readonly client: McpClient) {}
  async call<T>(name: string, args: Record<string, unknown>): Promise<T> {
    for (;;) {
      const result = await this.client.callTool(name, args);
      const text = result.content.find((c) => c.type === "text")?.text ?? "";
      const limited = /too many calls; try again in (\d+) seconds/.exec(text);
      if (result.isError && limited) {
        this.waits += 1;
        await new Promise((r) => setTimeout(r, Number(limited[1]) * 1000));
        continue;
      }
      if (result.isError) throw new Error(`${name}: ${text}`);
      this.calls += 1;
      return JSON.parse(text) as T;
    }
  }
}

function depth(path: string): number {
  return path.split("/").filter(Boolean).length;
}

test("an assistant brings in a wiki of more than a hundred pages, linked", async ({
  page,
  browser,
}) => {
  // About 260 calls, most of them imports at up to 300 a minute.
  test.setTimeout(1_200_000);
  await switchAssistantsOn(browser);
  const suffix = uniqueSuffix();
  const worldId = await registerAndCreateWorld(
    page,
    `Wiki Import ${suffix}`,
    "e2ewikiimport",
  );
  const origin = new URL(page.url()).origin;
  const client = await connectAssistant(
    page,
    "world:read lore:write",
    [{ worldId, perspective: "game_master" }],
    "Claude",
  );
  const assistant = new Counted(client);
  const pages: WikiPage[] = wikiPages();
  const lorePages = pages
    .filter((p) => !p.session)
    .sort((a, b) => depth(a.path) - depth(b.path));
  const sessions = pages.filter((p) => p.session);
  const ids = new Map<string, string>();

  await test.step("pages, parents first, each in one call", async () => {
    for (const wiki of lorePages) {
      const result = await assistant.call<ImportResult>("importLorePage", {
        input: {
          worldId,
          source: SOURCE,
          path: wiki.path,
          title: wiki.title,
          content: wiki.content,
          parentPath: wiki.parentPath,
          hidden: wiki.hidden,
          tags: wiki.tags,
          aliases: wiki.aliases,
        },
      });
      expect(result.outcome, wiki.path).toBe("CREATED");
      ids.set(wiki.path, result.entry!.id);
    }
  });

  await test.step("images by ticket, references replaced with the url", async () => {
    const bytes = Buffer.from(PNG_BASE64, "base64");
    for (const wiki of lorePages.filter((p) => p.images.length > 0)) {
      let content = wiki.content;
      for (const image of wiki.images) {
        const ticket = await assistant.call<{ url: string }>(
          "requestLoreImageUpload",
          { loreEntryId: ids.get(wiki.path) },
        );
        const put = await fetch(new URL(ticket.url, origin), {
          method: "PUT",
          headers: { "content-type": "image/png" },
          body: bytes,
        });
        expect(put.status, wiki.path).toBe(201);
        const stored = (await put.json()) as { url: string };
        content = content.replaceAll(`(${image})`, `(${stored.url})`);
      }
      const again = await assistant.call<ImportResult>("importLorePage", {
        input: {
          worldId,
          source: SOURCE,
          path: wiki.path,
          title: wiki.title,
          content,
          parentPath: wiki.parentPath,
          hidden: wiki.hidden,
        },
      });
      expect(again.outcome, wiki.path).toBe("UPDATED");
    }
  });

  await test.step("session notes as recaps", async () => {
    for (const wiki of sessions) {
      const result = await assistant.call<ImportResult>("importSessionRecap", {
        input: {
          worldId,
          source: SOURCE,
          path: wiki.path,
          title: wiki.title,
          body: wiki.content,
          playedOn: wiki.playedOn,
        },
      });
      expect(result.outcome).toBe("CREATED");
    }
  });

  const report = await test.step("page links become lore links", () =>
    assistant.call<{ entriesChanged: number; unresolvedPaths: string[] }>(
      "resolveImportedLoreLinks",
      { worldId, source: SOURCE },
    ));
  expect(report.unresolvedPaths).toEqual(["places/old-mill"]);

  await test.step("stated relationships, a world type for the one not built in", async () => {
    const custom = new Map<string, string>();
    for (const wiki of lorePages) {
      for (const relation of wiki.relations) {
        const wording = relation.type.toLowerCase();
        let type = BUILT_IN[wording];
        if (!type) {
          type = custom.get(wording) ?? "";
          if (!type) {
            const made = await assistant.call<{ key: string }>(
              "createLoreRelationshipType",
              {
                worldId,
                forward: wording,
                reverse: "has sworn",
                bothWays: false,
              },
            );
            type = made.key;
            custom.set(wording, type);
          }
        }
        await assistant.call("addLoreRelationship", {
          input: {
            sourceEntryId: ids.get(wiki.path),
            targetEntryId: ids.get(relation.path),
            type,
          },
        });
      }
    }
  });

  const pageCount = pages.length;
  await test.step(`at most five calls a page (SC-007): ${pageCount} pages`, () => {
    console.log(
      `wiki import: ${pageCount} pages, ${assistant.calls} calls, ` +
        `${assistant.waits} waits on the rate limit`,
    );
    expect(assistant.calls / pageCount).toBeLessThanOrEqual(5);
  });

  await test.step("everything arrived (SC-006)", async () => {
    const { data } = await graphql<{
      data: {
        worldLoreEntries: {
          id: string;
          title: string;
          hidden: boolean;
          parentId: string | null;
          tags: string[];
          aliases: { alias: string }[];
          content: string;
        }[];
        worldSessionRecaps: { title: string; body: string }[];
      };
    }>(
      page,
      `
        query W($worldId: UUID!) {
          worldLoreEntries(worldId: $worldId) {
            id
            title
            hidden
            parentId
            tags
            content
            aliases {
              alias
            }
          }
          worldSessionRecaps(worldId: $worldId) {
            title
            body
          }
        }
      `,
      { worldId },
    );
    const byId = new Map(data.worldLoreEntries.map((e) => [e.id, e]));
    for (const wiki of lorePages) {
      const entry = byId.get(ids.get(wiki.path)!);
      expect(entry, wiki.path).toBeTruthy();
      expect(entry!.title).toBe(wiki.title);
      expect(entry!.hidden).toBe(wiki.hidden);
      expect(entry!.parentId).toBe(
        wiki.parentPath ? ids.get(wiki.parentPath) : null,
      );
      expect(entry!.tags.slice().sort()).toEqual(
        expect.arrayContaining(wiki.tags.map((t) => t.toLowerCase())),
      );
      expect(entry!.aliases.map((a) => a.alias)).toEqual(
        expect.arrayContaining(wiki.aliases),
      );
      expect(entry!.content, wiki.path).not.toContain("/uploads/");
      // No wiki page link survives outside code.
      const outsideCode = entry!.content.replace(/```[\s\S]*?```/g, "");
      expect(outsideCode, wiki.path).not.toMatch(/[^!]\[[^\]]*\]\(\/en\//);
    }
    expect(data.worldSessionRecaps.map((r) => r.title)).toEqual(
      expect.arrayContaining(sessions.map((s) => s.title)),
    );
    for (const recap of data.worldSessionRecaps) {
      expect(recap.body).not.toMatch(/\]\(\/en\//);
    }
    const hesk = byId.get(ids.get("/en/people/mother-hesk")!)!;
    expect(hesk.content).toContain("[[The Humming Order|Humming Order]]");

    const relationships = await graphql<{
      data: { worldLoreGraph: { edges: { id: string }[] } };
    }>(
      page,
      `
        query G($worldId: UUID!) {
          worldLoreGraph(worldId: $worldId) {
            edges {
              id
            }
          }
        }
      `,
      { worldId },
    );
    const stated = lorePages.reduce((n, p) => n + p.relations.length, 0);
    expect(relationships.data.worldLoreGraph.edges.length).toBe(stated);
  });

  await test.step("a re-run leaves what a person edited alone", async () => {
    const town = lorePages.find((p) => p.path === "/en/places/millbrook")!;
    const id = ids.get(town.path)!;
    const { data } = await graphql<{
      data: { loreEntry: { currentRevisionId: string } };
    }>(
      page,
      `
        query E($w: UUID!, $id: String!) {
          loreEntry(worldId: $w, slug: $id) {
            currentRevisionId
          }
        }
      `,
      { w: worldId, id },
    );
    await graphql(
      page,
      `
        mutation U($input: UpdateLoreEntryInput!) {
          updateLoreEntry(input: $input) {
            id
          }
        }
      `,
      {
        input: {
          loreEntryId: id,
          content: "Edited by the Game Master.",
          expectedCurrentRevisionId: data.loreEntry.currentRevisionId,
        },
      },
    );
    const again = await assistant.call<ImportResult & { lastEditedBy: string }>(
      "importLorePage",
      {
        input: {
          worldId,
          source: SOURCE,
          path: town.path,
          title: town.title,
          content: "The wiki's newer text.",
        },
      },
    );
    expect(again.outcome).toBe("SKIPPED_EDITED");
    expect(again.lastEditedBy).toBeTruthy();
  });

  await test.step("proposals through the tools", async () => {
    const groups = await assistant.call<
      {
        sourceEntry: { id: string };
        expectedRevisionId: string | null;
        proposals: { targetId: string; words: string }[];
      }[]
    >("loreLinkProposals", { worldId });
    expect(Array.isArray(groups)).toBe(true);
    if (groups.length > 0) {
      const first = groups[0]!;
      const results = await assistant.call<{ outcome: string }[]>(
        "applyLoreLinkProposals",
        {
          worldId,
          decisions: [
            {
              sourceEntryId: first.sourceEntry.id,
              expectedRevisionId: first.expectedRevisionId,
              acceptTargetIds: first.proposals.map((p) => p.targetId),
              rejectTargetIds: [],
            },
          ],
        },
      );
      expect(results[0]!.outcome).toBe("LINKED");
    }
  });

  await test.step("a character's connection may not import", async () => {
    const { data } = await graphql<{ data: { createActor: { id: string } } }>(
      page,
      `
        mutation A($input: CreateActorInput!) {
          createActor(input: $input) {
            id
          }
        }
      `,
      { input: { worldId, label: `Wren's Friend ${suffix}`, isNpc: false } },
    );
    const actor = data.createActor;
    const character = await connectAssistant(
      page,
      "world:read lore:write",
      [{ worldId, perspective: "character", actorId: actor.id }],
      "Claude",
    );
    const refused = await character
      .callTool("importLorePage", {
        input: {
          worldId,
          source: SOURCE,
          path: "/en/intruder",
          title: `Intruder ${suffix}`,
          content: "Should not land.",
        },
      })
      .then((r) => r.isError === true)
      .catch(() => true);
    expect(refused).toBe(true);
    await character.close();
  });

  await client.close();
});
