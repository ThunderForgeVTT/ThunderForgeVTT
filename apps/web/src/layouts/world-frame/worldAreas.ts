import type { SectionNavItem } from "@thunderforge/ui/section-nav/SectionNav.tsx";

/**
 * Spec 105 (FR-001 to FR-005): the places a world's frame offers, in its
 * navigation, on every page of the world.
 *
 * Each is a section of the world's home, at the address it has always had.
 * On the home a click scrolls there; anywhere else it opens the home at it.
 * The ids are the home's section ids, so the frame can mark the right one
 * whichever page is showing.
 */
export type WorldAreaId =
  | "overview"
  | "scenes"
  | "players"
  | "actors"
  | "lore"
  // Spec 106: what the table is after.
  | "objectives"
  | "items"
  | "books"
  | "abilities"
  | "brought"
  // Spec 126 US4: how much of the world's rules run.
  | "rules"
  | "settings"
  // Spec 123 US3: the world's links to the outside.
  | "connections"
  // Spec 105 US3: the player's own.
  | "character"
  | "carry";

export interface WorldArea extends SectionNavItem {
  id: WorldAreaId;
  /** An area with a page of its own (spec 105 US2): the navigation goes
   * there, while the home's section keeps `href`. */
  destination?: string;
  /** The section's heading, when it should say more than the label. */
  title?: string;
  description?: string;
}

export interface WorldAreasInput {
  worldId: string;
  isGm: boolean;
  managesContent: boolean;
  /** The system's word for abilities (spec 033 FR-003). */
  abilitiesLabel: string;
  /** A player who asked for the settings' address sees that section. */
  playerAskedForSettings?: boolean;
  /** Spec 125 T034: image generation and sharing generators are on, so
   * every member may see what is shared with the world. */
  sharingOpen?: boolean;
}

export const WORLD_NAV_GROUPS = [
  { key: "main" },
  { key: "admin", label: "Admin", testId: "world-nav-admin" },
] as const;

export function worldAreas({
  worldId,
  isGm,
  managesContent,
  abilitiesLabel,
  playerAskedForSettings = false,
  sharingOpen = false,
}: WorldAreasInput): WorldArea[] {
  const base = `/world/${worldId}`;
  const compendium = (tab: string) => `${base}/compendium?tab=${tab}`;
  const list: (WorldArea | false)[] = [
    {
      id: "overview",
      href: base,
      label: "Overview",
      icon: "compass",
      navTestId: "world-nav-overview",
      description:
        "Where the session starts, who is coming, and where the story left off.",
    },
    {
      id: "scenes",
      href: `${base}/scenes`,
      label: "Scenes",
      icon: "map",
      navTestId: "world-nav-scenes",
      description: isGm
        ? "Create scenes, import maps, write summaries, and control what players can see."
        : "Browse the maps the GM has made visible.",
    },
    {
      id: "players",
      href: `${base}/players`,
      label: "Players",
      icon: "actors",
      navTestId: "world-nav-players",
      description: isGm
        ? "See who's playing what character, invite players, and manage roles and membership."
        : "See who's playing what character in this world.",
    },
    {
      id: "actors",
      href: compendium("actors"),
      destination: `${base}/actors`,
      label: "Actors",
      icon: "skull",
      navTestId: "world-nav-actors",
      description:
        "Everyone in this world: the players' characters and the people and creatures they meet.",
    },
    {
      id: "lore",
      href: compendium("lore"),
      destination: `${base}/lore`,
      label: "Lore",
      icon: "quill",
      navTestId: "world-nav-lore",
      description: "What is written about this world.",
    },
    {
      id: "objectives",
      href: `${base}/objectives`,
      destination: `${base}/objectives`,
      label: "Objectives",
      icon: "crown",
      navTestId: "world-nav-objectives",
      description: "What the table is after, and how far it has come.",
    },
    {
      id: "items",
      href: compendium("items"),
      destination: `${base}/items`,
      label: "Items",
      icon: "inventory",
      navTestId: "world-nav-items",
      description: "Equipment and treasure, and what each costs.",
    },
    {
      id: "books",
      href: compendium("books"),
      destination: `${base}/books`,
      label: "Books",
      icon: "quill",
      navTestId: "world-nav-books",
      description: "The books this table is running, and what is in them.",
    },
    {
      id: "abilities",
      href: compendium("abilities"),
      destination: `${base}/abilities`,
      label: abilitiesLabel,
      icon: "spells",
      navTestId: "world-nav-abilities",
    },
    // Spec 048 US3: for whoever manages the world's content.
    managesContent && {
      id: "brought",
      href: compendium("brought"),
      label: "Brought by players",
      icon: "actors",
      navTestId: "world-nav-brought",
      group: "admin",
      description:
        "What players brought in on their sheets, waiting to be adopted into this world.",
    },
    isGm && {
      id: "rules",
      href: `${base}/rules`,
      destination: `${base}/rules`,
      label: "Rules coverage",
      icon: "spells",
      group: "admin",
      navTestId: "world-nav-rules",
      description:
        "How much of this world's spells, monsters, items and conditions the table runs, and what needs a ruling.",
    },
    (isGm || playerAskedForSettings) && {
      id: "settings",
      href: `${base}/settings/system`,
      label: "System settings & license",
      title: "System settings",
      icon: "settings",
      group: isGm ? "admin" : "main",
      navTestId: "world-nav-system-settings",
      description: isGm
        ? "What this world runs on, how it looks at the table, and who may add to it."
        : undefined,
    },
    // Spec 123 US3 (FR-035): the Game Master's. Spec 125 T034: while
    // sharing generators is on, every member's, to see what is shared.
    isGm
      ? {
          id: "connections",
          href: `${base}/settings/connections`,
          label: "Connections",
          icon: "connections",
          group: "admin",
          navTestId: "world-nav-connections",
          description:
            "What this world is connected to outside the app, and which map tools each player may use.",
        }
      : sharingOpen && {
          id: "connections",
          href: `${base}/settings/connections`,
          label: "Connections",
          icon: "connections",
          navTestId: "world-nav-connections",
          description: "The generators members share with this world.",
        },
  ];
  const areas = list.filter((area): area is WorldArea => !!area);
  return isGm ? areas : forPlayer(base, areas);
}

