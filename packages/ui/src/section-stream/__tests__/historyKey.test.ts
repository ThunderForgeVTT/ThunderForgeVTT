import { describe, expect, it } from "vitest";
import { historyKey } from "../sectionStream";

describe("historyKey", () => {
  it("keeps a navigation's own key", () => {
    expect(historyKey("k3x9", "/world/w/players")).toBe("k3x9");
  });

  it("tells first entries of different pages apart", () => {
    expect(historyKey("default", "/world/w/players")).not.toBe(
      historyKey("default", "/world/w"),
    );
    expect(historyKey("default", "/world/w")).toBe(
      historyKey("default", "/world/w"),
    );
  });
});
