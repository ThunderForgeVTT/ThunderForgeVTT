import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { getLoreUpkeep, type LoreUpkeepRecord } from "@/api/lore";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { useLoreChanged } from "./useLoreChanged";
import type { LoreEntryRecord } from "@/types/lore";

/** The letter an entry files under: its first letter, or `#`. */
export function indexLetter(title: string): string {
  const first = title
    .trim()
    .replace(/^(the|a|an)\s+/i, "")
    .charAt(0)
    .toLocaleUpperCase();
  return /\p{L}/u.test(first) ? first : "#";
}

/** Entries grouped by letter, letters in order, `#` last. */
export function groupByLetter<T extends Pick<LoreEntryRecord, "title">>(
  entries: readonly T[],
): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const entry of entries) {
    const letter = indexLetter(entry.title);
    groups.set(letter, [...(groups.get(letter) ?? []), entry]);
  }
  return [...groups.entries()]
    .map(([letter, list]): [string, T[]] => [
      letter,
      [...list].sort((a, b) =>
        a.title.localeCompare(b.title, undefined, { sensitivity: "base" }),
      ),
    ])
    .sort(([a], [b]) => (a === "#" ? 1 : b === "#" ? -1 : a.localeCompare(b)));
}

/**
 * Spec 108 (FR-018, FR-020): every entry the reader may see from A to Z,
 * with a jump bar, and a way to wander to one at random. Built from the
 * list the page already holds.
 */
export function LoreAtoZ({
  worldId,
  entries,
}: {
  worldId: string;
  entries: readonly LoreEntryRecord[];
}) {
  const navigate = useNavigate();
  const groups = useMemo(() => groupByLetter(entries), [entries]);
  if (entries.length === 0) return null;
  const href = (id: string) => `/world/${worldId}/lore/${id}/view`;
  return (
    // The random pick sits beside the summary, not in it: a summary is a
    // control of its own, and may not hold another.
    <div className="relative">
      <details className="group rounded-xl border p-4" data-testid="lore-a-z">
        <summary className="w-fit cursor-pointer py-1 font-semibold">
          A–Z index
        </summary>
        <nav aria-label="Letters" className="mt-3 flex flex-wrap gap-1">
          {groups.map(([letter]) => (
            <a
              key={letter}
              href={`#lore-letter-${letter}`}
              className="min-w-7 rounded px-1.5 py-0.5 text-center text-sm text-primary hover:bg-muted"
            >
              {letter}
            </a>
          ))}
        </nav>
        <div className="mt-3 columns-1 gap-6 sm:columns-2 lg:columns-3">
          {groups.map(([letter, list]) => (
            <section
              key={letter}
              id={`lore-letter-${letter}`}
              className="mb-3 break-inside-avoid"
            >
              <h3 className="text-sm font-semibold text-muted-foreground">
                {letter}
              </h3>
              <ul className="grid gap-0.5 text-sm">
                {list.map((entry) => (
                  <li key={entry.id}>
                    <Link
                      to={href(entry.id)}
                      className="text-primary hover:underline"
                    >
                      {entry.title}
                    </Link>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      </details>
      <Button
        size="sm"
        variant="secondary"
        className="absolute top-4 right-4"
        data-testid="lore-random"
        onClick={() => {
          const pick = entries[Math.floor(Math.random() * entries.length)];
          if (pick) navigate(href(pick.id));
        }}
      >
        Random entry
      </Button>
    </div>
  );
}

/**
 * Spec 108 (FR-014, FR-019): what the world's lore needs, for whoever
 * runs it. Each list is shown only when it has something in it.
 */
export function LoreUpkeepPanel({ worldId }: { worldId: string }) {
  const [upkeep, setUpkeep] = useState<LoreUpkeepRecord | null>(null);
  // Spec 113: kept current as anyone changes the world's lore.
  const [changed, setChanged] = useState(0);
  useLoreChanged(worldId, "any", () => setChanged((n) => n + 1));
  useEffect(() => {
    let live = true;
    getLoreUpkeep(worldId)
      .then((found) => live && setUpkeep(found))
      .catch(() => live && setUpkeep(null));
    return () => {
      live = false;
    };
  }, [worldId, changed]);
  if (!upkeep) return null;
  const { wanted, orphans, staleDrafts, duplicateTitles } = upkeep;
  if (
    wanted.length +
      orphans.length +
      staleDrafts.length +
      duplicateTitles.length ===
    0
  ) {
    return null;
  }
  const link = (e: { id: string; title: string }) => (
    <Link
      key={e.id}
      to={`/world/${worldId}/lore/${e.id}/view`}
      className="text-primary hover:underline"
    >
      {e.title}
    </Link>
  );
  const joined = (list: { id: string; title: string }[]) =>
    list.flatMap((e, i) => (i === 0 ? [link(e)] : [", ", link(e)]));
  return (
    <Card className="grid gap-4 p-4" data-testid="lore-upkeep">
      <h3 className="font-semibold">Upkeep</h3>
      {wanted.length > 0 ? (
        <section data-testid="lore-wanted">
          <h4 className="text-sm font-semibold">Wanted</h4>
          <p className="text-sm text-muted-foreground">
            Titles links ask for that nothing has yet.
          </p>
          <ul className="mt-1 grid gap-1 text-sm">
            {wanted.map((w) => (
              <li key={w.title}>
                <span className="font-medium text-destructive">{w.title}</span>
                <span className="text-muted-foreground"> — asked by </span>
                {joined(w.askedBy)}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {orphans.length > 0 ? (
        <section data-testid="lore-orphans">
          <h4 className="text-sm font-semibold">Unconnected</h4>
          <p className="text-sm text-muted-foreground">
            Nothing links here, and they link to nothing.
          </p>
          <p className="mt-1 text-sm">{joined(orphans)}</p>
        </section>
      ) : null}
      {staleDrafts.length > 0 ? (
        <section data-testid="lore-stale-drafts">
          <h4 className="text-sm font-semibold">Drafts left alone</h4>
          <p className="text-sm text-muted-foreground">
            Hidden, and not edited for 30 days.
          </p>
          <p className="mt-1 text-sm">{joined(staleDrafts)}</p>
        </section>
      ) : null}
      {duplicateTitles.length > 0 ? (
        <section data-testid="lore-duplicates">
          <h4 className="text-sm font-semibold">Titles used twice</h4>
          <p className="text-sm text-muted-foreground">
            Links go to the oldest; rename one or make the other an alias.
          </p>
          <ul className="mt-1 grid gap-1 text-sm">
            {duplicateTitles.map((d) => (
              <li key={d.title}>{joined(d.entries)}</li>
            ))}
          </ul>
        </section>
      ) : null}
    </Card>
  );
}
