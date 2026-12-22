import { useId, useState } from "react";
import {
  applyActorCondition,
  clearActorCondition,
  type WorldSystemCondition,
} from "@/api/actorConditions";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import type { TokenCondition } from "@/types/token";

/**
 * A Game Master puts a character under the conditions its world's system
 * declares, or lifts them (spec 067 Story 4).
 *
 * The list is the system's, by its own labels: nothing here knows what any
 * condition is. Each box is one call, and the answer — every condition the
 * character is under afterwards — is what the boxes then show. The board is
 * not touched from here: the markers arrive the way any token change does.
 */
export function ConditionsDialog({
  name,
  actorId,
  declared,
  held: heldAtOpen,
  onClose,
  onBack,
}: {
  name: string;
  actorId: string;
  declared: WorldSystemCondition[];
  /** What the character was under when the menu opened. */
  held: TokenCondition[];
  onClose: () => void;
  onBack: () => void;
}) {
  const [heldNow, setHeldNow] = useState<TokenCondition[]>(heldAtOpen);
  const held = new Map(heldNow.map((condition) => [condition.id, condition]));
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const idPrefix = useId();

  const change = (
    conditionId: string,
    on: boolean,
    level: number | null = null,
  ) => {
    setBusy(conditionId);
    setError(null);
    (on
      ? applyActorCondition(actorId, conditionId, level)
      : clearActorCondition(actorId, conditionId)
    )
      .then(setHeldNow)
      .catch((err: unknown) => {
        setError(
          err instanceof Error ? err.message : "Changing the condition failed",
        );
      })
      .finally(() => setBusy(null));
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        data-testid="canvas-menu-conditions-dialog"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          onBack();
        }}
      >
        <DialogTitle>Conditions on {name}</DialogTitle>
        <DialogDescription>
          They stay with the character, on every token of theirs.
        </DialogDescription>
        <ul className="grid max-h-80 gap-2 overflow-y-auto">
          {declared.map((condition) => {
            const inputId = `${idPrefix}-${condition.id}`;
            const current = held.get(condition.id);
            // Spec 126 R4: held only because another condition implies it.
            const impliedBy = (current?.implied ?? [])
              .map((id) => declared.find((d) => d.id === id)?.label ?? id)
              .join(", ");
            const onlyImplied = impliedBy !== "";
            const level = current?.level ?? null;
            return (
              <li key={condition.id} className="flex items-start gap-2">
                <Checkbox
                  id={inputId}
                  checked={current !== undefined}
                  disabled={busy !== null}
                  onCheckedChange={(checked) =>
                    change(condition.id, checked === true)
                  }
                  data-testid={`canvas-menu-condition-${condition.id}`}
                />
                <div className="grid gap-0.5">
                  <Label htmlFor={inputId}>{condition.label}</Label>
                  {condition.description ? (
                    <p className="text-xs text-muted-foreground">
                      {condition.description}
                    </p>
                  ) : null}
                  {onlyImplied ? (
                    <p
                      className="text-xs text-muted-foreground"
                      data-testid={`canvas-menu-condition-implied-${condition.id}`}
                    >
                      From {impliedBy}
                    </p>
                  ) : null}
                  {condition.maxLevel && current ? (
                    <div
                      className="flex items-center gap-1 text-xs"
                      data-testid={`canvas-menu-condition-level-${condition.id}`}
                    >
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        aria-label={`Lower ${condition.label}`}
                        disabled={busy !== null || (level ?? 1) <= 1}
                        onClick={() =>
                          change(condition.id, true, (level ?? 1) - 1)
                        }
                      >
                        −
                      </Button>
                      <span
                        data-testid={`canvas-menu-condition-level-value-${condition.id}`}
                      >
                        Level {level ?? 1} of {condition.maxLevel}
                      </span>
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        aria-label={`Raise ${condition.label}`}
                        disabled={
                          busy !== null || (level ?? 1) >= condition.maxLevel
                        }
                        onClick={() =>
                          change(condition.id, true, (level ?? 1) + 1)
                        }
                      >
                        +
                      </Button>
                    </div>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
        {error ? (
          <p role="alert" className="text-xs text-destructive">
            {error}
          </p>
        ) : null}
        <div className="flex justify-end">
          <Button
            type="button"
            onClick={onClose}
            data-testid="canvas-menu-conditions-done"
          >
            Done
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
