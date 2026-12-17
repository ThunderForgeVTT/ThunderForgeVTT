import { useEffect, useState } from "react";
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
import type {
  GeneratedImageAsset,
  ImageGenerationTarget,
  ImageShape,
} from "@/api/imageGeneration";
import {
  inMaking,
  type UseImageGenerationResult,
} from "@/hooks/useImageGeneration";

/**
 * Spec 112: describe a picture, watch it being made on your own local AI
 * suite, then use it or try again. Nothing on the slot changes until
 * "Use this".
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
}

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
}: GenerateImageDialogProps) {
  const { job, refusal, busy, start, cancel, accept, discard, reset } =
    generation;
  const [prompt, setPrompt] = useState(initial?.prompt ?? "");
  const [negative, setNegative] = useState(initial?.negativePrompt ?? "");
  const [shape, setShape] = useState<ImageShape>(defaultShape);
  const [seed, setSeed] = useState("");
  const [more, setMore] = useState(false);
  const making = inMaking(job);
  const elapsed = useElapsed(job?.createdAt ?? null, making);

  const submit = () => {
    const parsed = seed.trim() === "" ? null : Number(seed);
    void start({
      target,
      prompt,
      negativePrompt: negative.trim() || null,
      shape,
      seed: parsed !== null && Number.isFinite(parsed) ? parsed : null,
    });
  };

  const use = async () => {
    const asset = await accept();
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
            Made on your own local AI suite. Nothing changes until you choose
            Use this.
          </DialogDescription>
        </DialogHeader>

        {job === null || job.state === "DISCARDED" ? (
          <div className="grid gap-3">
            <div className="grid gap-1">
              <Label htmlFor="generate-image-prompt">
                Describe the picture
              </Label>
              <Textarea
                id="generate-image-prompt"
                data-testid="generate-image-prompt"
                maxLength={2000}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
              />
            </div>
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
                <div className="grid gap-1">
                  <Label htmlFor="generate-image-negative">Leave out</Label>
                  <Textarea
                    id="generate-image-negative"
                    data-testid="generate-image-negative"
                    maxLength={1000}
                    value={negative}
                    onChange={(e) => setNegative(e.target.value)}
                  />
                </div>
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
            {STAGES[job.stage ?? ""] ?? "Waiting on your generator"} · {elapsed}
            s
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

        {job &&
        !making &&
        job.state !== "FINISHED" &&
        job.state !== "DISCARDED" ? (
          <p role="status" data-testid="generate-image-ended">
            {job.reasonMessage ?? "This picture was not made."}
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
              disabled={busy || prompt.trim() === ""}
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
                Use this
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
