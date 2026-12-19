/**
 * Spec 120 FR-026: the question asked before a sheet naming a different
 * character is written over this one. It marks a character's death at the
 * table, so it says plainly what happens and how to undo it, names both
 * characters, and starts on Cancel: replacing is never the default.
 */
import { AlertDialog } from "radix-ui";
import { Button } from "@thunderforge/ui/button/Button.tsx";

export function ReplaceCharacterDialog({
  oldName,
  newName,
  busy,
  onReplace,
  onCancel,
}: {
  oldName: string;
  newName: string;
  busy: boolean;
  onReplace: () => void;
  onCancel: () => void;
}) {
  return (
    <AlertDialog.Root
      open
      onOpenChange={(open) => {
        if (!open && !busy) onCancel();
      }}
    >
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-[9999] bg-black/50" />
        <AlertDialog.Content
          className="fixed top-1/2 left-1/2 z-[9999] grid max-h-[calc(100dvh-2rem)] w-[min(32rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 gap-4 overflow-y-auto rounded-xl bg-popover p-5 text-sm text-popover-foreground shadow-lg ring-1 ring-foreground/10 outline-none"
          data-testid="sheet-import-replace-dialog"
        >
          <AlertDialog.Title className="text-lg font-semibold">
            A different character
          </AlertDialog.Title>
          <AlertDialog.Description asChild>
            <div className="grid gap-3 [overflow-wrap:anywhere]">
              <p className="text-base">
                This sheet is for <strong>{newName}</strong>, not {oldName}.
                Replace {oldName} entirely?
              </p>
              <p className="text-muted-foreground">
                Every value on the sheet is overwritten. Play state starts
                fresh: hit points, spent uses, hit dice and spell slots. Spells,
                features and items from {oldName}&apos;s sheet that are not on
                this one are removed. The description is cleared.
              </p>
              <p className="text-muted-foreground">
                {oldName} is not lost: the Game Master can roll this back from
                the sheet history.
              </p>
              <p className="text-muted-foreground">
                The same character under a new name? Cancel, and choose the name
                in the review instead.
              </p>
            </div>
          </AlertDialog.Description>
          <div className="flex flex-wrap justify-end gap-2">
            <AlertDialog.Cancel asChild>
              <Button
                variant="secondary"
                disabled={busy}
                data-testid="sheet-import-replace-cancel"
              >
                Cancel
              </Button>
            </AlertDialog.Cancel>
            <Button
              variant="danger"
              disabled={busy}
              onClick={onReplace}
              data-testid="sheet-import-replace-confirm"
            >
              {busy ? "Replacing…" : `Replace ${oldName}`}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
