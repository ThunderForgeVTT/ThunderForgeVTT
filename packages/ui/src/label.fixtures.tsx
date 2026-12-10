import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Input } from "./input.tsx";
import { Label } from "./label.tsx";

export const fixtures: Fixtures = {
  Label: {
    ordinary: () => (
      <div className="grid gap-2">
        <Label htmlFor="fixture-grounds">Grounds</Label>
        <Input id="fixture-grounds" defaultValue="Repeated harassment" />
      </div>
    ),
    // A label is a game system's field name or user text: it must wrap
    // inside its container.
    stress: () => (
      <div className="grid gap-4">
        <div className="grid gap-2">
          <Label htmlFor="fixture-label-token">{LONG_TOKEN}</Label>
          <Input id="fixture-label-token" />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-label-words">{stressName("label")}</Label>
          <Input id="fixture-label-words" />
        </div>
      </div>
    ),
    container: 240,
  },
};