/**
 * Spec 105 (FR-016, Q4 c): a player's navigation leads with their own
 * sections, then the world's areas they may see. The ids, test ids and
 * addresses of the shared areas are the ones above; only their words
 * change to say whose they are. The home's address is their character.
 */
function forPlayer(base: string, areas: WorldArea[]): WorldArea[] {
  const by = (id: WorldAreaId) => areas.find((area) => area.id === id);
  const own: (WorldArea | undefined)[] = [
    {
      id: "character",
      href: base,
      label: "My character",
      icon: "actors",
      navTestId: "world-nav-character",
      description: "Who you are playing, and what happened last time.",
    },
    by("players") && {
      ...by("players")!,
      label: "Party",
      description: "Who you travel with.",
    },
    by("actors") && {
      ...by("actors")!,
      description: "Your party, and the people you've met.",
    },
    by("lore") && {
      ...by("lore")!,
      label: "What you know",
      description: "What your table knows about this world.",
    },
    by("objectives") && {
      ...by("objectives")!,
      label: "What we're after",
      description: "What your table is after, as it has been shared.",
    },
    {
      id: "carry",
      href: `${base}/carry`,
      label: "What you carry",
      icon: "inventory",
      navTestId: "world-nav-carry",
      description: "What your character holds.",
    },
  ];
  const overview = by("overview");
  const rest: (WorldArea | undefined)[] = [
    overview && {
      ...overview,
      href: `${base}/overview`,
      label: "The table",
      description: "Who is coming, the world at a glance, and its rules.",
    },
    by("scenes"),
    by("items"),
    by("books"),
    by("abilities"),
    // Spec 048: a Trusted Player manages content, so their queue stays.
    by("brought"),
    by("settings"),
    by("connections"),
  ];
  return [...own, ...rest].filter((area): area is WorldArea => !!area);
}

/**
 * The area a page of the world belongs to, so the frame marks it in the
 * navigation. `null` for the home, where the stream says which section is
 * in view, and for pages that belong to no area.
 */
export function areaForPath(
  worldId: string,
  pathname: string,
): WorldAreaId | null {
  const base = `/world/${worldId}`;
  if (!pathname.startsWith(`${base}/`)) return null;
  const rest = pathname.slice(base.length + 1).replace(/\/$/, "");
  const [first, second] = rest.split("/");
  switch (first) {
    case "lore":
      return "lore";
    // Spec 105 US6: the compendium's kinds have pages of their own.
    // "npcs" is the old address, which redirects here.
    case "actors":
    case "npcs":
      return "actors";
    case "items":
      return "items";
    case "abilities":
      return "abilities";
    case "books":
      return "books";
    case "objectives":
      return "objectives";
    case "item":
      return "items";
    case "ability":
      return "abilities";
    case "scenes":
      return second ? "scenes" : null;
    case "compendium":
      if (second === "npc") return "actors";
      if (second === "item") return "items";
      return null;
    case "actor-select":
      return "players";
    default:
      return null;
  }
}
