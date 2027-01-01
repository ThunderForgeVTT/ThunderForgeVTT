import { LONG_TOKEN, stressName } from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import type { FantasyIconName } from "../fantasy-icon/FantasyIcon.tsx";
import { SectionNav, type SectionNavItem } from "./SectionNav.tsx";

/**
 * As a world's frame uses it (spec 105): beside the page on a wide screen,
 * a strip under the header on a phone, with an Admin group set apart.
 */
const ICONS: FantasyIconName[] = [
  "compass",
  "quill",
  "skull",
  "inventory",
  "spells",
  "map",
  "actors",
];

function item(index: number, label: string, group?: string): SectionNavItem {
  return {
    id: `area-${index}`,
    href: `/?area=${index}`,
    label,
    icon: ICONS[index % ICONS.length],
    navTestId: `nav-area-${index}`,
    group,
  };
}

const ORDINARY: SectionNavItem[] = [
  item(0, "Home"),
  item(1, "Lore"),
  item(2, "Actors"),
  item(3, "Items"),
  item(4, "Spells"),
  item(5, "Scenes"),
  item(6, "Players"),
  item(7, "Settings", "admin"),
];

const STRESS: SectionNavItem[] = Array.from({ length: 14 }, (_, i) =>
  item(
    i,
    i % 5 === 0 ? LONG_TOKEN.slice(0, 40) : stressName(`nav-label-${i}`),
    i >= 11 ? "admin" : undefined,
  ),
);

const GROUPS = [
  { key: "main" },
  { key: "admin", label: "Admin", testId: "nav-admin" },
];

function Frame({ items }: { items: SectionNavItem[] }) {
  return (
    <div className="mx-auto w-full max-w-(--page-max) px-4 sm:px-6 lg:px-8">
      <div className="flex flex-col items-stretch gap-6 lg:flex-row lg:items-start">
        <SectionNav
          items={items}
          groups={GROUPS}
          activeId={items[1]?.id ?? null}
          navLabel="World navigation"
          navTestId="fixture-section-nav"
          toggleTestId="fixture-section-nav-toggle"
          collapseStorageKey="tf:fixture-section-nav-collapsed"
        />
        <p className="min-w-0 flex-1 text-sm text-muted-foreground">
          The page beside the navigation.
        </p>
      </div>
    </div>
  );
}

export const fixtures: Fixtures = {
  SectionNav: {
    ordinary: () => <Frame items={ORDINARY} />,
    stress: () => <Frame items={STRESS} />,
  },
};
