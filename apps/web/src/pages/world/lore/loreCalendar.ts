import type {
  LoreCalendarRecord,
  LoreDateRecord,
  LoreEntryRecord,
} from "@/types/lore";

/**
 * Spec 108 (US5): reading dates on a world's own calendar. Pure, so the
 * timeline, the entry page and the editor say a date the same way.
 */

type Calendar = Pick<LoreCalendarRecord, "months" | "eras">;

/** The era a year falls in: the latest to have begun by then. */
export function eraOf(
  year: number,
  eras: Calendar["eras"],
): Calendar["eras"][number] | null {
  let found: Calendar["eras"][number] | null = null;
  for (const era of eras) {
    if (era.startYear <= year && (!found || era.startYear > found.startYear))
      found = era;
  }
  return found;
}

/** "3 Thaw 1042" / "Thaw 1042" / "1042", with the era when it has one. */
export function formatLoreDate(
  date: LoreDateRecord,
  calendar: Calendar,
): string {
  const month =
    date.month != null
      ? (calendar.months[date.month - 1]?.name ?? `Month ${date.month}`)
      : null;
  const parts = [
    date.day != null ? String(date.day) : null,
    month,
    String(date.year),
  ].filter(Boolean);
  const era = eraOf(date.year, calendar.eras);
  return era ? `${parts.join(" ")}, ${era.name}` : parts.join(" ");
}

/** A date, or a range "from – to". */
export function formatLoreSpan(
  start: LoreDateRecord,
  end: LoreDateRecord | null | undefined,
  calendar: Calendar,
): string {
  return end
    ? `${formatLoreDate(start, calendar)} – ${formatLoreDate(end, calendar)}`
    : formatLoreDate(start, calendar);
}

export function compareLoreDates(a: LoreDateRecord, b: LoreDateRecord): number {
  return (
    a.year - b.year ||
    (a.month ?? 0) - (b.month ?? 0) ||
    (a.day ?? 0) - (b.day ?? 0)
  );
}

export type TimelineYear<E> = {
  year: number;
  era: string | null;
  entries: E[];
};

/** Dated entries in order, grouped by the year they begin; an era named on
 * the first year shown of it. Undated entries are left out. */
export function timelineOf<
  E extends Pick<LoreEntryRecord, "title" | "dateStart">,
>(entries: E[], calendar: Calendar): TimelineYear<E>[] {
  const dated = entries
    .filter((e): e is E & { dateStart: LoreDateRecord } => !!e.dateStart)
    .sort(
      (a, b) =>
        compareLoreDates(a.dateStart, b.dateStart) ||
        a.title.localeCompare(b.title),
    );
  const years: TimelineYear<E>[] = [];
  let lastEra: string | null = null;
  for (const entry of dated) {
    const year = entry.dateStart.year;
    let group = years[years.length - 1];
    if (!group || group.year !== year) {
      const era = eraOf(year, calendar.eras)?.name ?? null;
      group = { year, era: era !== lastEra ? era : null, entries: [] };
      lastEra = era;
      years.push(group);
    }
    group.entries.push(entry);
  }
  return years;
}
