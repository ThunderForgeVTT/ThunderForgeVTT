import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import { Button } from "./button.tsx";
import { FantasyIcon } from "./fantasy-icon/FantasyIcon.tsx";
import { Tooltip, TooltipContent, TooltipTrigger } from "./tooltip.tsx";

/** Open, naming an icon-sized control. */
export const fixtures: Fixtures = {
  Tooltip: {
    ordinary: () => (
      <div className="flex justify-center pt-12">
        <Tooltip defaultOpen>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon" aria-label="Centre on my token">
              <FantasyIcon name="locate" size={16} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Centre on my token</TooltipContent>
        </Tooltip>
      </div>
    ),
    stress: () => (
      <div className="flex justify-start pt-12">
        <Tooltip defaultOpen>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon" aria-label="Centre on my token">
              <FantasyIcon name="locate" size={16} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>
            {LONG_TOKEN.slice(0, 84)} {stressName("tooltip")}
          </TooltipContent>
        </Tooltip>
      </div>
    ),
    container: 240,
  },
};

export const covered: Covered = {
  TooltipProvider:
    "a provider with nothing of its own to show; the harness wraps every fixture in it",
  TooltipTrigger: "inside the Tooltip fixture",
  TooltipContent: "inside the Tooltip fixture",
};
