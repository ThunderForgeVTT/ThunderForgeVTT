import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseRoutes } from "@thunderforge/layout-fit/routes";
import { describe, expect, it } from "vitest";
import { ROUTE_TEMPLATES, UNKNOWN_ROUTE, routeTemplate } from "../routes";

const here = path.dirname(fileURLToPath(import.meta.url));

describe("routeTemplate", () => {
  it("reports a template, never the ids in the path", () => {
    const id = "6f1c2a9e-0b7d-4d1e-9a5b-3c2d1e0f9a8b";
    expect(routeTemplate(`/world/${id}/play`)).toBe("/world/:id/play");
    expect(routeTemplate(`/world/${id}/lore/the-crypt/edit`)).toBe(
      "/world/:id/lore/:slug/edit",
    );
    expect(routeTemplate("/invite/ABC123")).toBe("/invite/:code");
    expect(routeTemplate("/join/xyz")).toBe("/join/:code");
    expect(routeTemplate("/join/discord/secret")).toBe("/join/discord/:token");
  });

  it("prefers a static segment over a parameter", () => {
    expect(routeTemplate("/worlds/create")).toBe("/worlds/create");
    expect(routeTemplate("/setup/callback")).toBe("/setup/callback");
    expect(routeTemplate("/world/w1/compendium/npc/new")).toBe(
      "/world/:id/compendium/npc/new",
    );
  });

  it("reports the Actors page without what was searched or filtered", () => {
    const address = new URL(
      "https://table.example/world/w1/actors?q=Strahd&player=u1&class=Rogue",
    );
    expect(routeTemplate(address.pathname)).toBe("/world/:id/actors");
    const source = readFileSync(path.resolve(here, "../routes.ts"), "utf8");
    const index = readFileSync(path.resolve(here, "../index.ts"), "utf8");
    // Only the path is ever read from the address; its query holds names.
    for (const text of [source, index]) {
      expect(text).not.toMatch(/location\.(search|href|hash)/);
    }
  });

  it("names the root and the unknown", () => {
    expect(routeTemplate("/")).toBe("/");
    expect(routeTemplate("/no/such/page/anywhere")).toBe(UNKNOWN_ROUTE);
  });

  it("holds every path the router declares", () => {
    const source = readFileSync(
      path.resolve(here, "../../routes/AppRoutes.tsx"),
      "utf8",
    );
    // Joined with their parents: the world page's sections are child routes
    // (`path="scenes"` under `/world/:id`), which a bare `path="…"` match
    // would read as `scenes`. Catch-alls (`*`, `/admin/*`) name no page.
    const declared = parseRoutes(source)
      .map((route) => route.path)
      .filter((p) => p !== "*" && !p.endsWith("/*"));
    const known = new Set<string>(ROUTE_TEMPLATES);
    expect(declared.filter((p) => !known.has(p))).toEqual([]);
  });
});
