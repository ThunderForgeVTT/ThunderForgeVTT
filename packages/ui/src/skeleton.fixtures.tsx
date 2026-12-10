import type { Fixtures } from "./fixtures.ts";
import { Skeleton } from "./skeleton.tsx";

export const fixtures: Fixtures = {
  Skeleton: {
    // A list row waiting for its data: an avatar and two lines.
    ordinary: () => (
      <div className="flex items-center gap-3">
        <Skeleton className="size-10 shrink-0 rounded-full" />
        <div className="grid flex-1 gap-2">
          <Skeleton className="h-4 w-3/4" />
          <Skeleton className="h-4 w-1/2" />
        </div>
      </div>
    ),
    // Many rows, and a fixed-width block, in a narrow box.
    stress: () => (
      <div className="grid gap-3">
        <Skeleton className="h-32 w-full" />
        {Array.from({ length: 12 }, (_, i) => (
          <div key={i} className="flex items-center gap-3">
            <Skeleton className="size-8 shrink-0 rounded-full" />
            <Skeleton className="h-4 flex-1" />
          </div>
        ))}
      </div>
    ),
    container: 240,
  },
};
