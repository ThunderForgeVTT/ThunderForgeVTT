import type { Content, Role } from "./mock/generate";
import type { CoveredRoute } from "./routes";

/**
 * Spec 104: which screens a run measures. The full grid (FR-005) is every
 * width × theme × content set × role; the quick tier (FR-017a) is ordinary
 * content at 390 and 1440 in both themes, and empty content at 390 in light.
 * `LAYOUT_ROUTE`, `LAYOUT_WIDTH`, `LAYOUT_THEME`, `LAYOUT_CONTENT` and
 * `LAYOUT_ROLE` narrow either.
 */
export const WIDTHS = [320, 390, 768, 1024, 1440, 2560] as const;
export const HEIGHT: Record<number, number> = {
  320: 568,
  390: 844,
  768: 1024,
  1024: 768,
  1440: 900,
  2560: 1440,
};
export const THEMES = ["light", "dark"] as const;
export const CONTENTS: Content[] = ["ordinary", "stress", "empty"];

export interface Screen {
  width: number;
  theme: (typeof THEMES)[number];
  content: Content;
  role: Role;
}

const env = (name: string) => process.env[name]?.split(",").filter(Boolean);

export const tier = (): "quick" | "full" =>
  process.env.LAYOUT_TIER === "full" ? "full" : "quick";

function grid(route: CoveredRoute): Screen[] {
  const contents = route.contents ?? CONTENTS;
  const screens: Screen[] = [];
  for (const role of route.roles) {
    if (tier() === "full") {
      for (const content of contents)
        for (const width of WIDTHS)
          for (const theme of THEMES)
            screens.push({ width, theme, content, role });
      continue;
    }
    if (contents.includes("ordinary")) {
      for (const width of [390, 1440])
        for (const theme of THEMES)
          screens.push({ width, theme, content: "ordinary", role });
    }
    if (contents.includes("empty")) {
      screens.push({ width: 390, theme: "light", content: "empty", role });
    }
  }
  return screens;
}

export function screensFor(route: CoveredRoute): Screen[] {
  const widths = env("LAYOUT_WIDTH")?.map(Number);
  const themes = env("LAYOUT_THEME");
  const contents = env("LAYOUT_CONTENT");
  const roles = env("LAYOUT_ROLE");
  return grid(route).filter(
    (s) =>
      (!widths || widths.includes(s.width)) &&
      (!themes || themes.includes(s.theme)) &&
      (!contents || contents.includes(s.content)) &&
      (!roles || roles.includes(s.role)),
  );
}

export function routeSelected(route: CoveredRoute): boolean {
  const only = env("LAYOUT_ROUTE");
  if (only && !only.includes(route.path)) return false;
  return tier() === "full" || route.quick;
}
