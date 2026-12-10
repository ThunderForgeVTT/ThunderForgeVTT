import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "./fixtures.ts";
import { Badge } from "./badge.tsx";

const VARIANTS = [
  "default",
  "secondary",
  "destructive",
  "outline",
  "ghost",
  "link",
] as const;

export const fixtures: Fixtures = {
  Badge: {
    // As the app uses it: a scene's state, a player's standing, a licence.
    ordinary: () => (
      <div className="flex flex-wrap gap-2">
        <Badge>At the table</Badge>
        <Badge variant="secondary">Hidden from players</Badge>
        <Badge variant="secondary">Game Master</Badge>
        <Badge variant="secondary">CC BY 4.0</Badge>
        {VARIANTS.map((variant) => (
          <Badge key={variant} variant={variant}>
            {variant}
          </Badge>
        ))}
      </div>
    ),
    // A player's standing or a licence name is user or publisher text: it
    // must fit its container, wrapping or breaking, not clip or run past.
    stress: () => (
      <div className="flex flex-wrap gap-2">
        <Badge variant="secondary">{LONG_TOKEN}</Badge>
        <Badge>{stressName("badge")}</Badge>
        <Badge variant="outline">{stressName("badge-outline")}</Badge>
      </div>
    ),
    container: 240,
  },
};
