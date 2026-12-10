import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { RuneDivider } from "./RuneDivider.tsx";

export const fixtures: Fixtures = {
  RuneDivider: {
    ordinary: () => (
      <div className="grid gap-4">
        <RuneDivider />
        <RuneDivider label="Link existing account" />
        <RuneDivider label="or" />
      </div>
    ),
    // The label is a caller's text: a long one must wrap inside the box,
    // not push the rules and itself past its edge.
    stress: () => (
      <div className="grid gap-4">
        <RuneDivider label={LONG_TOKEN} />
        <RuneDivider label={stressName("rune-divider")} />
      </div>
    ),
    container: 240,
  },
};
