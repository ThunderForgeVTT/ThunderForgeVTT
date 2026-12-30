import { afterEach, describe, expect, it, vi } from "vitest";
import { appHref, routeOf } from "../appHref";

afterEach(() => {
  vi.unstubAllEnvs();
});

describe("appHref", () => {
  it("leaves a path alone where the app is served from the root", () => {
    vi.stubEnv("BASE_URL", "/");
    expect(appHref("/world/w/lore/e")).toBe("/world/w/lore/e");
  });

  it("puts the demo's base in front of a path", () => {
    vi.stubEnv("BASE_URL", "/demo/");
    expect(appHref("/world/w/actor/a/view")).toBe("/demo/world/w/actor/a/view");
  });
});

describe("routeOf", () => {
  it("leaves a path alone where the app is served from the root", () => {
    vi.stubEnv("BASE_URL", "/");
    expect(routeOf("/world/w/lore/e")).toBe("/world/w/lore/e");
  });

  it("takes the demo's base off, which the router puts back", () => {
    vi.stubEnv("BASE_URL", "/demo/");
    expect(routeOf("/demo/world/w/actor/a/view")).toBe("/world/w/actor/a/view");
    expect(routeOf("/demo")).toBe("/");
  });

  it("leaves a path that never had the base, or only looks like it", () => {
    vi.stubEnv("BASE_URL", "/demo/");
    expect(routeOf("/world/w")).toBe("/world/w");
    expect(routeOf("/demography")).toBe("/demography");
  });
});
