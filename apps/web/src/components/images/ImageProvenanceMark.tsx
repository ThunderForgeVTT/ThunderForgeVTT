import { useState } from "react";
import { Button } from "@thunderforge/ui/button.tsx";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@thunderforge/ui/dialog.tsx";
import { GeneratedImageMark } from "@thunderforge/ui/generated-image-mark.tsx";
import { Label } from "@thunderforge/ui/label.tsx";
import { Textarea } from "@thunderforge/ui/textarea.tsx";
import {
  reportGeneratedPicture,
  type ImageProvenance,
} from "@/api/imageProvenance";

/**
 * Spec 112 FR-020: the generated mark for one image, when it was generated;
 * nothing for an upload. The record opens for whoever may edit the image's
 * target, with "Generate again from this". Spec 124 US5: whoever sees it
 * can report it to the administrators.
 */
export function ImageProvenanceMark({
  mark,
  onGenerateAgain,
  testId,
}: {
  mark: ImageProvenance | undefined;
  onGenerateAgain?: (again: { prompt: string; negativePrompt: string }) => void;
  testId: string;
}) {
  if (!mark?.generated) return null;
  return (
    <span className="inline-flex max-w-full min-w-0 items-center gap-1">
      <GeneratedImageMark
        generation={mark.generation}
        onGenerateAgain={
          onGenerateAgain && mark.generation
            ? (record) =>
                onGenerateAgain({
                  prompt: record.prompt,
                  negativePrompt: record.negativePrompt,
                })
            : undefined
        }
        data-testid={testId}
      />
      {mark.generatedPictureId ? (
        <ReportPicture
          pictureId={mark.generatedPictureId}
          testId={`${testId}-report`}
        />
      ) : null}
    </span>
  );
}

type Sending =
  | { state: "idle" }
  | { state: "sending" }
  | { state: "sent" }
  | { state: "failed"; message: string };

/** "Report": a reason, then the administrators are told. */
function ReportPicture({
  pictureId,
  testId,
}: {
  pictureId: string;
  testId: string;
}) {
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [sending, setSending] = useState<Sending>({ state: "idle" });
  const id = `${testId}-reason`;

  const send = async () => {
    setSending({ state: "sending" });
    try {
      await reportGeneratedPicture(pictureId, reason.trim());
      setSending({ state: "sent" });
    } catch (e) {
      setSending({
        state: "failed",
        message: e instanceof Error ? e.message : String(e),
      });
    }
  };

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="ghost"
        className="h-6 px-2 text-xs"
        onClick={() => {
          setOpen(true);
          setSending({ state: "idle" });
        }}
        data-testid={testId}
      >
        Report
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent data-testid={`${testId}-dialog`}>
          <DialogHeader>
            <DialogTitle>Report this picture</DialogTitle>
            <DialogDescription>
              The instance&apos;s administrators look at it. To handle the
              report they may read how the picture was asked for, and the person
              who asked is told when they do.
            </DialogDescription>
          </DialogHeader>
          {sending.state === "sent" ? (
            <p className="text-sm" role="status" data-testid={`${testId}-sent`}>
              Reported. Thank you.
            </p>
          ) : (
            <div className="grid gap-2">
              <Label htmlFor={id}>Why are you reporting it?</Label>
              <Textarea
                id={id}
                value={reason}
                maxLength={1000}
                onChange={(e) => setReason(e.target.value)}
                data-testid={`${testId}-reason`}
              />
              {sending.state === "failed" ? (
                <p className="text-sm text-destructive" role="alert">
                  {sending.message}
                </p>
              ) : null}
            </div>
          )}
          <DialogFooter>
            {sending.state === "sent" ? (
              <Button type="button" onClick={() => setOpen(false)}>
                Close
              </Button>
            ) : (
              <Button
                type="button"
                disabled={!reason.trim() || sending.state === "sending"}
                onClick={() => void send()}
                data-testid={`${testId}-submit`}
              >
                Report
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
