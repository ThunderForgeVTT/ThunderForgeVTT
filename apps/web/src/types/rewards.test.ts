import { describe, expect, it } from "vitest";
import { describeReward, splitReward } from "./rewards";

const blank = {
  itemName: null,
  amount: null,
  unit: null,
  unitLabel: null,
  title: null,
  body: null,
};

describe("splitReward", () => {
  it("splits shared amounts with the remainder to the first listed, as the server does", () => {
    expect(splitReward(100, 3, "SHARED")).toEqual([34, 33, 33]);
    expect(splitReward(2, 3, "SHARED")).toEqual([1, 1, 0]);
    expect(splitReward(5, 2, "EACH")).toEqual([5, 5]);
    expect(splitReward(5, 0, "SHARED")).toEqual([]);
  });
});

describe("describeReward", () => {
  it("names each kind in one line", () => {
    expect(
      describeReward({
        ...blank,
        kind: "CURRENCY",
        amount: 30,
        unit: "gp",
        unitLabel: "Gold pieces",
      }),
    ).toBe("30 Gold pieces");
    expect(
      describeReward({ ...blank, kind: "ITEM", amount: 2, itemName: "Rope" }),
    ).toBe("2 × Rope");
    expect(
      describeReward({ ...blank, kind: "ITEM", amount: 1, itemName: "Rope" }),
    ).toBe("Rope");
    expect(describeReward({ ...blank, kind: "BOON", title: "Favour" })).toBe(
      "Favour",
    );
  });
});
