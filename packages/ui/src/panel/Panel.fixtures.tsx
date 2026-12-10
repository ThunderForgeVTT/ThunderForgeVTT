import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Panel } from "./Panel.tsx";

const VARIANTS = ["parchment", "stone", "leather", "veil"] as const;

export const fixtures: Fixtures = {
  // As the canvas tools use it: a panel in a narrow tool sidebar.
  Panel: {
    ordinary: () => (
      <div className="grid gap-4">
        <Panel variant="stone" className="grid gap-3">
          <p className="text-xs font-semibold tracking-widest text-muted-foreground uppercase">
            Selected token
          </p>
          <span className="text-sm">Scale 1×</span>
          <Button size="sm" variant="secondary" className="justify-self-start">
            Change art
          </Button>
        </Panel>
        {VARIANTS.map((variant) => (
          <Panel key={variant} variant={variant}>
            <p className="text-sm text-muted-foreground">
              Select a token on the board to size, turn or change its art.
            </p>
          </Panel>
        ))}
      </div>
    ),
    stress: () => (
      <Panel
        variant="parchment"
        className="grid gap-3 rounded-xl border border-border"
      >
        <h3 className="text-lg font-semibold">{LONG_TOKEN}</h3>
        <p className="text-sm">{stressText("panel")}</p>
        <Button size="sm" variant="secondary" className="justify-self-start">
          {stressName("panel-button")}
        </Button>
      </Panel>
    ),
    container: 280,
  },
};
