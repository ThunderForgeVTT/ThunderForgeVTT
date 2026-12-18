import type { Fixtures } from "../fixtures.ts";
import { FantasyIcon, type FantasyIconName } from "./FantasyIcon.tsx";

const NAMES: FantasyIconName[] = [
  "actors",
  "arrow-left",
  "check",
  "compass",
  "connections",
  "copy",
  "crown",
  "inventory",
  "link",
  "locate",
  "map",
  "moon",
  "quill",
  "rune",
  "scene",
  "select",
  "settings",
  "shield",
  "skull",
  "spark",
  "spells",
  "sun",
  "tokens",
  "torch",
  "trash",
  "wand",
  "worlds",
];
const TONES = ["default", "gold", "violet", "forest", "ember"] as const;

export const fixtures: Fixtures = {
  FantasyIcon: {
    // Beside text, as the sidebar and status rows use it: the icon is
    // decorative (aria-hidden), the text names the thing.
    ordinary: () => (
      <ul className="grid gap-2 text-sm">
        {TONES.map((tone, i) => (
          <li key={tone} className="flex items-center gap-2">
            <FantasyIcon name={NAMES[i * 5] ?? "rune"} size={18} tone={tone} />
            <span>{tone}</span>
          </li>
        ))}
      </ul>
    ),
    // Every icon, at the sizes the app uses, wrapping in a narrow box.
    stress: () => (
      <div className="flex flex-wrap gap-2">
        {NAMES.map((name) => (
          <span key={name} className="flex items-center gap-1">
            <FantasyIcon name={name} size={14} />
            <FantasyIcon name={name} size={18} tone="gold" />
            <FantasyIcon name={name} size={32} tone="ember" />
          </span>
        ))}
      </div>
    ),
    container: 240,
  },
};
