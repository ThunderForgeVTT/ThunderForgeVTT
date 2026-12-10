import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Label } from "./label.tsx";
import { Switch } from "./switch.tsx";

export const fixtures: Fixtures = {
  Switch: {
    // The security panel's wrapped <label>, and a world setting's switch
    // beside its <Label htmlFor>, on, off, small and disabled.
    ordinary: () => (
      <div className="grid gap-4">
        <label className="flex items-start gap-3 text-sm">
          <Switch defaultChecked />
          <span>
            <span className="block font-medium">
              Require a second factor of every account
            </span>
            <span className="block text-muted-foreground">
              On: everyone enrols.
            </span>
          </span>
        </label>
        <div className="flex items-center justify-between gap-3">
          <Label htmlFor="fixture-encumbrance">Track encumbrance</Label>
          <Switch id="fixture-encumbrance" />
        </div>
        <div className="flex items-center justify-between gap-3">
          <Label htmlFor="fixture-small">Show grid</Label>
          <Switch id="fixture-small" size="sm" defaultChecked />
        </div>
        <div className="flex items-center justify-between gap-3">
          <Label htmlFor="fixture-disabled">Milestone levelling</Label>
          <Switch id="fixture-disabled" disabled />
        </div>
      </div>
    ),
    stress: () => (
      <div className="grid gap-4">
        <div className="flex items-center justify-between gap-3">
          <Label
            htmlFor="fixture-long-token"
            className="min-w-0 [overflow-wrap:anywhere]"
          >
            {LONG_TOKEN}
          </Label>
          <Switch id="fixture-long-token" defaultChecked />
        </div>
        <label className="flex items-start gap-3 text-sm">
          <Switch />
          <span className="min-w-0">{stressName("switch")}</span>
        </label>
      </div>
    ),
    container: 260,
  },
};
