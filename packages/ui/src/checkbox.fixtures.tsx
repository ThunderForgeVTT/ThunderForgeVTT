import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Checkbox } from "./checkbox.tsx";
import { Label } from "./label.tsx";

export const fixtures: Fixtures = {
  Checkbox: {
    // The two ways the app labels one: wrapped in a <label> (the world
    // list's archive toggle) and beside a <Label htmlFor> (setup's
    // acknowledgement).
    ordinary: () => (
      <div className="grid gap-3">
        <label className="flex items-center gap-2 text-sm text-muted-foreground">
          <Checkbox />
          <span>Show every world in the archive</span>
        </label>
        <div className="flex items-start gap-2">
          <Checkbox id="fixture-acknowledge" defaultChecked />
          <Label htmlFor="fixture-acknowledge" className="text-sm font-normal">
            I have read this, and I take it on as the operator of this instance.
          </Label>
        </div>
        <div className="flex items-start gap-2">
          <Checkbox id="fixture-disabled" disabled />
          <Label htmlFor="fixture-disabled" className="text-sm font-normal">
            Casts shadows
          </Label>
        </div>
      </div>
    ),
    stress: () => (
      <div className="grid gap-3">
        <div className="flex items-start gap-2">
          <Checkbox id="fixture-long-token" defaultChecked />
          <Label
            htmlFor="fixture-long-token"
            className="min-w-0 text-sm font-normal [overflow-wrap:anywhere]"
          >
            {LONG_TOKEN}
          </Label>
        </div>
        <label className="flex items-center gap-2 text-sm text-muted-foreground">
          <Checkbox />
          <span className="min-w-0">{stressName("checkbox")}</span>
        </label>
      </div>
    ),
    container: 260,
  },
};
