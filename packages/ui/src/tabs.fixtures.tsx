import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./tabs.tsx";

const SECTIONS = ["Actors", "Items", "Spells", "Scenes"];

export const fixtures: Fixtures = {
  Tabs: {
    ordinary: () => (
      <div className="grid gap-6">
        <Tabs defaultValue="Actors">
          <TabsList aria-label="Compendium">
            {SECTIONS.map((s) => (
              <TabsTrigger key={s} value={s}>
                {s}
              </TabsTrigger>
            ))}
          </TabsList>
          {SECTIONS.map((s) => (
            <TabsContent key={s} value={s}>
              The {s.toLowerCase()} in this world.
            </TabsContent>
          ))}
        </Tabs>
        <Tabs defaultValue="Spells">
          <TabsList variant="line" aria-label="Sheet">
            {SECTIONS.map((s) => (
              <TabsTrigger key={s} value={s}>
                {s}
              </TabsTrigger>
            ))}
          </TabsList>
          {SECTIONS.map((s) => (
            <TabsContent key={s} value={s}>
              {s} on this sheet.
            </TabsContent>
          ))}
        </Tabs>
      </div>
    ),
    // Long labels, one that will not break, and more tabs than fit a
    // narrow box: the strip must stay inside it.
    stress: () => (
      <Tabs defaultValue="t0">
        <TabsList aria-label="Sections">
          <TabsTrigger value="t0">{LONG_TOKEN.slice(0, 40)}</TabsTrigger>
          {Array.from({ length: 6 }, (_, i) => (
            <TabsTrigger key={i} value={`t${i + 1}`}>
              {stressName(`tab-${i}`).slice(0, 30)}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent value="t0">{stressText("tabs")}</TabsContent>
      </Tabs>
    ),
    container: 300,
  },
};

export const covered: Covered = {
  TabsList: "inside the Tabs fixture (default and line variants)",
  TabsTrigger: "inside the Tabs fixture",
  TabsContent: "inside the Tabs fixture",
};
