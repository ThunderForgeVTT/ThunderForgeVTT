import { stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Separator } from "./separator.tsx";

export const fixtures: Fixtures = {
  Separator: {
    ordinary: () => (
      <div className="grid gap-3 text-sm">
        <p>Scenes</p>
        <Separator />
        <div className="flex h-5 items-center gap-3">
          <span>Tokens</span>
          <Separator orientation="vertical" />
          <span>Walls</span>
          <Separator orientation="vertical" />
          <span>Lights</span>
        </div>
      </div>
    ),
    // Between wrapping text in a narrow box: the rule spans its row and
    // the vertical rule stretches with its neighbours.
    stress: () => (
      <div className="grid gap-3 text-sm">
        <p>{stressName("separator-above")}</p>
        <Separator />
        <div className="flex items-stretch gap-3">
          <span className="min-w-0 flex-1">{stressName("separator-left")}</span>
          <Separator orientation="vertical" />
          <span className="min-w-0 flex-1">
            {stressName("separator-right")}
          </span>
        </div>
      </div>
    ),
    container: 240,
  },
};
