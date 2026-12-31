import type {
  ActorSummaryField,
  ActorSummaryKey,
  GalleryActor,
} from "@/api/actorsGallery";
import {
  ACTOR_FILTERS,
  NONE,
  fold,
  type ActorFilter,
  type ActorsChoice,
  type ActorsShow,
} from "./actorsChoice";

export interface FacetValue {
  /** What the address holds. */
  value: string;
  label: string;
  /** How many would be left with this value, the other filters kept. */
  count: number;
  selected: boolean;
}

export interface Facet {
  key: ActorFilter;
  label: string;
  values: FacetValue[];
}

export interface ActorGroup {
  key: string;
  label?: string;
  items: GalleryActor[];
}

export interface FilteredActors {
  /** Every actor that matches, in order. */
  matches: GalleryActor[];
  characters: GalleryActor[];
  npcs: ActorGroup[];
  facets: Facet[];
  /** Of all actors, not only the matching ones. */
  counts: Record<ActorsShow, number>;
}

const collator = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: "base",
});

/** What our own filters are called; the others use the system's words. */
const OWN_LABEL: Partial<Record<ActorFilter, string>> = {
  player: "Player",
  home: "Home town",
  faction: "Faction",
  visible: "Visible to players",
};

const FIELD_OF: Partial<Record<ActorFilter, ActorSummaryKey>> = {
  level: "LEVEL",
  class: "CLASS",
  race: "RACE",
  type: "TYPE",
};

type Pair = { value: string; label: string };
const text = (value: string | null): Pair[] =>
  value ? [{ value, label: value }] : [];

function valuesOf(actor: GalleryActor, key: ActorFilter): Pair[] {
  switch (key) {
    case "player":
      return actor.player
        ? [{ value: actor.player.memberId, label: actor.player.username }]
        : [];
    case "home":
      return actor.homeTown
        ? text(actor.homeTown.text)
        : [{ value: NONE, label: "No home town" }];
    case "faction":
      return actor.faction
        ? text(actor.faction.text)
        : [{ value: NONE, label: "No faction" }];
    case "level":
      return actor.level === null ? [] : text(String(actor.level));
    case "class":
      return actor.classes.flatMap(text);
    case "race":
      return text(actor.race);
    case "type":
      return text(actor.creatureType);
    case "visible":
      // A character is always visible, and a player is told nothing.
      if (!actor.isNpc || actor.visibleToPlayers === null) return [];
      return actor.visibleToPlayers
        ? [{ value: "yes", label: "Players can see" }]
        : [{ value: "no", label: "Hidden from players" }];
  }
}

export function isShown(actor: GalleryActor, show: ActorsShow): boolean {
  switch (show) {
    case "everyone":
      return true;
    case "unassigned":
      return !actor.isNpc && !actor.player;
    case "characters":
      return !actor.isNpc;
    case "npcs":
      return actor.isNpc;
  }
}

const byName = (a: GalleryActor, b: GalleryActor) =>
  collator.compare(a.label, b.label) || (a.actorId < b.actorId ? -1 : 1);

/** By name, and what has none after everything that has one. */
const noneLast = (a: string, b: string) =>
  Number(a === "") - Number(b === "") || collator.compare(a, b);

function comparator(choice: ActorsChoice) {
  return (a: GalleryActor, b: GalleryActor): number => {
    switch (choice.sort) {
      case "name":
        return byName(a, b);
      case "changed":
        return (
          Date.parse(b.changedAt) - Date.parse(a.changedAt) || byName(a, b)
        );
      case "home":
        return (
          noneLast(a.homeTown?.text ?? "", b.homeTown?.text ?? "") ||
          byName(a, b)
        );
      case "level":
        // Highest first; an actor without a level goes last.
        return (b.level ?? -Infinity) === (a.level ?? -Infinity)
          ? byName(a, b)
          : (b.level ?? -Infinity) - (a.level ?? -Infinity);
      case "default":
        return (
          Number(a.isNpc) - Number(b.isNpc) ||
          Number(a.player !== null) - Number(b.player !== null) ||
          byName(a, b)
        );
    }
  };
}

