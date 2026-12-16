import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import {
  getWorldCalendar,
  removeLoreMapPin,
  setLoreEntryDate,
  setLoreMapPin,
} from "@/api/lore";
import type {
  LoreCalendarRecord,
  LoreDateRecord,
  LoreEntryRecord,
} from "@/types/lore";
import type { WorldImage } from "@/types/world";
import { formatLoreSpan } from "./loreCalendar";

/** The world's calendar, loaded once per world. */
export function useWorldCalendar(worldId: string): LoreCalendarRecord | null {
  const [calendar, setCalendar] = useState<LoreCalendarRecord | null>(null);
  useEffect(() => {
    let live = true;
    getWorldCalendar(worldId)
      .then((c) => live && setCalendar(c))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [worldId]);
  return calendar;
}

/** Spec 108 (US5): when an entry happened, under its title. */
export function LoreWhen({
  worldId,
  entry,
}: {
  worldId: string;
  entry: LoreEntryRecord;
}) {
  const calendar = useWorldCalendar(worldId);
  if (!entry.dateStart || !calendar) return null;
  return (
    <p className="text-sm text-muted-foreground" data-testid="lore-when">
      <Link
        to={`/world/${worldId}/lore/timeline`}
        className="hover:text-foreground hover:underline"
      >
        {formatLoreSpan(entry.dateStart, entry.dateEnd, calendar)}
      </Link>
    </p>
  );
}

type DraftDate = { year: string; month: string; day: string };

const toDraft = (d: LoreDateRecord | null | undefined): DraftDate => ({
  year: d ? String(d.year) : "",
  month: d?.month != null ? String(d.month) : "",
  day: d?.day != null ? String(d.day) : "",
});

const fromDraft = (d: DraftDate): LoreDateRecord | null => {
  if (!d.year.trim()) return null;
  return {
    year: Number(d.year),
    month: d.month ? Number(d.month) : null,
    day: d.month && d.day.trim() ? Number(d.day) : null,
  };
};

function DateFields({
  label,
  testId,
  calendar,
  value,
  onChange,
}: {
  label: string;
  testId: string;
  calendar: LoreCalendarRecord;
  value: DraftDate;
  onChange: (next: DraftDate) => void;
}) {
  return (
    <fieldset className="grid gap-1 text-sm" data-testid={testId}>
      <legend className="font-medium">{label}</legend>
      <div className="flex flex-wrap gap-2">
        <Input
          className="w-20"
          inputMode="numeric"
          aria-label={`${label}: day`}
          placeholder="Day"
          value={value.day}
          disabled={!value.month}
          onChange={(e) => onChange({ ...value, day: e.target.value })}
          data-testid={`${testId}-day`}
        />
        <select
          aria-label={`${label}: month`}
          className="h-8 rounded-lg border border-input bg-transparent px-2"
          value={value.month}
          onChange={(e) => onChange({ ...value, month: e.target.value })}
          data-testid={`${testId}-month`}
        >
          <option value="">Any month</option>
          {calendar.months.map((m, i) => (
            <option key={i} value={String(i + 1)}>
              {m.name}
            </option>
          ))}
        </select>
        <Input
          className="w-28"
          inputMode="numeric"
          aria-label={`${label}: year`}
          placeholder="Year"
          value={value.year}
          onChange={(e) => onChange({ ...value, year: e.target.value })}
          data-testid={`${testId}-year`}
        />
      </div>
    </fieldset>
  );
}

/** Spec 108 (FR-031): date the entry, or a range, on the world's calendar. */
export function LoreDateEditor({
  worldId,
  entry,
  onEntryChanged,
}: {
  worldId: string;
  entry: LoreEntryRecord;
  onEntryChanged: (change: Partial<LoreEntryRecord>) => void;
}) {
  const calendar = useWorldCalendar(worldId);
  const [start, setStart] = useState(() => toDraft(entry.dateStart));
  const [end, setEnd] = useState(() => toDraft(entry.dateEnd));
  const [status, setStatus] = useState<string | null>(null);
  if (!calendar) return null;

  const save = async (s: DraftDate, e: DraftDate) => {
    try {
      const saved = await setLoreEntryDate(
        entry.id,
        fromDraft(s),
        fromDraft(e),
      );
      onEntryChanged({ dateStart: saved.dateStart, dateEnd: saved.dateEnd });
      setStatus("Saved.");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not save.");
    }
  };

  return (
    <Card className="grid gap-3 p-4" data-testid="lore-date-editor">
      <div>
        <h2 className="font-semibold">When</h2>
        <p className="text-sm text-muted-foreground">
          A year, a month or a day on the world's calendar puts this entry on
          the{" "}
          <Link
            to={`/world/${worldId}/lore/timeline`}
            className="text-primary hover:underline"
          >
            timeline
          </Link>
          .
        </p>
      </div>
      <DateFields
        label="From"
        testId="lore-date-start"
        calendar={calendar}
        value={start}
        onChange={setStart}
      />
      <DateFields
        label="Until (optional)"
        testId="lore-date-end"
        calendar={calendar}
        value={end}
        onChange={setEnd}
      />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          onClick={() => void save(start, end)}
          data-testid="lore-date-set"
        >
          Set date
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            const none = toDraft(null);
            setStart(none);
            setEnd(none);
            void save(none, none);
          }}
        >
          Undated
        </Button>
        {status ? (
          <span role="status" className="text-sm text-muted-foreground">
            {status}
          </span>
        ) : null}
      </div>
    </Card>
  );
}

