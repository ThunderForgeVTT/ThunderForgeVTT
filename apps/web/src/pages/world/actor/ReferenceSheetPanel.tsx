import { useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import {
  answerFields,
  sameAnswer,
  type DepictedAnswer,
} from "@/components/images/depictedAs";
import { DepictedAsField } from "@/components/images/DepictedAsField";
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
  const { sheet, error, refetch, describe, upload, remove } =
    useActorReferenceSheet(actorId, portrait);
  // Null: what is saved, until the person writes something else.
  const [written, setWritten] = useState<string | null>(null);
  const [answered, setAnswered] = useState<DepictedAnswer | null>(null);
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
  const savedAnswer: DepictedAnswer = {
    depictedAs: sheet.depictedAs,
    depictedWords: sheet.depictedWords ?? "",
  };
  const answer = answered ?? savedAnswer;
  const picture = sheet.picture;
  const described = { subject: subject.trim(), ...answerFields(answer) };
  const unchanged = subject === saved && sameAnswer(answer, savedAnswer);
  const complete = described.subject !== "" && answer.depictedAs !== null;

  const run = async (change: () => Promise<void>, done: string) => {
    setBusy(true);
    setSaid(null);
    try {
      await change();
      setWritten(null);
      setAnswered(null);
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
        <Input
          id={`reference-sheet-subject-${actorId}`}
          data-testid="reference-sheet-subject"
          maxLength={120}
          placeholder="a tall woman in dented silver plate"
          value={subject}
          onChange={(e) => setWritten(e.target.value)}
        />
      </div>
      <DepictedAsField
        value={answer}
        onChange={setAnswered}
        subject={subject}
        disabled={busy}
        testId="reference-sheet-depicted"
      />
      {sheet.subject !== null ? (
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy || described.subject === "" || unchanged}
            data-testid="reference-sheet-subject-save"
            onClick={() => void run(() => describe(described), "Saved.")}
          >
            Save
          </Button>
          {picture && sheet.depictedAs === null ? (
            <p
              className="text-xs text-muted-foreground"
              data-testid="reference-sheet-unanswered"
            >
              Not answered yet, so pictures may guess.
            </p>
          ) : null}
        </div>
      ) : null}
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
            answer,
            words: sheet.suggestedWords,
            hasPortrait: sheet.hasPortrait,
          }}
          onAccepted={() => void run(refetch, "Reference sheet approved.")}
        />
        <input
          type="file"
          accept="image/*"
          className="text-xs"
          disabled={busy || !complete}
          aria-label={`${picture ? "Replace" : "Upload"} reference sheet${ofActor}`}
          data-testid="reference-sheet-input"
          onChange={(event) => {
            const file = event.target.files?.[0];
            event.target.value = "";
            if (file) {
              void run(() => upload(described, file), "Reference sheet saved.");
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
      {!complete ? (
        <p className="text-xs text-muted-foreground">
          Write what the character is and answer the question to upload a sheet.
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