function groupNpcs(
  npcs: GalleryActor[],
  typeLabel: string | undefined,
  choice: ActorsChoice,
): ActorGroup[] {
  const by = {
    type: { label: typeLabel, of: (a: GalleryActor) => a.creatureType },
    home: { label: OWN_LABEL.home, of: (a: GalleryActor) => a.homeTown?.text },
    faction: {
      label: OWN_LABEL.faction,
      of: (a: GalleryActor) => a.faction?.text,
    },
    none: undefined,
  }[choice.group];
  if (!by?.label) return [{ key: "all", items: npcs }];
  const groups = new Map<string, ActorGroup>();
  for (const actor of npcs) {
    const value = by.of(actor) ?? "";
    const key = fold(value);
    const group = groups.get(key);
    if (group) group.items.push(actor);
    else {
      groups.set(key, {
        key: key || "none",
        label: value || `No ${by.label.toLowerCase()}`,
        items: [actor],
      });
    }
  }
  // One heading saying that nobody has one is no grouping at all.
  if (groups.size === 1 && groups.has("")) return [{ key: "all", items: npcs }];
  return [...groups]
    .sort(([a], [b]) => noneLast(a, b))
    .map(([, group]) => group);
}

/** A chosen value that no actor has. An id says nothing about who it was. */
function missingLabel(key: ActorFilter, value: string): string {
  if (key === "player") return "Someone else";
  if (fold(value) !== NONE) return value;
  if (key === "home") return "No home town";
  return key === "faction" ? "No faction" : value;
}

const isNoneValue = (key: ActorFilter, { value }: FacetValue) =>
  (key === "home" || key === "faction") && fold(value) === NONE;

/**
 * Everything the page draws from one read of the world: which actors match,
 * in which order and groups, and what each filter would leave.
 */
export function filterActors(
  actors: readonly GalleryActor[],
  fields: readonly ActorSummaryField[],
  choice: ActorsChoice,
): FilteredActors {
  const fieldLabel = (key: ActorFilter): string | undefined =>
    OWN_LABEL[key] ??
    fields.find((field) => field.key === FIELD_OF[key])?.label;
  const wanted = Object.fromEntries(
    ACTOR_FILTERS.map((key) => [key, new Set(choice.filters[key].map(fold))]),
  ) as Record<ActorFilter, Set<string>>;
  const words = fold(choice.q).split(/\s+/).filter(Boolean);

  const counts: Record<ActorsShow, number> = {
    everyone: 0,
    unassigned: 0,
    characters: 0,
    npcs: 0,
  };
  const shows = Object.keys(counts) as ActorsShow[];
  const tallies = new Map<ActorFilter, Map<string, FacetValue>>(
    ACTOR_FILTERS.map((key) => [key, new Map()]),
  );
  const matches: GalleryActor[] = [];

  for (const actor of actors) {
    for (const show of shows) if (isShown(actor, show)) counts[show] += 1;
    const found = [actor.label, actor.homeTown?.text, actor.faction?.text]
      .map((part) => fold(part ?? ""))
      .join("\n");
    const base =
      isShown(actor, choice.show) &&
      words.every((word) => found.includes(word));
    const values = ACTOR_FILTERS.map(
      (key) => [key, valuesOf(actor, key)] as const,
    );
    const failed = values.filter(
      ([key, own]) =>
        wanted[key].size > 0 &&
        !own.some((pair) => wanted[key].has(fold(pair.value))),
    );
    if (base && failed.length === 0) matches.push(actor);
    for (const [key, own] of values) {
      // What this value would leave: every other filter must let it through.
      const counted = base && failed.every(([failedKey]) => failedKey === key);
      const tally = tallies.get(key)!;
      const seen = new Set<string>();
      for (const { value, label } of own) {
        const id = fold(value);
        if (seen.has(id)) continue;
        seen.add(id);
        const entry = tally.get(id) ?? {
          value,
          label,
          count: 0,
          selected: wanted[key].has(id),
        };
        if (counted) entry.count += 1;
        tally.set(id, entry);
      }
    }
  }

  matches.sort(comparator(choice));
  const facets = ACTOR_FILTERS.flatMap((key): Facet[] => {
    const label = fieldLabel(key);
    const tally = tallies.get(key)!;
    // A chosen value nobody has must still be there to take away.
    for (const value of choice.filters[key]) {
      if (!tally.has(fold(value))) {
        tally.set(fold(value), {
          value,
          label: missingLabel(key, value),
          count: 0,
          selected: true,
        });
      }
    }
    // Nobody has one: a filter that only says so has nothing to choose.
    if ([...tally.values()].every((v) => isNoneValue(key, v) && !v.selected))
      return [];
    return [
      {
        key,
        label: label ?? key,
        values: [...tally.values()].sort(
          (a, b) =>
            Number(isNoneValue(key, a)) - Number(isNoneValue(key, b)) ||
            collator.compare(a.label, b.label),
        ),
      },
    ];
  });

  return {
    matches,
    characters: matches.filter((actor) => !actor.isNpc),
    npcs: groupNpcs(
      matches.filter((actor) => actor.isNpc),
      fieldLabel("type"),
      choice,
    ),
    facets,
    counts,
  };
}