/** A marker on a map: its point is the spot. */
export function MapMarker({ title }: { title: string }) {
  return (
    <svg
      viewBox="0 0 24 32"
      aria-hidden="true"
      className="h-7 w-[21px] drop-shadow-[0_1px_2px_rgb(0_0_0/0.6)]"
    >
      <path
        d="M12 0C5.4 0 0 5.2 0 11.7 0 20.4 12 32 12 32s12-11.6 12-20.3C24 5.2 18.6 0 12 0z"
        className="fill-primary stroke-background"
        strokeWidth="1.5"
      />
      <circle cx="12" cy="11.5" r="4" className="fill-background" />
      <title>{title}</title>
    </svg>
  );
}

/** Spec 108 (FR-032): put the entry on the world's map with a click. */
export function LorePinPlacer({
  map,
  entry,
  onEntryChanged,
}: {
  map: WorldImage | null | undefined;
  entry: LoreEntryRecord;
  onEntryChanged: (change: Partial<LoreEntryRecord>) => void;
}) {
  const [status, setStatus] = useState<string | null>(null);
  if (!map) return null;
  const pin = entry.mapPin ?? null;

  const run = async (work: () => Promise<LoreEntryRecord["mapPin"]>) => {
    try {
      onEntryChanged({ mapPin: await work() });
      setStatus("Saved.");
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not save.");
    }
  };

  return (
    <Card className="grid gap-3 p-4" data-testid="lore-pin-placer">
      <div>
        <h2 className="font-semibold">On the world map</h2>
        <p className="text-sm text-muted-foreground">
          Click the map where this entry belongs. Readers open it from its
          marker.
        </p>
      </div>
      <div
        className="relative w-full max-w-xl cursor-crosshair overflow-hidden rounded-lg border"
        style={{ aspectRatio: `${map.width} / ${map.height}` }}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          const clamp = (v: number) => Math.min(1, Math.max(0, v));
          const x = clamp((event.clientX - box.left) / box.width);
          const y = clamp((event.clientY - box.top) / box.height);
          void run(() => setLoreMapPin(entry.id, x, y));
        }}
        data-testid="lore-pin-map"
      >
        <img
          src={map.url}
          alt="The world map"
          draggable={false}
          className="absolute inset-0 size-full object-fill select-none"
        />
        {pin ? (
          <span
            className="pointer-events-none absolute -translate-x-1/2 -translate-y-full"
            style={{ left: `${pin.x * 100}%`, top: `${pin.y * 100}%` }}
            data-testid="lore-pin-marker"
          >
            <MapMarker title={entry.title} />
          </span>
        ) : null}
      </div>
      <div className="flex items-center gap-2">
        {pin ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              void run(() => removeLoreMapPin(entry.id).then(() => null))
            }
            data-testid="lore-pin-remove"
          >
            Take off the map
          </Button>
        ) : null}
        {status ? (
          <span role="status" className="text-sm text-muted-foreground">
            {status}
          </span>
        ) : null}
      </div>
    </Card>
  );
}

/** Spec 108 (FR-033): the last session this entry came up in. */
export function LoreLastCameUp({
  worldId,
  entry,
}: {
  worldId: string;
  entry: LoreEntryRecord;
}) {
  const last = entry.lastCameUpIn;
  if (!last) return null;
  return (
    <p
      className="text-sm text-muted-foreground"
      data-testid="lore-last-came-up"
    >
      Last came up in{" "}
      <Link
        to={`/world/${worldId}/lore/recaps#session-${last.number}`}
        className="text-primary hover:underline"
      >
        Session {last.number}: {last.title}
      </Link>
    </p>
  );
}
