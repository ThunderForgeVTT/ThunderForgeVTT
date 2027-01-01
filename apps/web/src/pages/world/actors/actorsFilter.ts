import type {
  ActorSummaryField,
  ActorSummaryKey,
  GalleryActor,
} from "@/api/actorsGallery";
import {
  ACTOR_FILTERS,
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

function comparator(choice: ActorsChoice) {
  return (a: GalleryActor, b: GalleryActor): number => {
    switch (choice.sort) {
      case "name":
        return byName(a, b);
      case "changed":
        return (
          Date.parse(b.changedAt) - Date.parse(a.changedAt) || byName(a, b)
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
  if (choice.group === "none" || !typeLabel) {
    return [{ key: "all", items: npcs }];
  }
  const groups = new Map<string, ActorGroup>();
  for (const actor of npcs) {
    const key = fold(actor.creatureType ?? "");
    const group = groups.get(key);
    if (group) group.items.push(actor);
    else {
      groups.set(key, {
        key: key || "none",
        label: actor.creatureType ?? `No ${typeLabel.toLowerCase()}`,
        items: [actor],
      });
    }
  }
  // One heading saying that nobody has one is no grouping at all.
  if (groups.size === 1 && groups.has("")) return [{ key: "all", items: npcs }];
  return [...groups]
    .sort(([a], [b]) =>
      a === "" || b === "" ? (a === "" ? 1 : -1) : collator.compare(a, b),
    )
    .map(([, group]) => group);
}

/**
 * Everything the page draws from one read of the world: which actors match,
 * in which order and groups, and what each filter would leave.
 */
export function filterActors(
  actors: readonly GalleryActor[],
  fields: readonly ActorSummaryField[],
  choice: ActorsChoice,
): FilteredActors {
  const fieldLabel = (key: ActorFilter): string | undefined => {
    if (key === "player") return "Player";
    if (key === "visible") return "Visible to players";
    return fields.find((field) => field.key === FIELD_OF[key])?.label;
  };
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
    const name = fold(actor.label);
    const base =
      isShown(actor, choice.show) && words.every((word) => name.includes(word));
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
          label: key === "player" ? "Someone else" : value,
          count: 0,
          selected: true,
        });
      }
    }
    if (tally.size === 0) return [];
    return [
      {
        key,
        label: label ?? key,
        values: [...tally.values()].sort((a, b) =>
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
