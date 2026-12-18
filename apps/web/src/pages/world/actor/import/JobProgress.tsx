/**
 * Spec 118: where a D&D Beyond import job is, as the server says. The steps
 * are the server's states; this never guesses one.
 */
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import type { DndBeyondImportJob, DndBeyondImportState } from "@/api/dndBeyond";

export const STATE_TEXT: Record<DndBeyondImportState, string> = {
  QUEUED: "Waiting for its turn…",
  DOWNLOADING: "Downloading the sheet from D&D Beyond…",
  PARSING: "Reading the sheet…",
  READY_FOR_REVIEW: "Ready for you to review.",
  IMPORTING: "Writing the character…",
  DONE: "Done.",
  FAILED: "It did not work.",
  CANCELLED: "Cancelled.",
  EXPIRED: "The review was left too long and expired. Start again.",
};

/** Before the review; at the review, Decline cancels. */
const CANCELLABLE: DndBeyondImportState[] = [
  "QUEUED",
  "DOWNLOADING",
  "PARSING",
];

export function JobProgress({
  job,
  onCancel,
}: {
  job: DndBeyondImportJob;
  onCancel: () => void;
}) {
  return (
    <Card
      className="grid gap-2 p-4"
      data-testid="dndbeyond-job"
      data-state={job.state}
    >
      <h2 className="font-semibold">From D&amp;D Beyond</h2>
      <p className="text-sm [overflow-wrap:anywhere]">{job.link}</p>
      <p role="status" className="text-sm" data-testid="dndbeyond-job-state">
        {STATE_TEXT[job.state]}
      </p>
      {job.state === "FAILED" && job.reasonMessage ? (
        <p
          role="alert"
          className="text-sm text-destructive"
          data-testid="dndbeyond-job-reason"
          data-code={job.reasonCode ?? undefined}
        >
          {job.reasonMessage}
        </p>
      ) : null}
      {CANCELLABLE.includes(job.state) ? (
        <Button
          variant="ghost"
          className="min-h-11 justify-self-start"
          onClick={onCancel}
          data-testid="dndbeyond-job-cancel"
        >
          Cancel
        </Button>
      ) : null}
    </Card>
  );
}
