import { useState } from "react";
import { convertActor } from "@/api/actorsGallery";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";

/**
 * Spec 132 FR-009..011: says what changes for the players before it does.
 * A refusal, such as a player picking the character meanwhile, is read here
 * and the dialog stays.
 */
export function ConvertActorDialog({
  actor,
  onClose,
  onConverted,
  restoreFocus,
}: {
  actor: { actorId: string; label: string; isNpc: boolean };
  onClose: () => void;
  onConverted: (isNpc: boolean) => void;
  restoreFocus?: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const toNpc = !actor.isNpc;
  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      await convertActor(actor.actorId, toNpc);
      onConverted(toNpc);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "That didn't work.");
      setBusy(false);
    }
  };
  const name = actor.label;
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent
        className="sm:max-w-md"
        data-testid="convert-actor-dialog"
        onCloseAutoFocus={(event) => {
          if (!restoreFocus) return;
          event.preventDefault();
          restoreFocus();
        }}
      >
        <DialogHeader>
          <DialogTitle className="wrap-anywhere">
            {toNpc
              ? `Turn ${name} into an NPC?`
              : `Turn ${name} into a player character?`}
          </DialogTitle>
          <DialogDescription className="wrap-anywhere">
            {toNpc
              ? `Players will no longer see ${name}, and can't pick it. Anyone you gave access to by hand, and anyone whose token it is, still can. Its sheet, inventory, pictures and tokens stay.`
              : `Every player in this world will see ${name} and its sheet as far as sheets are shared, and any player without a character can pick it right away.`}
          </DialogDescription>
        </DialogHeader>
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="outline" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
          <Button
            disabled={busy}
            onClick={() => void confirm()}
            data-testid="convert-actor-confirm"
          >
            {busy
              ? "Turning…"
              : toNpc
                ? "Turn into an NPC"
                : "Turn into a player character"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
