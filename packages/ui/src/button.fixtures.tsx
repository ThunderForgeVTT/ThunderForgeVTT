import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import { Trash2 } from "lucide-react";
import type { Fixtures } from "./fixtures.ts";
import { Button } from "./button.tsx";

const VARIANTS = [
  "default",
  "outline",
  "secondary",
  "ghost",
  "destructive",
  "link",
] as const;
const SIZES = ["xs", "sm", "default", "lg"] as const;

export const fixtures: Fixtures = {
  Button: {
    ordinary: () => (
      <div className="grid gap-3">
        <div className="flex flex-wrap gap-2">
          {VARIANTS.map((variant) => (
            <Button key={variant} variant={variant}>
              Save the scene
            </Button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {SIZES.map((size) => (
            <Button key={size} size={size} variant="outline">
              Size {size}
            </Button>
          ))}
          <Button size="icon" variant="ghost" aria-label="Delete the token">
            <Trash2 />
          </Button>
          <Button size="icon-lg" variant="outline" aria-label="Delete the wall">
            <Trash2 />
          </Button>
        </div>
      </div>
    ),
    // A label that will not break, one of words, and icon buttons beside
    // them in a narrow box: labels wrap, icon buttons keep their size.
    stress: () => (
      <div className="flex flex-wrap gap-2">
        <Button>{LONG_TOKEN}</Button>
        <Button variant="secondary">{stressName("shadcn-button")}</Button>
        <Button size="sm" variant="outline">
          <Trash2 />
          {stressName("shadcn-button-sm")}
        </Button>
        <Button size="icon" variant="ghost" aria-label="Delete the token">
          <Trash2 />
        </Button>
      </div>
    ),
    container: 300,
  },
};
