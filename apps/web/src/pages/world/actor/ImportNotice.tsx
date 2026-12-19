/**
 * Spec 120 FR-019: what an upload just did, said once on the character page
 * to the person who accepted it. It rides router state from the review, so
 * a reload or anyone else never sees it, and dismissing it clears it.
 */
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  summaryParts,
  type ImportSummaryCounts,
} from "@/pages/world/actor/import/importSummary";

export function readImportSummary(state: unknown): ImportSummaryCounts | null {
  if (!state || typeof state !== "object") return null;
  const imported = (state as { imported?: unknown }).imported;
  if (!imported || typeof imported !== "object") return null;
  const counts = imported as Partial<ImportSummaryCounts>;
  return typeof counts.changed === "number" &&
    typeof counts.added === "number" &&
    typeof counts.removed === "number" &&
    typeof counts.staged === "number" &&
    typeof counts.kept === "number"
    ? (counts as ImportSummaryCounts)
    : null;
}

export function ImportNotice({
  summary,
  onDismiss,
}: {
  summary: ImportSummaryCounts;
  onDismiss: () => void;
}) {
  const parts = summaryParts(summary);
  return (
    <div
      role="status"
      className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-primary/5 px-4 py-3"
      data-testid="actor-import-notice"
      data-changed={summary.changed}
      data-added={summary.added}
      data-removed={summary.removed}
      data-staged={summary.staged}
    >
      <p className="min-w-0 text-sm">
        <span className="font-medium">Sheet brought in.</span>{" "}
        {parts.length > 0 ? `${parts.join(", ")}.` : "Nothing changed."}
        {summary.staged > 0
          ? " The Game Master decides on what awaits them."
          : null}
      </p>
      <Button
        size="sm"
        variant="ghost"
        onClick={onDismiss}
        data-testid="actor-import-notice-dismiss"
      >
        Dismiss
      </Button>
    </div>
  );
}
