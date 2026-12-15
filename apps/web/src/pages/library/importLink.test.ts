import { describe, expect, it } from "vitest";

import { readImportLink, withoutImportLink } from "./importLink";

describe("an assistant's import link", () => {
  it("is read from the query string", () => {
    expect(readImportLink("?import=abc_123&world=w-1")).toEqual({
      token: "abc_123",
      worldId: "w-1",
    });
  });

  it("needs both its token and its world", () => {
    expect(readImportLink("")).toBeNull();
    expect(readImportLink("?import=abc")).toBeNull();
    expect(readImportLink("?world=w-1")).toBeNull();
    expect(readImportLink("?import=%20&world=w-1")).toBeNull();
  });

  it("is taken out of the address once read, keeping anything else", () => {
    expect(withoutImportLink("?import=abc&world=w-1")).toBe("");
    expect(withoutImportLink("?tab=books&import=abc&world=w-1")).toBe(
      "?tab=books",
    );
  });
});
