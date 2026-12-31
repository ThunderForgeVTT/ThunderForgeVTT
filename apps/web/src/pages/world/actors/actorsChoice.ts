/**
 * Spec 132 R6: what the reader chose to see, as the page's address holds it.
 * Defaults are left out, so the plain address stays plain, and a parameter
 * that isn't a choice at all is the default.
 */
export const ACTOR_FILTERS = [
  "player",
  "home",
  "faction",
  "level",
  "class",
  "race",
  "type",
  "visible",
] as const;
export type ActorFilter = (typeof ACTOR_FILTERS)[number];

/** The filter value for an actor with no home town, or no faction. */
export const NONE = "none";

const SHOWS = ["everyone", "unassigned", "characters", "npcs"] as const;
export type ActorsShow = (typeof SHOWS)[number];

const SORTS = ["default", "name", "changed", "home", "level"] as const;
export type ActorsSort = (typeof SORTS)[number];

const GROUPS = ["type", "home", "faction", "none"] as const;
export type ActorsGroup = (typeof GROUPS)[number];

export interface ActorsChoice {
  show: ActorsShow;
  q: string;
  sort: ActorsSort;
  group: ActorsGroup;
  filters: Record<ActorFilter, string[]>;
}

function oneOf<T extends string>(
  allowed: readonly [T, ...T[]],
  value: string | null,
): T {
  return allowed.find((candidate) => candidate === value) ?? allowed[0];
}

export function readChoice(params: URLSearchParams): ActorsChoice {
  const filters = {} as Record<ActorFilter, string[]>;
  for (const key of ACTOR_FILTERS) {
    filters[key] = [...new Set(params.getAll(key).filter(Boolean))];
  }
  return {
    show: oneOf(SHOWS, params.get("show")),
    q: params.get("q") ?? "",
    sort: oneOf(SORTS, params.get("sort")),
    group: oneOf(GROUPS, params.get("group")),
    filters,
  };
}

/** `current` with this choice in it; parameters that aren't ours stay. */
export function writeChoice(
  current: URLSearchParams,
  choice: ActorsChoice,
): URLSearchParams {
  const next = new URLSearchParams(current);
  const set = (key: string, value: string, fallback: string) => {
    if (value === fallback) next.delete(key);
    else next.set(key, value);
  };
  set("show", choice.show, SHOWS[0]);
  set("q", choice.q, "");
  set("sort", choice.sort, SORTS[0]);
  set("group", choice.group, GROUPS[0]);
  for (const key of ACTOR_FILTERS) {
    next.delete(key);
    for (const value of choice.filters[key]) next.append(key, value);
  }
  return next;
}

/** The same choice with search and every filter taken away. */
export function clearNarrowing(choice: ActorsChoice): ActorsChoice {
  return {
    ...choice,
    show: "everyone",
    q: "",
    filters: readChoice(new URLSearchParams()).filters,
  };
}

export function isNarrowed(choice: ActorsChoice): boolean {
  return (
    choice.show !== "everyone" ||
    choice.q.trim() !== "" ||
    ACTOR_FILTERS.some((key) => choice.filters[key].length > 0)
  );
}

export function toggleFilter(
  choice: ActorsChoice,
  key: ActorFilter,
  value: string,
): ActorsChoice {
  const same = (other: string) => fold(other) === fold(value);
  const values = choice.filters[key];
  return {
    ...choice,
    filters: {
      ...choice.filters,
      [key]: values.some(same)
        ? values.filter((other) => !same(other))
        : [...values, value],
    },
  };
}

/** Case and accents don't tell two names apart: "Élan" is found by "elan". */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase()
    .trim();
}
