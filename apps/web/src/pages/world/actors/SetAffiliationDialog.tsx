import { useState } from "react";
import {
  setActorsAffiliation,
  type AffiliationKind,
  type GalleryActor,
} from "@/api/actorsGallery";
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
import { AffiliationField } from "./AffiliationField";
import { AFFILIATION, draftOf, setButtonId, valueOf } from "./affiliation";

/** What they all have now, or nothing when they differ. */
function sharedNow(actors: readonly GalleryActor[], kind: AffiliationKind) {
  const all = actors.map((a) => (kind === "HOME" ? a.homeTown : a.faction));
  const first = all[0] ?? null;
  const same = all.every(
    (one) =>
      one?.text === first?.text && one?.loreEntryId === first?.loreEntryId,
  );
  return { now: same ? first : null, had: all.filter(Boolean).length };
}

const howMany = (count: number) =>
  count === 1 ? "1 actor" : `${count} actors`;

/** Spec 132 US5: one home town or faction for every ticked actor, or none. */
export function SetAffiliationDialog({
  worldId,
  kind,
  actors,
  onClose,
  onSet,
}: {
  worldId: string;
  kind: AffiliationKind;
  actors: readonly GalleryActor[];
  onClose: () => void;
  onSet: (said: string) => void;
}) {
  // Fixed when it opens: a refresh behind the dialog doesn't change whom it
  // is about, or what was typed.
  const [chosen] = useState(actors);
  const [{ now, had }] = useState(() => sharedNow(actors, kind));
  const [draft, setDraft] = useState(() => draftOf(now));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { label, lower } = AFFILIATION[kind];
  const value = valueOf(draft);
  const who =
    chosen.length === 1 ? chosen[0].label : `these ${chosen.length} actors`;
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await setActorsAffiliation(
        chosen.map((actor) => actor.actorId),
        kind,
        value,
      );
      onSet(
        value
          ? `${label} set to ${draft.text.trim()} for ${howMany(chosen.length)}.`
          : `${label} removed from ${howMany(chosen.length)}.`,
      );
      onClose();
    } catch (err) {
      setError(
        err instanceof Error && err.message
          ? err.message
          : `The ${lower} couldn't be saved. Try again.`,
      );
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent
        className="sm:max-w-md"
        data-testid="set-affiliation-dialog"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          document.getElementById(setButtonId(kind))?.focus();
        }}
        onEscapeKeyDown={(event) => {
          // The first Escape closes the field's list, the next the dialog.
          const { activeElement } = document;
          if (activeElement?.getAttribute("aria-expanded") === "true") {
            event.preventDefault();
          }
        }}
      >
        <form
          className="grid gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            // Enter on an empty field removes nothing: that has its own button.
            if (value) void save();
          }}
        >
          <DialogHeader>
            <DialogTitle className="wrap-anywhere">
              Set the {lower} of {who}
            </DialogTitle>
            <DialogDescription>
              {had > 0
                ? `Replaces the ${lower} of ${howMany(had)}. Empty the field to remove it.`
                : chosen.length === 1
                  ? `It has no ${lower} yet.`
                  : `None of them has a ${lower} yet.`}
            </DialogDescription>
          </DialogHeader>
          <AffiliationField
            worldId={worldId}
            kind={kind}
            draft={draft}
            onDraft={setDraft}
            disabled={busy}
          />
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <DialogClose asChild>
              <Button type="button" variant="outline" disabled={busy}>
                Cancel
              </Button>
            </DialogClose>
            {!value && had > 0 ? (
              <Button
                type="button"
                variant="destructive"
                disabled={busy}
                onClick={() => void save()}
                data-testid="set-affiliation-remove"
              >
                {busy ? "Removing…" : `Remove ${lower}`}
              </Button>
            ) : (
              <Button
                type="submit"
                disabled={busy || !value}
                data-testid="set-affiliation-confirm"
              >
                {busy ? "Saving…" : `Set ${lower}`}
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
