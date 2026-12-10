import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Covered, Fixtures } from "./fixtures.ts";
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from "./popover.tsx";

const TRIGGER =
  "inline-flex min-h-6 items-baseline gap-1.5 rounded-sm underline decoration-dotted underline-offset-4";

/** Open, as RollResult's discrepancy note: the total opens two readings. */
export const fixtures: Fixtures = {
  Popover: {
    ordinary: () => (
      <p className="text-sm">
        <span className="text-muted-foreground">2d20kh1+5:</span>{" "}
        <Popover defaultOpen>
          <PopoverTrigger
            className={TRIGGER}
            aria-label="Result 23, open for both readings"
          >
            23 <span className="text-xs text-muted-foreground">noted</span>
          </PopoverTrigger>
          <PopoverContent align="start" className="text-xs">
            <PopoverHeader>
              <PopoverTitle>Two readings of this roll</PopoverTitle>
              <PopoverDescription>
                Reported by Mira: 23. Determined here: 19.
              </PopoverDescription>
            </PopoverHeader>
          </PopoverContent>
        </Popover>
      </p>
    ),
    // Anchored on the whole row rather than the trigger, with a heading
    // that will not break and prose that runs long.
    stress: () => (
      <Popover defaultOpen>
        <PopoverAnchor asChild>
          <div className="flex flex-wrap items-baseline gap-2 text-sm">
            <span className="min-w-0">{stressName("popover-row")}</span>
            <PopoverTrigger className={TRIGGER} aria-label="Open the note">
              {LONG_TOKEN.slice(0, 24)}
            </PopoverTrigger>
          </div>
        </PopoverAnchor>
        <PopoverContent align="start">
          <PopoverHeader>
            <PopoverTitle>{LONG_TOKEN.slice(0, 84)}</PopoverTitle>
            <PopoverDescription>
              {stressText("popover-body")}
            </PopoverDescription>
          </PopoverHeader>
        </PopoverContent>
      </Popover>
    ),
    container: 280,
  },
};

export const covered: Covered = {
  PopoverTrigger: "inside the Popover fixture",
  PopoverContent: "inside the Popover fixture",
  PopoverAnchor: "inside the Popover fixture's stress input",
  PopoverHeader: "inside the Popover fixture",
  PopoverTitle: "inside the Popover fixture",
  PopoverDescription: "inside the Popover fixture",
};
