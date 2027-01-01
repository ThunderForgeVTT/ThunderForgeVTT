import { beforeEach, describe, expect, it, vi } from "vitest";
import { convertActor, getActorsGallery } from "@/api/actorsGallery";
import { postGraphQL } from "@/api/graphqlClient";

vi.mock("@/api/graphqlClient", () => ({ postGraphQL: vi.fn() }));
const post = vi.mocked(postGraphQL);

beforeEach(() => {
  post.mockReset();
});

describe("the actors gallery", () => {
  it("asks for one world and nothing the reader chose to see", async () => {
    const gallery = { fields: [], actors: [] };
    post.mockResolvedValue({ actorsGallery: gallery });
    await expect(getActorsGallery("w1")).resolves.toBe(gallery);
    // Search words and filters stay in the browser.
    expect(post).toHaveBeenCalledExactlyOnceWith(
      expect.stringContaining("actorsGallery(worldId: $worldId)"),
      { worldId: "w1" },
    );
  });

  it("converts one actor to the kind asked for", async () => {
    post.mockResolvedValue({ convertActor: { id: "a1", isNpc: true } });
    await expect(convertActor("a1", true)).resolves.toMatchObject({
      isNpc: true,
    });
    expect(post.mock.calls[0]![1]).toEqual({ actorId: "a1", isNpc: true });
  });

  it("passes the server's refusal on in its own words", async () => {
    post.mockRejectedValue(new Error("Free it from its player first"));
    await expect(convertActor("a1", true)).rejects.toThrow("Free it");
  });
});
