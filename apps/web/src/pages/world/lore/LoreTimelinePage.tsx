import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { getWorldLoreEntries, setWorldCalendar } from "@/api/lore";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import type { LoreCalendarRecord, LoreEntryRecord } from "@/types/lore";
import { formatLoreSpan, timelineOf } from "./loreCalendar";
import { useWorldCalendar } from "./LoreTimeAndPlace";

/**
 * Spec 108 (FR-031): the world's history in order. Every dated entry the
 * reader may see, by the year it begins, on the world's own calendar.
 */
export default function LoreTimelinePage() {
  const { world, isGm } = useWorldFrame();
  const worldId = world.id;
  const loaded = useWorldCalendar(worldId);
  // The loaded calendar, until the Game Master saves a new one here.
  const [calendar, setCalendar] = useState<LoreCalendarRecord | null>(loaded);
  const [entries, setEntries] = useState<LoreEntryRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useResetOnChange(loaded, () => setCalendar(loaded));
  useEffect(() => {
    let live = true;
    getWorldLoreEntries(worldId)
      .then((rows) => live && setEntries(rows))
      .catch(
        (e) => live && setError(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      live = false;
    };
  }, [worldId]);

  const years = useMemo(
    () => (entries && calendar ? timelineOf(entries, calendar) : []),
    [entries, calendar],
  );

  return (
    <div
      className="mx-auto grid w-full max-w-4xl gap-6 p-4 sm:p-6"
      data-testid="lore-timeline"
    >
      <header className="grid gap-1">
        <Link
          to={`/world/${worldId}/lore`}
          className="text-sm text-muted-foreground hover:text-foreground hover:underline"
        >
          ← Lore
        </Link>
        <h1 className="text-2xl font-semibold">Timeline</h1>
        <p className="text-sm text-muted-foreground">
          Every dated entry in order. Give an entry a date on its edit page.
        </p>
      </header>

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : !entries || !calendar ? (
        <Loader label="Loading the timeline" />
      ) : years.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nothing is dated yet.</p>
      ) : (
        <ol className="relative grid gap-6 border-l border-border pl-6">
          {years.map((group) => (
            <li
              key={group.year}
              className="grid gap-2"
              data-testid="lore-timeline-year"
            >
              {group.era ? (
                <p className="-ml-6 text-xs font-semibold tracking-widest text-primary uppercase">
                  {group.era}
                </p>
              ) : null}
              <h2 className="relative text-lg font-semibold tabular-nums">
                <span
                  aria-hidden="true"
                  className="absolute top-1/2 -left-[1.95rem] size-3 -translate-y-1/2 rounded-full border-2 border-background bg-primary"
                />
                {group.year}
              </h2>
              <ul className="grid gap-1">
                {group.entries.map((entry) => (
                  <li
                    key={entry.id}
                    className="flex flex-wrap items-baseline gap-x-3"
                  >
                    <Link
                      to={`/world/${worldId}/lore/${entry.id}/view`}
                      className="font-medium text-primary hover:underline"
                    >
                      {entry.title}
                    </Link>
                    <span className="text-sm text-muted-foreground">
                      {formatLoreSpan(
                        entry.dateStart!,
                        entry.dateEnd,
                        calendar,
                      )}
                    </span>
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      )}

      {isGm && calendar ? (
        <CalendarEditor
          worldId={worldId}
          calendar={calendar}
          onSaved={setCalendar}
        />
      ) : null}
    </div>
  );
}

type MonthDraft = { name: string; days: string };
type EraDraft = { name: string; startYear: string };

/** Spec 108 (FR-030): the world's months and eras. Game Master only. */
function CalendarEditor({
  worldId,
  calendar,
  onSaved,
}: {
  worldId: string;
  calendar: LoreCalendarRecord;
  onSaved: (calendar: LoreCalendarRecord) => void;
}) {
  const [months, setMonths] = useState<MonthDraft[]>(() =>
    calendar.months.map((m) => ({ name: m.name, days: String(m.days) })),
  );
  const [eras, setEras] = useState<EraDraft[]>(() =>
    calendar.eras.map((e) => ({
      name: e.name,
      startYear: String(e.startYear),
    })),
  );
  const [status, setStatus] = useState<string | null>(null);

  const save = async () => {
    try {
      const saved = await setWorldCalendar(worldId, {
        months: months.map((m) => ({ name: m.name, days: Number(m.days) })),
        eras: eras.map((e) => ({
          name: e.name,
          startYear: Number(e.startYear),
        })),
      });
      onSaved(saved);
      setStatus("Saved.");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not save.");
    }
  };

  return (
    <details
      className="rounded-xl border p-4"
      data-testid="lore-calendar-editor"
    >
      <summary className="cursor-pointer font-semibold">
        The world's calendar
      </summary>
      <Card className="mt-3 grid gap-4 border-0 p-0 shadow-none">
        <p className="text-sm text-muted-foreground">
          {calendar.isDefault
            ? "Twelve numbered months of thirty days until you name your own."
            : "Dates already given keep their numbers when months change."}
        </p>
        <fieldset className="grid gap-2">
          <legend className="text-sm font-medium">Months</legend>
          {months.map((m, i) => (
            <div key={i} className="flex items-center gap-2">
              <span className="w-6 text-right text-sm text-muted-foreground tabular-nums">
                {i + 1}
              </span>
              <Input
                value={m.name}
                aria-label={`Month ${i + 1}: name`}
                onChange={(e) =>
                  setMonths(
                    months.map((x, j) =>
                      j === i ? { ...x, name: e.target.value } : x,
                    ),
                  )
                }
                data-testid="lore-calendar-month-name"
              />
              <Input
                className="w-20"
                inputMode="numeric"
                value={m.days}
                aria-label={`Month ${i + 1}: days`}
                onChange={(e) =>
                  setMonths(
                    months.map((x, j) =>
                      j === i ? { ...x, days: e.target.value } : x,
                    ),
                  )
                }
                data-testid="lore-calendar-month-days"
              />
              <span className="text-sm text-muted-foreground">days</span>
              <button
                type="button"
                aria-label={`Remove month ${i + 1}`}
                className="text-muted-foreground hover:text-foreground disabled:opacity-40"
                disabled={months.length === 1}
                onClick={() => setMonths(months.filter((_, j) => j !== i))}
              >
                ×
              </button>
            </div>
          ))}
          <Button
            size="sm"
            variant="ghost"
            className="justify-self-start"
            disabled={months.length >= 24}
            onClick={() => setMonths([...months, { name: "", days: "30" }])}
          >
            Add a month
          </Button>
        </fieldset>
        <fieldset className="grid gap-2">
          <legend className="text-sm font-medium">Eras</legend>
          {eras.map((era, i) => (
            <div key={i} className="flex items-center gap-2">
              <Input
                value={era.name}
                aria-label={`Era ${i + 1}: name`}
                placeholder="Age of Ash"
                onChange={(e) =>
                  setEras(
                    eras.map((x, j) =>
                      j === i ? { ...x, name: e.target.value } : x,
                    ),
                  )
                }
                data-testid="lore-calendar-era-name"
              />
              <span className="text-sm whitespace-nowrap text-muted-foreground">
                from year
              </span>
              <Input
                className="w-24"
                inputMode="numeric"
                value={era.startYear}
                aria-label={`Era ${i + 1}: first year`}
                onChange={(e) =>
                  setEras(
                    eras.map((x, j) =>
                      j === i ? { ...x, startYear: e.target.value } : x,
                    ),
                  )
                }
                data-testid="lore-calendar-era-year"
              />
              <button
                type="button"
                aria-label={`Remove era ${i + 1}`}
                className="text-muted-foreground hover:text-foreground"
                onClick={() => setEras(eras.filter((_, j) => j !== i))}
              >
                ×
              </button>
            </div>
          ))}
          <Button
            size="sm"
            variant="ghost"
            className="justify-self-start"
            onClick={() => setEras([...eras, { name: "", startYear: "1" }])}
          >
            Add an era
          </Button>
        </fieldset>
        <div className="flex items-center gap-3">
          <Button
            size="sm"
            onClick={() => void save()}
            data-testid="lore-calendar-save"
          >
            Keep this calendar
          </Button>
          {status ? (
            <span role="status" className="text-sm text-muted-foreground">
              {status}
            </span>
          ) : null}
        </div>
      </Card>
    </details>
  );
}
