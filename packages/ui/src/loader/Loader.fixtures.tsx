import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Loader } from "./Loader.tsx";

export const fixtures: Fixtures = {
  Loader: {
    ordinary: () => (
      <div className="grid gap-4">
        <Loader />
        <Loader label="Opening world archive" />
      </div>
    ),
    // A long label that does not break and one of words, in a narrow box,
    // and the full-screen form a world's first page shows.
    stress: () => (
      <div className="grid gap-4">
        <Loader label={LONG_TOKEN} />
        <Loader label={stressName("loader")} />
        <Loader fullScreen label="Loading shared collection" />
      </div>
    ),
    container: 240,
  },
};
