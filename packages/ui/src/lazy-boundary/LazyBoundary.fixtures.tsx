import { lazy } from "react";
import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { EditorLoading } from "./EditorLoading.tsx";
import { LazyBoundary, NotLoaded } from "./LazyBoundary.tsx";

// Code that is still on its way: the boundary shows its fallback.
const NeverArrives = lazy(() => new Promise<never>(() => {}));

// Code that never arrived, as a deploy that replaced the chunk leaves it.
function FailedChunk(): never {
  throw new Error(
    "Failed to fetch dynamically imported module: /assets/LoreMarkdownEditor-abc123.js",
  );
}

export const fixtures: Fixtures = {
  // The two states a person sees: waiting for the editor, and the editor
  // that did not load.
  LazyBoundary: {
    ordinary: () => (
      <div className="grid gap-4">
        <LazyBoundary
          what="The editor"
          fallback={
            <EditorLoading value="The party reached the lantern gate at dusk." />
          }
        >
          <NeverArrives />
        </LazyBoundary>
        <LazyBoundary what="The editor" fallback={null}>
          <FailedChunk />
        </LazyBoundary>
      </div>
    ),
    stress: () => (
      <div className="grid gap-4">
        <LazyBoundary
          what={stressName("lazy-what")}
          fallback={<EditorLoading value={stressText("lazy-fallback")} />}
        >
          <NeverArrives />
        </LazyBoundary>
        <LazyBoundary what={LONG_TOKEN.slice(0, 84)} fallback={null}>
          <FailedChunk />
        </LazyBoundary>
      </div>
    ),
    container: 300,
  },
  NotLoaded: {
    ordinary: () => <NotLoaded what="The feedback form" />,
    stress: () => <NotLoaded what={stressName("not-loaded")} />,
    container: 280,
  },
};
