import { MoreHorizontal } from "lucide-react";
import {
  LONG_TOKEN,
  stressName,
  stressText,
} from "@thunderforge/layout-fit/content";
import { Badge } from "../badge";
import { Button } from "../button";
import type { Fixtures } from "../fixtures.ts";
import {
  Gallery,
  GallerySkeleton,
  type GalleryColumn,
  type GalleryEntry,
  type GallerySection,
  type GalleryView,
} from "./Gallery.tsx";

interface Thing {
  id: string;
  name: string;
  line: string;
  tag: string;
  incomplete?: boolean;
}

const COLUMNS: GalleryColumn<Thing>[] = [
  { key: "tag", label: "Tag", cell: (it) => it.tag },
  { key: "line", label: "What it is", cell: (it) => it.line },
];

const entryOf = (it: Thing): GalleryEntry => ({
  id: it.id,
  title: it.name,
  href: `/things/${it.id}`,
  portrait: null,
  incomplete: it.incomplete,
  summary: it.line,
  facts: (
    <Badge
      variant="outline"
      className="h-auto max-w-full whitespace-normal wrap-anywhere"
    >
      {it.tag}
    </Badge>
  ),
  action: it.incomplete ? (
    <Button variant="outline" size="sm">
      Give to a player
    </Button>
  ) : undefined,
  menu: (
    <Button variant="ghost" size="icon" aria-label={`More for ${it.name}`}>
      <MoreHorizontal />
    </Button>
  ),
});

const ORDINARY: GallerySection<Thing>[] = [
  {
    key: "few",
    title: "Player characters",
    shape: "card",
    groups: [
      {
        key: "all",
        items: [
          {
            id: "a",
            name: "Tamsin Rook",
            line: "Level 3 Human Bard",
            tag: "Unassigned",
            incomplete: true,
          },
          { id: "b", name: "Odo Marsh", line: "Level 5 Ranger", tag: "Jonas" },
          { id: "c", name: "Elowen Vire", line: "Level 5 Wizard", tag: "Ana" },
        ],
      },
    ],
  },
  {
    key: "many",
    title: "NPCs",
    shape: "row",
    groups: [
      {
        key: "giant",
        label: "Giant",
        items: [{ id: "d", name: "Ogre", line: "Giant", tag: "Hidden" }],
      },
      {
        key: "human",
        label: "Human",
        items: [
          { id: "e", name: "Innkeeper", line: "Human", tag: "Seen" },
          { id: "f", name: "Harbour master", line: "Human", tag: "Seen" },
        ],
      },
    ],
  },
];

const stressed = (seed: string, count: number): Thing[] =>
  Array.from({ length: count }, (_, i) => ({
    id: `${seed}-${i}`,
    name: i === 0 ? LONG_TOKEN : stressName(`${seed}-${i}`),
    line: stressText(`${seed}-line-${i}`),
    tag: i === 1 ? LONG_TOKEN : stressName(`${seed}-tag-${i}`),
    incomplete: i % 2 === 0,
  }));

const STRESS: GallerySection<Thing>[] = [
  {
    key: "few",
    title: stressName("gallery-title"),
    shape: "card",
    groups: [{ key: "all", items: stressed("few", 7) }],
  },
  {
    key: "many",
    title: "NPCs",
    shape: "row",
    aside: <Button variant="outline">Group by type</Button>,
    groups: [
      { key: "long", label: LONG_TOKEN, items: stressed("many", 9) },
      { key: "one", label: "One", items: stressed("one", 1) },
    ],
  },
];

const shown = (
  sections: GallerySection<Thing>[],
  view: GalleryView,
  portraits = true,
  selecting = false,
) => (
  <Gallery
    label="Things"
    sections={sections}
    entry={entryOf}
    view={view}
    portraits={portraits}
    columns={COLUMNS}
    selection={
      selecting
        ? { selected: new Set(["few-0", "many-1"]), onToggle: () => {} }
        : undefined
    }
    empty={<p>Nothing matches. Try another word.</p>}
  />
);

export const fixtures: Fixtures = {
  Gallery: {
    ordinary: () => shown(ORDINARY, "grid"),
    stress: () => (
      <div className="grid grid-cols-1 gap-10">
        {shown(STRESS, "grid", true, true)}
        {shown(STRESS, "grid", false)}
        {shown(STRESS, "table", true, true)}
      </div>
    ),
    empty: () => shown([], "grid"),
  },
  GallerySkeleton: {
    ordinary: () => <GallerySkeleton label="actors" />,
    stress: () => <GallerySkeleton label={LONG_TOKEN} />,
    container: 320,
  },
};
