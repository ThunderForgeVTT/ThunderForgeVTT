import { useEffect, useMemo, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import { answerFields, UNANSWERED, type DepictedAnswer } from "./depictedAs";
import { DepictedAsField } from "./DepictedAsField";
import { GeneratorChoice } from "./GeneratorChoice";
import {
  defaultGeneratorChoice,
  generatorUsable,
  notForThisPicture,
  offersGeneratorChoice,
  sharedGeneratorLine,
  sharerNameOf,
  unavailableReason,
} from "./generatorChoice";
import { LeaveOutOption } from "./LeaveOutOption";
import { leaveOutMode, negationIn } from "./promptGuidance";
import { ReferencePicker } from "./ReferencePicker";
import {
  cannotPaintReason,
  hiddenNotice,
  type ReferenceSubject,
} from "./referenceChoice";
import { paintedFromText } from "@thunderforge/ui/generated-image-mark-text.ts";
import type {
  GeneratedImageAsset,
  ImageGenerationTarget,
  ImageShape,
} from "@/api/imageGeneration";
import type { SuggestedReference } from "@/api/pictureReferences";
import {
  inMaking,
  type UseImageGenerationResult,
} from "@/hooks/useImageGeneration";

/**
 * Spec 112: describe a picture, watch it being made on your own local AI
 * suite, then use it or try again. Nothing on the slot changes until
 * "Use this".
 *
 * Spec 125: with more than one generator to choose from (one's own and
 * those shared with the world), the dialog offers the choice; a shared one
 * says, under the prompt, that the sharer's computer receives the
 * description (OD1).
 */
export interface GenerateImageDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  target: ImageGenerationTarget;
  /** What the slot is, in words: "portrait", "cover". */
  slotLabel: string;
  defaultShape: ImageShape;
  generation: UseImageGenerationResult;
  onAccepted: (asset: GeneratedImageAsset) => void;
  /** "Generate again from this": the description to start from. */
  initial?: { prompt: string; negativePrompt: string } | null;
  /** Spec 129: what the picture is best painted from, preselected; null
   * while that is still being asked. */
  suggested?: SuggestedReference[] | null;
  /** Spec 129: the place's views to choose between. */
  views?: SuggestedReference[];
  /** Spec 129: the characters and places that can be added. */
  subjects?: ReferenceSubject[];
  picturesOf?: (subject: ReferenceSubject) => Promise<SuggestedReference[]>;
  /** The description to start from, when nothing is being made again. */
  words?: string;
  /** Spec 129: set when the picture is a character's reference sheet. */
  sheet?: SheetDrawing;
}

/** What drawing a reference sheet starts from. */
export interface SheetDrawing {
  /** What the character is, in a few words. */
  subject: string;
  /** Spec 131: whether it is a woman, a man or something else. */
  answer: DepictedAnswer;
  /** The clothes and pose to start from. */
  words: string;
  /** Whether there is a portrait to start from. */
  hasPortrait: boolean;
}

const NO_REFERENCES: SuggestedReference[] = [];

const SHAPES: { value: ImageShape; label: string }[] = [
  { value: "SQUARE", label: "Square" },
  { value: "PORTRAIT", label: "Portrait" },
  { value: "LANDSCAPE", label: "Landscape" },
  { value: "WIDE", label: "Wide" },
];

const STAGES: Record<string, string> = {
  queued_locally: "Waiting on your generator",
  sampling: "Drawing",
  uploading: "Sending it back",
};

function useElapsed(since: string | null, running: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);
  return since ? Math.max(0, Math.round((now - Date.parse(since)) / 1000)) : 0;
}

