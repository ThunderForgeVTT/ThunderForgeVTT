import { useEffect, useRef, type ReactNode } from "react";
import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import { Dropdown, type DropdownItem } from "./Dropdown.tsx";

/**
 * This Dropdown takes no `open` prop, so the fixture opens it the way a
 * person does: a primary-button press on its trigger, once, after mount.
 */
function Opened({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const done = useRef(false);
  useEffect(() => {
    if (done.current) return;
    done.current = true;
    ref.current
      ?.querySelector<HTMLElement>("[aria-haspopup]")
      ?.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, button: 0 }),
      );
  }, []);
  return (
    <span ref={ref} className="contents">
      {children}
    </span>
  );
}

/** As AppHeader's menu holds it. */
const ITEMS: DropdownItem[] = [
  { label: "Try the demo", icon: "spark", href: "/demo" },
  { label: "Open welcome hall", icon: "scene", href: "/hall" },
  { label: "World archive", icon: "worlds", href: "/worlds", shortcut: "G W" },
  { label: "Your account", icon: "settings", href: "/account" },
  { label: "Sign out", tone: "danger" },
];

export const fixtures: Fixtures = {
  Dropdown: {
    ordinary: () => (
      <div className="flex justify-end">
        <Opened>
          <Dropdown
            trigger={
              <Button variant="ghost" size="sm" icon="rune">
                Menu
              </Button>
            }
            items={ITEMS}
          />
        </Opened>
      </div>
    ),
    stress: () => (
      <div className="flex justify-end">
        <Opened>
          <Dropdown
            trigger={
              <Button variant="ghost" size="sm" icon="rune">
                {stressName("dropdown-trigger")}
              </Button>
            }
            items={[
              {
                label: LONG_TOKEN.slice(0, 84),
                icon: "worlds",
                shortcut: "Ctrl+Shift+W",
              },
              ...Array.from({ length: 12 }, (_, i) => ({
                label: stressName(`dropdown-${i}`),
                icon: "scene" as const,
                href: `/x/${i}`,
              })),
              { label: "Disabled", disabled: true },
              { label: stressName("dropdown-danger"), tone: "danger" as const },
            ]}
          />
        </Opened>
      </div>
    ),
    container: 280,
  },
};
