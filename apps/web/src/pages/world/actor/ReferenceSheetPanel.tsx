import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { GenerateImageButton } from "@/components/images/GenerateImageButton";
import { useActorReferenceSheet } from "@/hooks/usePictureReferences";

/**
 * Spec 129 US1: a character's reference sheet, which later pictures of the
 * character are painted from. Rendered only for someone who may set the
 * character's art; nobody else is told that sheets exist (FR-020).
 */
export function ReferenceSheetPanel({
  worldId,
  actorId,
  ofActor,
  portrait,
}: {
  worldId: string;
  actorId: string;
  /** For the controls' accessible names: " for Aria". */
  ofActor: string;
  /** Changes when the portrait does. */
  portrait: string | null;
}) {
  const { sheet, error, refetch, saveSubject, upload, remove } =
    useActorReferenceSheet(actorId, portrait);
  // Null: what is saved, until the person writes something else.
  const [written, setWritten] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);

  if (error) {
    return (
      <div className="flex flex-wrap items-center gap-3">
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onClick={() => void refetch()}
        >
          Retry
        </Button>
      </div>
    );
  }
  if (!sheet) return null;

  const saved = sheet.subject ?? "";
  const subject = written ?? saved;
  const picture = sheet.picture;

  const run = async (change: () => Promise<void>, done: string) => {
    setBusy(true);
    setSaid(null);
    try {
      await change();
      setWritten(null);
      setSaid(done);
    } catch (e) {
      setSaid(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      className="grid gap-3 border-t border-border pt-4"
      aria-label={`Reference sheet${ofActor}`}
      data-testid="reference-sheet-panel"
    >
      <div className="grid gap-1">
        <h3 className="text-xs font-semibold tracking-wider uppercase">
          Reference sheet
        </h3>
        <p className="text-xs text-muted-foreground">
          Pictures of this character are painted from it, so the face stays the
          same. Players don&apos;t see it.
        </p>
      </div>
      {picture ? (
        <figure className="grid gap-1">
          <img
            src={picture.url}
            alt={`Reference sheet${ofActor}`}
            width={picture.width}
            height={picture.height}
            className="h-auto max-h-64 w-auto max-w-full justify-self-start rounded-md border border-border object-contain"
            data-testid="reference-sheet-picture"
          />
          <figcaption
            className="text-xs text-muted-foreground"
            data-testid="reference-sheet-version"
          >
            Version {picture.version}
          </figcaption>
        </figure>
      ) : (
        <p
          className="text-sm text-muted-foreground"
          data-testid="reference-sheet-none"
        >
          No reference sheet yet.
        </p>
      )}
      <div className="grid gap-1">
        <Label htmlFor={`reference-sheet-subject-${actorId}`}>
          What the character is, in a few words
        </Label>
        <div className="flex flex-wrap items-center gap-2">
          <Input
            id={`reference-sheet-subject-${actorId}`}
            className="min-w-0 flex-1"
            data-testid="reference-sheet-subject"
            maxLength={120}
            placeholder="a tall woman in dented silver plate"
            value={subject}
            onChange={(e) => setWritten(e.target.value)}
          />
          {sheet.subject !== null ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy || subject.trim() === "" || subject === saved}
              data-testid="reference-sheet-subject-save"
              onClick={() =>
                void run(() => saveSubject(subject.trim()), "Saved.")
              }
            >
              Save
            </Button>
          ) : null}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <GenerateImageButton
          worldId={worldId}
          target={{ kind: "ACTOR_SHEET", id: actorId, role: null }}
          slotLabel="reference sheet"
          defaultShape="LANDSCAPE"
          ofWhat={ofActor}
          label="Draw"
          sheet={{
            subject,
            words: sheet.suggestedWords,
            hasPortrait: sheet.hasPortrait,
          }}
          onAccepted={() => void run(refetch, "Reference sheet approved.")}
        />
        <input
          type="file"
          accept="image/*"
          className="text-xs"
          disabled={busy || subject.trim() === ""}
          aria-label={`${picture ? "Replace" : "Upload"} reference sheet${ofActor}`}
          data-testid="reference-sheet-input"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) {
              void run(
                () => upload(subject.trim(), file),
                "Reference sheet saved.",
              );
            }
          }}
        />
        {picture ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={busy}
            aria-label={`Remove reference sheet${ofActor}`}
            data-testid="reference-sheet-remove"
            onClick={() => void run(remove, "Reference sheet removed.")}
          >
            Remove
          </Button>
        ) : null}
      </div>
      {subject.trim() === "" ? (
        <p className="text-xs text-muted-foreground">
          Write what the character is to upload a sheet.
        </p>
      ) : null}
      {said ? (
        <p
          role="status"
          className="text-sm text-muted-foreground"
          data-testid="reference-sheet-status"
        >
          {said}
        </p>
      ) : null}
    </section>
  );
}
