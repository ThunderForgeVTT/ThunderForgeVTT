import { useEffect, useRef, type ReactNode } from "react";
import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Tooltip } from "./Tooltip.tsx";

/**
 * This Tooltip takes no `open` prop, so the fixture opens it the way a
 * keyboard user does: focus on its trigger, once, after mount.
 */
function Opened({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const done = useRef(false);
  useEffect(() => {
    if (done.current) return;
    done.current = true;
    ref.current?.querySelector<HTMLElement>("button")?.focus();
  }, []);
  return (
    <span ref={ref} className="contents">
      {children}
    </span>
  );
}

export const fixtures: Fixtures = {
  Tooltip: {
    ordinary: () => (
      <div className="flex justify-center pt-12">
        <Opened>
          <Tooltip content="Roll initiative for everyone">
            <Button variant="secondary" icon="spark">
              Initiative
            </Button>
          </Tooltip>
        </Opened>
      </div>
    ),
    stress: () => (
      <div className="flex justify-start pt-12">
        <Opened>
          <Tooltip
            content={`${LONG_TOKEN.slice(0, 84)} ${stressName("tooltip-wrapper")}`}
          >
            <Button variant="secondary" icon="spark">
              Initiative
            </Button>
          </Tooltip>
        </Opened>
      </div>
    ),
    container: 240,
  },
};
