import { describe, expect, it } from "vitest";
import { hashId, layoutGraph } from "@/pages/world/lore/loreGraphLayout";

const SIZE = { width: 1000, height: 700 };

function world(count: number) {
  const ids = Array.from(
    { length: count },
    (_, i) => `00000000-0000-7000-8000-${i.toString(16).padStart(12, "0")}`,
  );
  const edges = ids
    .slice(1)
    .map((id, i) => [ids[Math.floor(i / 3)], id] as const);
  return { ids, edges };
}

describe("lore graph layout (spec 113, R8)", () => {
  it("draws the same picture for the same lore", () => {
    const { ids, edges } = world(40);
    const a = layoutGraph(ids, edges, SIZE);
    const b = layoutGraph([...ids].reverse(), [...edges].reverse(), SIZE);
    const byId = new Map(b.map((p) => [p.id, p]));
    for (const p of a) expect(byId.get(p.id)).toEqual(p);
    expect(hashId("abc")).toBe(hashId("abc"));
  });

  it("keeps every entry on the page and apart", () => {
    const { ids, edges } = world(60);
    const points = layoutGraph(ids, edges, SIZE);
    for (const p of points) {
      expect(p.x).toBeGreaterThanOrEqual(20);
      expect(p.x).toBeLessThanOrEqual(SIZE.width - 20);
      expect(p.y).toBeGreaterThanOrEqual(20);
      expect(p.y).toBeLessThanOrEqual(SIZE.height - 20);
    }
    const distinct = new Set(points.map((p) => `${p.x},${p.y}`));
    expect(distinct.size).toBe(points.length);
  });

  it("pulls linked entries closer than unlinked ones", () => {
    const ids = ["a", "b", "c", "d", "e", "f"];
    const points = layoutGraph(ids, [["a", "b"]], SIZE);
    const at = new Map(points.map((p) => [p.id, p]));
    const dist = (x: string, y: string) =>
      Math.hypot(at.get(x)!.x - at.get(y)!.x, at.get(x)!.y - at.get(y)!.y);
    const others = ["c", "d", "e", "f"].map((o) => dist("a", o));
    expect(dist("a", "b")).toBeLessThan(Math.min(...others));
  });

  it("lays out 300 entries in under 500 ms", () => {
    const { ids, edges } = world(300);
    const started = performance.now();
    layoutGraph(ids, edges, SIZE);
    expect(performance.now() - started).toBeLessThan(500);
  });

  it("answers nothing for no entries", () => {
    expect(layoutGraph([], [], SIZE)).toEqual([]);
  });
});
