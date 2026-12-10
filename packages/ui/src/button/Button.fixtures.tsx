import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "./Button.tsx";

const VARIANTS = [
  "primary",
  "secondary",
  "success",
  "ghost",
  "danger",
] as const;

export const fixtures: Fixtures = {
  Button: {
    ordinary: () => (
      <div className="flex flex-wrap gap-2">
        {VARIANTS.map((variant) => (
          <Button key={variant} variant={variant} icon="quill">
            Save the scene
          </Button>
        ))}
        <Button size="sm">Small</Button>
        <Button size="lg" icon="quill" iconPosition="end">
          Large
        </Button>
      </div>
    ),
    // A label that will not break, and one of words, in a narrow box: a
    // button must wrap or shrink inside its container, not run past it.
    stress: () => (
      <div className="flex flex-wrap gap-2">
        <Button icon="quill">{LONG_TOKEN}</Button>
        <Button variant="secondary">{stressName("button")}</Button>
      </div>
    ),
    container: 300,
  },
};
