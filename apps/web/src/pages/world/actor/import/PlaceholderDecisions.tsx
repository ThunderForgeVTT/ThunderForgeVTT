/**
 * Spec 118 US2: what happens to a placeholder's own words. The name can be
 * kept, taken from the sheet (the default) or typed; a choice is sent as an
 * `identity.name` correction, so the review shows it. The description is not
 * on the sheet, so keeping or clearing it is asked here (a D&D Beyond job
 * only). A rollback restores both.
 */
import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Input } from "@thunderforge/ui/input.tsx";

export function PlaceholderDecisions({
  label,
  description,
  clear,
  disabled,
  offerClear,
  onName,
  onClear,
}: {
  label: string;
  description: string | null;
  clear: boolean;
  disabled: boolean;
  /** Whether clearing the description can be asked (a job's review). */
  offerClear: boolean;
  onName: (name: string) => void;
  onClear: (clear: boolean) => void;
}) {
  const [typed, setTyped] = useState("");
  const hasText = !!description && description.trim() !== "";
  return (
    <Card className="grid gap-3 p-4" data-testid="sheet-import-placeholder">
      <h2 className="font-semibold">The character's name and description</h2>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={disabled}
          onClick={() => onName(label)}
          data-testid="sheet-import-keep-name"
        >
          Keep “{label}”
        </Button>
        <Input
          aria-label="Another name"
          className="min-w-0 flex-1"
          maxLength={120}
          placeholder="Or type a name"
          value={typed}
          disabled={disabled}
          onChange={(e) => setTyped(e.target.value)}
          data-testid="sheet-import-type-name"
        />
        <Button
          size="sm"
          disabled={disabled || typed.trim() === ""}
          onClick={() => onName(typed.trim())}
          data-testid="sheet-import-use-name"
        >
          Use this name
        </Button>
      </div>
      {offerClear && hasText ? (
        <>
          <p className="line-clamp-3 text-sm text-muted-foreground [overflow-wrap:anywhere]">
            {description}
          </p>
          <label className="flex min-h-11 items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={clear}
              disabled={disabled}
              onChange={(e) => onClear(e.target.checked)}
              data-testid="sheet-import-clear-description"
            />
            Clear the description: the sheet replaces this placeholder
          </label>
        </>
      ) : null}
    </Card>
  );
}
