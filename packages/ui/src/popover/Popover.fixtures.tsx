import { useEffect, useRef, type ReactNode } from "react";
import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Popover } from "./Popover.tsx";

/**
 * This Popover takes no `open` prop, so the fixture opens it the way a
 * person does: a click on its trigger, once, after mount.
 */
function Opened({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const done = useRef(false);
  useEffect(() => {
    if (done.current) return;
    done.current = true;
    ref.current?.querySelector<HTMLElement>("[aria-haspopup]")?.click();
  }, []);
  return (
    <span ref={ref} className="contents">
      {children}
    </span>
  );
}

export const fixtures: Fixtures = {
  Popover: {
    ordinary: () => (
      <Opened>
        <Popover
          trigger={
            <Button variant="secondary" icon="spells">
              Formula help
            </Button>
          }
        >
          <p className="font-medium">Dice formulas</p>
          <p className="text-muted-foreground">
            2d20kh1+5 rolls two d20, keeps the higher and adds five.
          </p>
        </Popover>
      </Opened>
    ),
    stress: () => (
      <Opened>
        <Popover
          trigger={
            <Button variant="secondary">{stressName("popover-wrapper")}</Button>
          }
        >
          <p className="font-medium">{LONG_TOKEN.slice(0, 84)}</p>
          <p className="text-muted-foreground">
            {stressText("popover-wrapper-body")}
          </p>
        </Popover>
      </Opened>
    ),
    container: 280,
  },
};
