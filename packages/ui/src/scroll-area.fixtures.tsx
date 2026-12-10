import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { ScrollArea } from "./scroll-area.tsx";

const ENTRIES = [
  "Ashen Vale",
  "Lantern Hollow",
  "Ember Crown",
  "Rook Marsh",
  "Cinder Gale",
];

export const fixtures: Fixtures = {
  ScrollArea: {
    ordinary: () => (
      <ScrollArea className="h-48 rounded-md border border-border">
        <ul className="grid gap-2 p-3 text-sm">
          {ENTRIES.map((entry) => (
            <li key={entry}>{entry}</li>
          ))}
        </ul>
      </ScrollArea>
    ),
    // Far more than it holds, every third entry one unbroken word.
    stress: () => (
      <ScrollArea className="h-72 rounded-md border border-border">
        <ul className="grid gap-2 p-3 text-sm">
          {Array.from({ length: 60 }, (_, i) => (
            <li key={i}>
              {i % 3 === 0 ? LONG_TOKEN : stressName(`scroll-${i}`)}
            </li>
          ))}
        </ul>
      </ScrollArea>
    ),
    container: 280,
  },
};

export const covered: Covered = {
  ScrollBar: "inside the ScrollArea fixture (its vertical bar)",
};
