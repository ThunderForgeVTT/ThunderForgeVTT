import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { StatusBadge } from "./StatusBadge.tsx";

const VARIANTS = ["success", "warning", "danger", "info"] as const;

export const fixtures: Fixtures = {
  StatusBadge: {
    ordinary: () => (
      <div className="flex flex-wrap gap-2">
        {VARIANTS.map((variant) => (
          <StatusBadge key={variant} variant={variant}>
            {variant}
          </StatusBadge>
        ))}
      </div>
    ),
    stress: () => (
      <div className="grid gap-2">
        {VARIANTS.map((variant) => (
          <StatusBadge key={variant} variant={variant}>
            {variant === "info" ? LONG_TOKEN : stressName(variant)}
          </StatusBadge>
        ))}
      </div>
    ),
    container: 240,
  },
};
