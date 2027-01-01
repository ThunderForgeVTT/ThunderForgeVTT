import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Image,
  ImageOff,
  LayoutGrid,
  ListChecks,
  Search,
  Table2,
} from "lucide-react";
import { Button } from "@thunderforge/ui/button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@thunderforge/ui/select.tsx";
import type { ActorSummaryField } from "@/api/actorsGallery";
import { cn } from "@/lib/utils";
import type { ActorsChoice, ActorsShow, ActorsSort } from "./actorsChoice";
import type { ActorsLook } from "./actorsLook";

const SEARCH_AFTER_MS = 200;

const SEGMENTS =
  "flex w-fit max-w-full overflow-x-auto rounded-lg border border-border bg-secondary/40 p-1";

function Segment({
  pressed,
  onPress,
  children,
  testId,
  label,
}: {
  pressed: boolean;
  onPress: () => void;
  children: ReactNode;
  testId: string;
  label?: string;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      aria-label={label}
      title={label}
      onClick={onPress}
      data-testid={testId}
      className={cn(
        "inline-flex shrink-0 items-center gap-2 rounded-md px-3 py-1.5 text-sm font-medium transition-colors max-sm:min-h-10",
        "focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none focus-visible:ring-inset",
        pressed
          ? "bg-card text-foreground shadow-sm"
          : "text-muted-foreground hover:text-foreground",
      )}
    >
      {children}
    </button>
  );
}

/**
 * What is typed shows at once and reaches the address a moment later, so a
 * fast typist never waits for the list or loses a letter to it.
 */
function SearchField({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const [seen, setSeen] = useState(value);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // The address changed by itself: a cleared search, or a link followed.
  if (seen !== value) {
    setSeen(value);
    if (draft.trim() !== value.trim()) setDraft(value);
  }
  useEffect(() => () => clearTimeout(timer.current), []);
  return (
    <div className="relative min-w-0 flex-1 basis-60">
      <Search
        aria-hidden="true"
        className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
      />
      <Input
        type="search"
        aria-label="Search actors"
        placeholder="Search names, home towns, factions"
        className="pl-8 max-sm:h-11"
        value={draft}
        onChange={(event) => {
          const next = event.target.value;
          setDraft(next);
          clearTimeout(timer.current);
          timer.current = setTimeout(() => onChange(next), SEARCH_AFTER_MS);
        }}
        data-testid="actors-search"
      />
    </div>
  );
}

export function ActorsToolbar({
  choice,
  counts,
  fields,
  isGm,
  look,
  onChoice,
  onLook,
  selecting,
  onSelecting,
}: {
  choice: ActorsChoice;
  counts: Record<ActorsShow, number>;
  fields: readonly ActorSummaryField[];
  isGm: boolean;
  look: ActorsLook;
  onChoice: (change: Partial<ActorsChoice>) => void;
  onLook: (look: ActorsLook) => void;
  selecting: boolean;
  onSelecting: (selecting: boolean) => void;
}) {
  const shows: { value: ActorsShow; label: string }[] = [
    { value: "everyone", label: "Everyone" },
    ...(isGm
      ? [{ value: "unassigned" as const, label: "Unassigned characters" }]
      : []),
    { value: "characters", label: "Player characters" },
    { value: "npcs", label: "NPCs" },
  ];
  const levelWord = fields.find((field) => field.key === "LEVEL")?.label;
  const sorts: { value: ActorsSort; label: string }[] = [
    { value: "default", label: "Unassigned first" },
    { value: "name", label: "Name" },
    { value: "changed", label: "Recently changed" },
    { value: "home", label: "Home town" },
    ...(levelWord ? [{ value: "level" as const, label: levelWord }] : []),
  ];
  return (
    <div className="grid min-w-0 gap-3">
      <div role="group" aria-label="Which actors" className={SEGMENTS}>
        {shows.map(({ value, label }) => (
          <Segment
            key={value}
            pressed={choice.show === value}
            onPress={() => onChoice({ show: value })}
            testId={`actors-show-${value}`}
          >
            {label}
            <span className="font-normal tabular-nums">{counts[value]}</span>
          </Segment>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <SearchField value={choice.q} onChange={(q) => onChoice({ q })} />
        <Select
          value={choice.sort}
          onValueChange={(sort) => onChoice({ sort: sort as ActorsSort })}
        >
          <SelectTrigger
            aria-label="Sort by"
            className="max-sm:h-11! max-sm:flex-1"
            data-testid="actors-sort"
          >
            <span className="text-muted-foreground">Sort</span>
            <SelectValue />
          </SelectTrigger>
          <SelectContent position="popper">
            {sorts.map(({ value, label }) => (
              <SelectItem key={value} value={value}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <div role="group" aria-label="View" className={SEGMENTS}>
          <Segment
            pressed={look.view === "grid"}
            onPress={() => onLook({ ...look, view: "grid" })}
            testId="actors-view-grid"
            label="Grid"
          >
            <LayoutGrid aria-hidden="true" className="size-4" />
          </Segment>
          <Segment
            pressed={look.view === "table"}
            onPress={() => onLook({ ...look, view: "table" })}
            testId="actors-view-table"
            label="Table"
          >
            <Table2 aria-hidden="true" className="size-4" />
          </Segment>
        </div>
        <Button
          variant="outline"
          className="max-sm:min-h-11"
          onClick={() => onLook({ ...look, portraits: !look.portraits })}
          data-testid="actors-portraits"
        >
          {look.portraits ? (
            <ImageOff aria-hidden="true" />
          ) : (
            <Image aria-hidden="true" />
          )}
          {look.portraits ? "Hide portraits" : "Show portraits"}
        </Button>
        {isGm ? (
          <Button
            variant={selecting ? "secondary" : "outline"}
            className="max-sm:min-h-11"
            aria-pressed={selecting}
            onClick={() => onSelecting(!selecting)}
            data-testid="actors-select"
          >
            <ListChecks aria-hidden="true" />
            Select
          </Button>
        ) : null}
      </div>
    </div>
  );
}
