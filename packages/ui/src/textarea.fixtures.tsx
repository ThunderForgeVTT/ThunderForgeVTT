import { stressText } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Label } from "./label.tsx";
import { Textarea } from "./textarea.tsx";

export const fixtures: Fixtures = {
  Textarea: {
    ordinary: () => (
      <div className="grid gap-4">
        <div className="grid gap-2">
          <Label htmlFor="fixture-grounds">Grounds</Label>
          <Textarea
            id="fixture-grounds"
            rows={4}
            defaultValue="The table asked for a pause while the group settles a dispute about the last session."
          />
        </div>
        <div className="grid gap-2">
          <Label htmlFor="fixture-note">Note</Label>
          <Textarea id="fixture-note" placeholder="Why this decision" />
        </div>
      </div>
    ),
    // Prose with a 200-character unbroken token: the box sizes to its
    // content, so it must wrap inside its width and grow downwards.
    stress: () => (
      <div className="grid gap-2">
        <Label htmlFor="fixture-description">Ability description</Label>
        <Textarea
          id="fixture-description"
          defaultValue={stressText("textarea")}
        />
      </div>
    ),
    empty: () => (
      <div className="grid gap-2">
        <Label htmlFor="fixture-empty">Note</Label>
        <Textarea id="fixture-empty" />
      </div>
    ),
    container: 260,
  },
};
