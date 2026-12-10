import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import type { Fixtures } from "../fixtures.ts";
import { Button } from "../button/Button.tsx";
import type { FantasyIconName } from "../fantasy-icon/FantasyIcon.tsx";
import { SectionStream, type StreamSection } from "./SectionStream.tsx";

/**
 * As the admin and world pages use it: inside the page's container, a
 * header, a nav of sections, and sections whose bodies resolve at once.
 * Sections below the fold show their placeholder until they come near,
 * which is what a reader sees there too.
 */
const ICONS: FantasyIconName[] = [
  "actors",
  "worlds",
  "tokens",
  "spark",
  "shield",
  "inventory",
];

function section(
  index: number,
  label: string,
  body: string,
  extra: Partial<StreamSection> = {},
): StreamSection {
  const id = `section-${index}`;
  return {
    id,
    href: index === 0 ? "/" : `/?section=${id}`,
    label,
    icon: ICONS[index % ICONS.length],
    navTestId: `nav-${id}`,
    render: () => (
      <div className="grid gap-3 rounded-xl border border-border p-4">
        <p className="text-sm">{body}</p>
        <Button size="sm" variant="secondary" className="justify-self-start">
          Save
        </Button>
      </div>
    ),
    ...extra,
  };
}

const ORDINARY: StreamSection[] = [
  section(0, "Members", "Everyone with an account on this instance."),
  section(1, "Worlds", "Every world, who owns it and whether play is paused."),
  section(2, "Storage", "What the instance stores, and how much room is left."),
  section(3, "Security", "Who can sign in, and how.", { group: "admin" }),
];

const STRESS: StreamSection[] = Array.from({ length: 12 }, (_, i) =>
  section(
    i,
    i % 4 === 0 ? LONG_TOKEN.slice(0, 40) : stressName(`stream-label-${i}`),
    stressText(`stream-body-${i}`),
    {
      title: i % 3 === 0 ? LONG_TOKEN : stressName(`stream-title-${i}`),
      description: stressText(`stream-description-${i}`),
      group: i >= 8 ? "admin" : undefined,
    },
  ),
);

const GROUPS = [{ key: "main" }, { key: "admin", label: "Admin" }];

function Page({
  sections,
  title,
  lede,
}: {
  sections: StreamSection[];
  title: string;
  lede: string;
}) {
  return (
    <div className="mx-auto w-full max-w-(--page-max) px-4 sm:px-6 lg:px-8">
      <SectionStream
        sections={sections}
        groups={GROUPS}
        navLabel="Admin navigation"
        navTestId="admin-sidebar-nav"
        toggleTestId="admin-sidebar-toggle"
        collapseStorageKey="tf:fixture-sidebar-collapsed"
        header={
          <header className="grid gap-2">
            <h1 className="text-2xl font-semibold text-balance sm:text-3xl">
              {title}
            </h1>
            <p className="max-w-[62ch] text-muted-foreground">{lede}</p>
          </header>
        }
      />
    </div>
  );
}

export const fixtures: Fixtures = {
  SectionStream: {
    ordinary: () => (
      <Page
        sections={ORDINARY}
        title="Instance administration"
        lede="Everything this instance runs on, from who can sign in to what it stores."
      />
    ),
    stress: () => (
      <Page
        sections={STRESS}
        title={LONG_TOKEN}
        lede={stressText("stream-lede")}
      />
    ),
  },
};