export function GenerateImageDialog({
  open,
  onOpenChange,
  target,
  slotLabel,
  defaultShape,
  generation,
  onAccepted,
  initial,
  suggested = NO_REFERENCES,
  views = NO_REFERENCES,
  subjects,
  picturesOf,
  words,
  sheet,
}: GenerateImageDialogProps) {
  const {
    status,
    shareRules,
    rememberedChoice,
    rememberChoice,
    job,
    refusal,
    busy,
    start,
    cancel,
    accept,
    discard,
    reset,
  } = generation;
  const [prompt, setPrompt] = useState(
    initial?.prompt ?? sheet?.words ?? words ?? "",
  );
  const [negative, setNegative] = useState(initial?.negativePrompt ?? "");
  const [shape, setShape] = useState<ImageShape>(defaultShape);
  const [seed, setSeed] = useState("");
  // Carried-over "leave out" text is never hidden behind "More options".
  const [more, setMore] = useState(Boolean(initial?.negativePrompt));
  const [subject, setSubject] = useState(sheet?.subject ?? "");
  const [answer, setAnswer] = useState(sheet?.answer ?? UNANSWERED);
  const [fromPortrait, setFromPortrait] = useState(false);
  // Until the person changes them, the suggested ones stand.
  const [kept, setKept] = useState<SuggestedReference[] | null>(null);
  const references = kept ?? suggested ?? NO_REFERENCES;
  const mode = leaveOutMode(status?.negativePrompt);
  const negation = mode === "tips" ? negationIn(prompt) : null;
  const making = inMaking(job);
  // The job whose hidden references the person was asked about (FR-023).
  const [askedAbout, setAskedAbout] = useState<string | null>(null);
  const confirming = job !== null && askedAbout === job.id;
  const paintedFrom = paintedFromText(job?.generation.references);
  const useLabel =
    sheet || target.kind === "PLACE_VIEW" ? "Approve as reference" : "Use this";
  const elapsed = useElapsed(job?.createdAt ?? null, making);

  const choices = useMemo(() => status?.generators ?? [], [status]);
  const leftOut = (shareId: string | null) =>
    shareId !== null && notForThisPicture(shareRules[shareId], target);
  // Chosen here, in this dialog; until then the default stands.
  const [picked, setPicked] = useState<string | null | undefined>(undefined);
  const chosenId =
    picked !== undefined && choices.some((c) => c.shareId === picked)
      ? picked
      : defaultGeneratorChoice(choices, rememberedChoice, (c) =>
          generatorUsable(c, { notForThisPicture: leftOut(c.shareId) }),
        );
  const chosen = choices.find((c) => c.shareId === chosenId) ?? null;
  const sharerName = chosen ? sharerNameOf(chosen) : null;
  const sharedLine = sharedGeneratorLine(chosen, sharerName);
  // Owner, 2026-12-22: why the chosen generator cannot be used now.
  const unavailable = chosen
    ? unavailableReason(chosen, { notForThisPicture: leftOut(chosen.shareId) })
    : null;
  const approves =
    chosenId !== null &&
    shareRules[chosenId]?.runMode === "WAITS_FOR_APPROVAL" &&
    sharerName !== null;
  const choose = (shareId: string | null) => {
    setPicked(shareId);
    rememberChoice(shareId);
  };

  const paintsFrom = chosen ? chosen.references : (status?.references ?? null);
  const usesPictures = references.length > 0 || fromPortrait;
  // Never dropped quietly: the person takes them off first (FR-013).
  const cannotPaintFrom = cannotPaintReason(paintsFrom, usesPictures);

  const submit = () => {
    const parsed = seed.trim() === "" ? null : Number(seed);
    void start({
      target,
      prompt,
      // Spec 116: never sent to a model that ignores it.
      negativePrompt: mode === "tips" ? null : negative.trim() || null,
      shape,
      seed: parsed !== null && Number.isFinite(parsed) ? parsed : null,
      shareId: chosenId,
      ...(sheet
        ? { subject: subject.trim(), fromPortrait, ...answerFields(answer) }
        : {}),
      ...(references.length > 0
        ? { references: references.map(({ kind, id }) => ({ kind, id })) }
        : {}),
    });
  };

  const use = async () => {
    if (job?.hiddenReferences && !confirming) {
      setAskedAbout(job.id);
      return;
    }
    const asset = await accept(confirming);
    if (asset) {
      onAccepted(asset);
      reset();
      onOpenChange(false);
    }
  };

  const tryAgain = async () => {
    if (job?.state === "FINISHED") await discard();
    reset();
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent data-testid="generate-image-dialog">
        <DialogHeader>
          <DialogTitle>Generate a {slotLabel}</DialogTitle>
          <DialogDescription>
            {chosenId === null ? "Made on your own local AI suite. " : ""}
            Nothing changes until you choose {useLabel}.
          </DialogDescription>
        </DialogHeader>

        {job === null || job.state === "DISCARDED" ? (
          <div className="grid gap-3">
            {offersGeneratorChoice(choices) ? (
              <GeneratorChoice
                choices={choices}
                value={chosenId}
                onChange={choose}
                notForThisPicture={(c) => leftOut(c.shareId)}
                disabled={busy}
              />
            ) : null}
            {unavailable ? (
              <p
                role="status"
                className="text-sm text-muted-foreground"
                data-testid="generate-image-unavailable"
              >
                {unavailable}
              </p>
            ) : null}
            {sheet ? (
              <div className="grid gap-1">
                <Label htmlFor="generate-image-subject">
                  What the character is, in a few words
                </Label>
                <Input
                  id="generate-image-subject"
                  data-testid="generate-image-subject"
                  maxLength={120}
                  placeholder="a tall woman in dented silver plate"
                  aria-describedby="generate-image-subject-hint"
                  value={subject}
                  onChange={(e) => setSubject(e.target.value)}
                />
                <p
                  id="generate-image-subject-hint"
                  className="text-xs text-muted-foreground"
                >
                  The generator reads this instead of the name.
                </p>
              </div>
            ) : null}
            {sheet ? (
              <DepictedAsField
                value={answer}
                onChange={setAnswer}
                subject={subject}
                disabled={busy}
                testId="generate-image-depicted"
              />
            ) : null}
            <div className="grid gap-1">
              <Label htmlFor="generate-image-prompt">
                {sheet ? "Clothes and pose (optional)" : "Describe the picture"}
              </Label>
              <Textarea
                id="generate-image-prompt"
                data-testid="generate-image-prompt"
                maxLength={2000}
                aria-describedby={
                  sheet ? "generate-image-prompt-hint" : undefined
                }
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
              />
              {sheet ? (
                <p
                  id="generate-image-prompt-hint"
                  className="text-xs text-muted-foreground"
                >
                  What they wear and how they stand. Leave places and scenes for
                  later pictures: whatever is on the sheet comes back in them.
                </p>
              ) : null}
              {sharedLine ? (
                <p
                  className="text-xs text-muted-foreground"
                  data-testid="generate-image-shared-line"
                >
                  {sharedLine}
                </p>
              ) : null}
              {approves ? (
                <p
                  className="text-xs text-muted-foreground"
                  data-testid="generate-image-shared-approval"
                >
                  {sharerName} approves each request.
                </p>
              ) : null}
              {negation ? (
                <p
                  className="text-xs text-muted-foreground"
                  data-testid="generate-image-negation-hint"
                >
                  This model may draw what follows “{negation}”. Describe what
                  should be there instead.
                </p>
              ) : null}
            </div>
            {sheet?.hasPortrait ? (
              <label className="flex min-h-11 items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="size-4"
                  data-testid="generate-image-from-portrait"
                  checked={fromPortrait}
                  disabled={!fromPortrait && paintsFrom !== "SUPPORTED"}
                  onChange={(e) => setFromPortrait(e.target.checked)}
                />
                Start from the current portrait
              </label>
            ) : null}
            <ReferencePicker
              references={references}
              views={views}
              subjects={subjects}
              picturesOf={picturesOf}
              onChange={setKept}
              disabled={busy}
            />
            {cannotPaintFrom ? (
              <div className="grid gap-2" data-testid="generate-image-cannot">
                <p role="status" className="text-sm">
                  {cannotPaintFrom}
                </p>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  className="min-h-11 justify-self-start"
                  data-testid="generate-image-without-references"
                  onClick={() => {
                    setKept([]);
                    setFromPortrait(false);
                  }}
                >
                  Generate without references
                </Button>
              </div>
            ) : null}
            {usesPictures && chosen?.referencesNotice ? (
              <p
                className="text-sm"
                data-testid="generate-image-references-notice"
              >
                {chosen.referencesNotice}
              </p>
            ) : null}
            <div className="grid gap-1">
              <Label htmlFor="generate-image-shape">Shape</Label>
              <select
                id="generate-image-shape"
                data-testid="generate-image-shape"
                className="h-9 rounded-lg border border-input bg-transparent px-2 text-sm"
                value={shape}
                onChange={(e) => setShape(e.target.value as ImageShape)}
              >
                {SHAPES.map((s) => (
                  <option key={s.value} value={s.value}>
                    {s.label}
                  </option>
                ))}
              </select>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="justify-self-start"
              aria-expanded={more}
              onClick={() => setMore((m) => !m)}
            >
              {more ? "Fewer options" : "More options"}
            </Button>
            {more ? (
              <div className="grid gap-3">
                <LeaveOutOption
                  mode={mode}
                  value={negative}
                  onChange={setNegative}
                  modelLabel={status?.modelLabel ?? null}
                  tips={status?.promptTips ?? []}
                  carried={negative}
                />
                <div className="grid gap-1">
                  <Label htmlFor="generate-image-seed">Seed</Label>
                  <Input
                    id="generate-image-seed"
                    data-testid="generate-image-seed"
                    inputMode="numeric"
                    value={seed}
                    onChange={(e) => setSeed(e.target.value)}
                  />
                </div>
              </div>
            ) : null}
          </div>
        ) : null}

        {making && job ? (
          <p role="status" data-testid="generate-image-working">
            {job.sharedRequest?.approval === "AWAITING"
              ? `Waiting for ${job.sharedRequest.sharerName} to approve`
              : job.sharedRequest && !job.stage
                ? `Waiting on ${job.sharedRequest.sharerName}'s generator`
                : (STAGES[job.stage ?? ""] ?? "Waiting on your generator")}{" "}
            · {elapsed}s
          </p>
        ) : null}

        {job?.state === "FINISHED" && job.candidateUrl ? (
          <img
            src={job.candidateUrl}
            alt={`Generated ${slotLabel}`}
            data-testid="generate-image-candidate"
            className="max-h-80 justify-self-center rounded-md object-contain"
          />
        ) : null}

        {job?.state === "FINISHED" && paintedFrom ? (
          <p
            className="text-xs text-muted-foreground [overflow-wrap:anywhere]"
            data-testid="generate-image-painted-from"
          >
            Painted from: {paintedFrom}
          </p>
        ) : null}

        {job?.state === "FINISHED" && job.hiddenReferences ? (
          <p
            role={confirming ? "alert" : undefined}
            className="text-sm [overflow-wrap:anywhere]"
            data-testid="generate-image-hidden"
          >
            {hiddenNotice(job.generation.references)}
            {confirming ? " Use it anyway?" : ""}
          </p>
        ) : null}

        {job &&
        !making &&
        job.state !== "FINISHED" &&
        job.state !== "DISCARDED" ? (
          <p role="status" data-testid="generate-image-ended">
            {job.sharedRequest?.approval === "DECLINED"
              ? `${job.sharedRequest.sharerName} declined${
                  job.sharedRequest.declineReason
                    ? `: ${job.sharedRequest.declineReason}`
                    : "."
                }`
              : (job.reasonMessage ?? "This picture was not made.")}
          </p>
        ) : null}

        {job?.notice && job.state !== "DISCARDED" ? (
          <p
            role="status"
            className="text-sm text-muted-foreground"
            data-testid="generate-image-notice"
          >
            {job.notice}
          </p>
        ) : null}

        {refusal ? (
          <p
            role="alert"
            className="text-sm text-destructive"
            data-testid="generate-image-refusal"
            data-code={refusal.code ?? ""}
          >
            {refusal.message}
          </p>
        ) : null}

        <DialogFooter>
          {job === null || job.state === "DISCARDED" ? (
            <Button
              type="button"
              disabled={
                busy ||
                (sheet
                  ? subject.trim() === "" || answer.depictedAs === null
                  : prompt.trim() === "") ||
                suggested === null ||
                cannotPaintFrom !== null ||
                (chosen !== null &&
                  !generatorUsable(chosen, {
                    notForThisPicture: leftOut(chosen.shareId),
                  }))
              }
              onClick={submit}
              data-testid="generate-image-submit"
            >
              Generate
            </Button>
          ) : null}
          {making ? (
            <Button
              type="button"
              variant="secondary"
              onClick={() => void cancel()}
              data-testid="generate-image-cancel"
            >
              Cancel
            </Button>
          ) : null}
          {job?.state === "FINISHED" ? (
            <>
              <Button
                type="button"
                variant="secondary"
                onClick={() => void tryAgain()}
                data-testid="generate-image-discard"
              >
                Try again
              </Button>
              <Button
                type="button"
                disabled={busy}
                onClick={() => void use()}
                data-testid="generate-image-accept"
              >
                {confirming ? "Use it anyway" : useLabel}
              </Button>
            </>
          ) : null}
          {job && !making && job.state !== "FINISHED" ? (
            <Button
              type="button"
              variant="secondary"
              onClick={reset}
              data-testid="generate-image-again"
            >
              Try again
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
