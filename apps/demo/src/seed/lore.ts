/**
 * The ambush's lore: three short entries the Game Master has already written,
 * so the wiki opens on something to read and links that go somewhere.
 *
 * Written for the demo; nothing here is drawn from a published adventure. No
 * entry is titled after a member of the cast, because a title would win the
 * `[[...]]` link that is meant to reach that character's sheet.
 */
import type { Row } from "../backend/state";

/** Spec 108 (US5): a date on the world's plain calendar. */
interface SeedDate {
  year: number;
  month: number | null;
  day: number | null;
}

interface SeedEntry {
  title: string;
  slug: string;
  tags: string[];
  /** Spec 132: a place or a faction somebody can belong to. */
  kind?: "location" | "faction";
  content: string;
  /** Spec 108 (US5): when it happened, so the timeline has a history. */
  dateStart?: SeedDate;
  dateEnd?: SeedDate;
}

const ENTRIES: SeedEntry[] = [
  {
    title: "The Grassy Path",
    slug: "the-grassy-path",
    kind: "location",
    tags: ["places"],
    dateStart: { year: 1012, month: null, day: null },
    dateEnd: { year: 1015, month: null, day: null },
    content: [
      "A cart road worn into the downs, two ruts and a ridge of grass between them.",
      "",
      "Where it dips between the rocks, the brush on the bank grows high enough to",
      "hide a crouching goblin. Travellers who know the road walk that stretch fast",
      "and do not stop to water their horses.",
      "",
      "See also [[The Ambush]].",
      "",
      ":::notice",
      "**Travellers beware.**",
      "",
      "Walk the dip between the rocks quickly, and keep together.",
      ":::",
      "",
      ":::secret road01",
      "The goblins have watched this road for a week.",
      ":::",
    ].join("\n"),
  },
  {
    title: "The Ambush",
    slug: "the-ambush",
    tags: ["adventure", "secrets"],
    dateStart: { year: 1042, month: 3, day: 14 },
    content: [
      "Goblins wait in the brush above [[The Grassy Path]], a hobgoblin keeps them",
      "in line, and a wolf lies behind the rocks for whoever runs.",
      "",
      "- The goblins break and flee once half of them fall.",
      "- The hobgoblin fights on until it is alone.",
      "- The wolf answers only to the hobgoblin's whistle.",
    ].join("\n"),
  },
  {
    title: "The Stoneward Oath",
    slug: "the-stoneward-oath",
    tags: ["characters"],
    dateStart: { year: 1031, month: 7, day: null },
    content: [
      "[[Brannoc Stoneward]] swore to see every traveller on the road home, and",
      "keeps the oath on a cord at his neck: a pebble from each road he has walked.",
      "",
      "[[Elowen Vire]] laughs at the pebbles, and has never once asked him to stop.",
    ].join("\n"),
  },
  {
    title: "The Brushwood Band",
    slug: "the-brushwood-band",
    tags: ["characters"],
    kind: "faction",
    content: [
      "Whoever lies in wait above [[The Grassy Path]] answers to the band, and the",
      "band answers to whoever shouts loudest.",
    ].join("\n"),
  },
];

/**
 * The seeded entries, each with the one revision its text was saved as.
 * `id(kind, n)` is the seed's own identifier scheme.
 */
export function seedLore(
  worldId: string,
  createdBy: string,
  at: string,
  id: (kind: number, index: number) => string,
): Row[] {
  return ENTRIES.map((entry, index) => {
    const entryId = id(20, index + 1);
    const revisionId = id(21, index + 1);
    return {
      id: entryId,
      worldId,
      title: entry.title,
      slug: entry.slug,
      content: entry.content,
      currentRevisionId: revisionId,
      createdBy,
      createdAt: at,
      updatedAt: at,
      parentId: null,
      kind: entry.kind ?? null,
      dateStart: entry.dateStart ?? null,
      dateEnd: entry.dateEnd ?? null,
      tags: [...entry.tags].sort(),
      permissions: [],
      revisions: [
        {
          id: revisionId,
          loreEntryId: entryId,
          contentMarkdown: entry.content,
          authorId: createdBy,
          restoredFromRevisionId: null,
          createdAt: at,
        },
      ],
    };
  });
}

/**
 * Spec 108 (US5): the sessions played so far, as the Game Master wrote them
 * up. Numbered in the order played; the recaps page shows the latest first.
 */
const RECAPS: { title: string; playedOn: string; body: string }[] = [
  {
    title: "On the road",
    playedOn: "2026-11-28",
    body: [
      "The party set out along [[The Grassy Path]] at first light, and",
      "[[Brannoc Stoneward]] added a pebble to the cord at his neck.",
    ].join("\n"),
  },
  {
    title: "Brush on the bank",
    playedOn: "2026-12-05",
    body: [
      "Where the road dips between the rocks, the brush moved against the wind.",
      "",
      "[[The Ambush]] was sprung before anyone could water the horses.",
    ].join("\n"),
  },
];

export function seedRecaps(
  worldId: string,
  at: string,
  id: (kind: number, index: number) => string,
): Row[] {
  return RECAPS.map((recap, index) => ({
    id: id(22, index + 1),
    worldId,
    number: index + 1,
    title: recap.title,
    playedOn: recap.playedOn,
    body: recap.body,
    createdAt: at,
    updatedAt: at,
  }));
}
