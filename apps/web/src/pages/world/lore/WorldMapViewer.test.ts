import { describe, expect, it } from "vitest";
import { MAX_SCALE, clampScale, zoomAbout } from "./WorldMapViewer";

describe("the world map's zoom", () => {
  it("keeps the point under the pointer where it was", () => {
    const view = zoomAbout({ scale: 1, x: 0, y: 0 }, 2, 100, -40);
    // The point at (100, -40) before: (100 - x) / scale must equal itself.
    expect((100 - view.x) / view.scale).toBeCloseTo(100 / 1);
    expect((-40 - view.y) / view.scale).toBeCloseTo(-40 / 1);
  });

  it("stays between the whole map and eight times", () => {
    expect(clampScale(0.2)).toBe(1);
    expect(clampScale(99)).toBe(MAX_SCALE);
  });

  it("zooming back out to the whole map centres it again", () => {
    expect(zoomAbout({ scale: 3, x: 120, y: -80 }, 0.5, 10, 10)).toEqual({
      scale: 1,
      x: 0,
      y: 0,
    });
  });
});
