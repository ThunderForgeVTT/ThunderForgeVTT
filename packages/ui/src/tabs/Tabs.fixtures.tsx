import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Tabs, type TabsItem } from "./Tabs.tsx";

const ORDINARY: TabsItem[] = [
  {
    value: "actors",
    label: "Actors",
    icon: "actors",
    content: <p>Every actor in the world.</p>,
  },
  {
    value: "items",
    label: "Items",
    icon: "inventory",
    content: <p>Arms, armour and loot.</p>,
  },
  {
    value: "spells",
    label: "Spells",
    icon: "spells",
    content: <p>Spells by level.</p>,
  },
  {
    value: "scenes",
    label: "Scenes",
    icon: "scene",
    content: <p>Maps and their levels.</p>,
  },
  {
    value: "books",
    label: "Books",
    icon: "quill",
    content: <p>Books switched on here.</p>,
  },
];

export const fixtures: Fixtures = {
  Tabs: {
    ordinary: () => <Tabs items={ORDINARY} defaultValue="actors" />,
    // More tabs than fit, labels that run long or will not break: the
    // strip scrolls inside its box rather than taking the page sideways.
    stress: () => (
      <Tabs
        defaultValue="t0"
        items={[
          {
            value: "t0",
            label: LONG_TOKEN.slice(0, 40),
            icon: "actors",
            content: <p>{stressText("tabs-wrapper")}</p>,
          },
          ...Array.from({ length: 8 }, (_, i) => ({
            value: `t${i + 1}`,
            label: stressName(`tabs-wrapper-${i}`).slice(0, 30),
            icon: "scene" as const,
            content: <p>{stressName(`tabs-wrapper-body-${i}`)}</p>,
          })),
        ]}
      />
    ),
    container: 300,
  },
};
