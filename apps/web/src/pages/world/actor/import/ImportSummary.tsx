/**
 * Spec 120 FR-018: the review opens with what this upload does, counted, so
 * how a character evolves reads at a glance. The rows below hold the detail.
 */
import { summaryText, type ImportSummaryCounts } from "./importSummary";

export function ImportSummary({ summary }: { summary: ImportSummaryCounts }) {
  return (
    <p
      className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm"
      data-testid="sheet-import-summary"
      data-changed={summary.changed}
      data-added={summary.added}
      data-removed={summary.removed}
      data-staged={summary.staged}
      data-kept={summary.kept}
    >
      {summaryText(summary)}
    </p>
  );
}
