import { ChevronDown, SlidersHorizontal, X } from "lucide-react";
import { Button } from "@thunderforge/ui/button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@thunderforge/ui/popover.tsx";
import {
  Sheet,
  SheetClose,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from "@thunderforge/ui/sheet.tsx";
import { usePhoneLayout } from "@/hooks/usePhoneLayout";
import { cn } from "@/lib/utils";
import type { ActorFilter } from "./actorsChoice";
import type { Facet } from "./actorsFilter";

interface ActorsFiltersProps {
  facets: readonly Facet[];
  onToggle: (key: ActorFilter, value: string) => void;
  /** How many actors the choice leaves, for the phone's closing button. */
  matching: number;
}

function FacetValues({
  facet,
  onToggle,
}: {
  facet: Facet;
  onToggle: ActorsFiltersProps["onToggle"];
}) {
  return (
    <ul className="grid">
      {facet.values.map((value) => (
        <li key={value.value}>
          <label className="flex cursor-pointer items-center gap-2.5 rounded-md px-2 py-1.5 text-sm hover:bg-muted max-sm:py-2.5">
            <Checkbox
              className="border-muted-foreground bg-background"
              checked={value.selected}
              onCheckedChange={() => onToggle(facet.key, value.value)}
              data-testid={`actors-filter-${facet.key}-value`}
            />
            <span className="min-w-0 flex-1 wrap-anywhere">{value.label}</span>
            <span className="text-muted-foreground tabular-nums">
              {value.count}
            </span>
          </label>
        </li>
      ))}
    </ul>
  );
}

const PILL =
  "h-auto rounded-full px-3.5 py-1.5 font-normal max-w-60 [&>span]:truncate";
const PILL_ACTIVE = "border-primary bg-primary/10 font-semibold";

function pillText(facet: Facet): string {
  const chosen = facet.values.filter((value) => value.selected);
  if (chosen.length === 0) return facet.label;
  if (chosen.length === 1) return `${facet.label}: ${chosen[0]!.label}`;
  return `${facet.label}: ${chosen.length}`;
}

/** One button per fact on a wide screen; one button for all on a phone. */
export function ActorsFilters({
  facets,
  onToggle,
  matching,
}: ActorsFiltersProps) {
  const phone = usePhoneLayout();
  if (facets.length === 0) return null;

  if (phone) {
    const active = facets.reduce(
      (sum, facet) =>
        sum + facet.values.filter((value) => value.selected).length,
      0,
    );
    return (
      <Sheet>
        <SheetTrigger asChild>
          <Button
            variant="outline"
            className={cn("min-h-11 justify-center", active && PILL_ACTIVE)}
            data-testid="actors-filters-open"
          >
            <SlidersHorizontal aria-hidden="true" />
            {active ? `Filters (${active})` : "Filters"}
          </Button>
        </SheetTrigger>
        <SheetContent
          side="bottom"
          className="max-h-[85dvh] gap-0 rounded-t-2xl"
          data-testid="actors-filters-sheet"
        >
          <SheetHeader>
            <SheetTitle>Filters</SheetTitle>
            <SheetDescription>
              Choose any that fit. The list changes as you choose.
            </SheetDescription>
          </SheetHeader>
          <div className="grid min-h-0 gap-5 overflow-y-auto px-4 pb-4">
            {facets.map((facet) => (
              <fieldset key={facet.key} className="grid gap-1">
                <legend className="mb-1 font-semibold">{facet.label}</legend>
                <FacetValues facet={facet} onToggle={onToggle} />
              </fieldset>
            ))}
          </div>
          <SheetFooter className="border-t border-border">
            <SheetClose asChild>
              <Button className="min-h-11">
                {matching === 1 ? "Show 1 actor" : `Show ${matching} actors`}
              </Button>
            </SheetClose>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    );
  }

  return (
    <div
      role="group"
      aria-label="Filters"
      className="flex flex-wrap gap-2"
      data-testid="actors-filters"
    >
      {facets.map((facet) => {
        const active = facet.values.some((value) => value.selected);
        return (
          <Popover key={facet.key}>
            <PopoverTrigger asChild>
              <Button
                variant="outline"
                className={cn(PILL, active && PILL_ACTIVE)}
                data-testid={`actors-filter-${facet.key}`}
              >
                <span>{pillText(facet)}</span>
                <ChevronDown aria-hidden="true" className="opacity-60" />
              </Button>
            </PopoverTrigger>
            <PopoverContent
              align="start"
              className="max-h-80 w-60 overflow-y-auto p-1.5"
              aria-label={facet.label}
            >
              <FacetValues facet={facet} onToggle={onToggle} />
            </PopoverContent>
          </Popover>
        );
      })}
    </div>
  );
}

/** What narrows the list now, each taken away with one press. */
export function ActiveFilters({
  facets,
  onToggle,
}: Omit<ActorsFiltersProps, "matching">) {
  return facets.flatMap((facet) =>
    facet.values
      .filter((value) => value.selected)
      .map((value) => (
        <Button
          key={`${facet.key}:${value.value}`}
          variant="secondary"
          size="sm"
          className="max-w-full rounded-full max-sm:min-h-9"
          aria-label={`Take away ${facet.label}: ${value.label}`}
          onClick={() => onToggle(facet.key, value.value)}
          data-testid="actors-active-filter"
        >
          <span className="truncate">{value.label}</span>
          <X aria-hidden="true" />
        </Button>
      )),
  );
}
