import type { AffiliationKind } from "@/api/actorsGallery";
import { Button } from "@thunderforge/ui/button.tsx";
import { AFFILIATION, setButtonId } from "./affiliation";

/** Spec 132 US5: stays in reach at the bottom while actors are ticked. */
export function SelectionBar({
  count,
  shown,
  onAll,
  onSet,
  onDone,
}: {
  count: number;
  /** How many actors the list shows, all of which can be ticked at once. */
  shown: number;
  onAll: () => void;
  onSet: (kind: AffiliationKind) => void;
  onDone: () => void;
}) {
  return (
    <div
      role="group"
      aria-label="Selected actors"
      className="sticky bottom-3 z-20 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-popover p-3 text-popover-foreground shadow-lg"
      data-testid="actors-selection"
    >
      <p role="status" className="mr-auto text-sm tabular-nums">
        {count === 0 ? "Tick the actors to change" : `${count} selected`}
      </p>
      {count < shown ? (
        <Button
          variant="ghost"
          className="max-sm:min-h-11"
          onClick={onAll}
          data-testid="actors-select-all"
        >
          Select all {shown}
        </Button>
      ) : null}
      <Button
        variant="ghost"
        className="max-sm:min-h-11"
        onClick={onDone}
        data-testid="actors-select-done"
      >
        Done
      </Button>
      <div className="flex gap-2 max-sm:w-full">
        {(["HOME", "FACTION"] as const).map((kind) => (
          <Button
            key={kind}
            id={setButtonId(kind)}
            variant="outline"
            className="max-sm:min-h-11 max-sm:flex-1"
            disabled={count === 0}
            onClick={() => onSet(kind)}
            data-testid={setButtonId(kind)}
          >
            Set {AFFILIATION[kind].lower}
          </Button>
        ))}
      </div>
    </div>
  );
}
