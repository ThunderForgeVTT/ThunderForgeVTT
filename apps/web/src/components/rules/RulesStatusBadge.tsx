import { useState } from "react";
import {
  clearRulesMark,
  setRulesMark,
  type RulesEntryKind,
  type RulesStatus,
} from "@/api/rules";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  missingKindText,
  STATUS_LABEL,
  statusSummary,
} from "./rulesStatusText";

export interface RulesStatusBadgeProps {
  status: RulesStatus;
  /** For a Game Master's "Needs a ruling" mark; absent for players. */
  mark?: {
    worldId: string;
    entryKind: RulesEntryKind;
    entryId: string;
    onChanged?: () => void;
  };
}

const TONE: Record<RulesStatus["status"], string> = {
  RUNS: "border-success/40 text-success",
  PARTLY: "border-warning/40 text-warning",
  RULING: "border-border text-muted-foreground",
};

/**
 * Spec 126 (R12, FR-031 to FR-033): how much of an entry the engine runs,
 * what it leaves to the table, and where the text came from. A Game Master
 * may mark it "needs a ruling", which only ever lowers it.
 */
export function RulesStatusBadge({ status, mark }: RulesStatusBadgeProps) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggleMark = async () => {
    if (!mark) return;
    setBusy(true);
    setError(null);
    try {
      if (status.markedByGm) {
        await clearRulesMark(mark.worldId, mark.entryKind, mark.entryId);
      } else {
        await setRulesMark(mark.worldId, mark.entryKind, mark.entryId, null);
      }
      mark.onChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Changing the mark failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="grid gap-1 text-xs" data-testid="rules-status">
      <button
        type="button"
        className={`w-fit rounded-full border px-2 py-0.5 ${TONE[status.status]}`}
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        title={statusSummary(status)}
        data-testid="rules-status-badge"
        data-status={status.status}
      >
        {STATUS_LABEL[status.status]}
      </button>
      {open ? (
        <div
          className="grid gap-1 rounded border border-border p-2"
          data-testid="rules-status-panel"
        >
          <p>{statusSummary(status)}</p>
          {status.unexpressed.length > 0 ? (
            <ul className="list-disc pl-4">
              {status.unexpressed.map((part, i) => (
                <li key={i} data-testid="rules-unexpressed">
                  <span className="text-muted-foreground">
                    {missingKindText(part.missingKind)}:
                  </span>{" "}
                  {part.text}
                </li>
              ))}
            </ul>
          ) : null}
          {status.sourcePage != null ? (
            <p className="text-muted-foreground">Page {status.sourcePage}</p>
          ) : null}
          {mark ? (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void toggleMark()}
              data-testid="rules-mark-toggle"
            >
              {status.markedByGm ? "Clear “Needs a ruling”" : "Needs a ruling"}
            </Button>
          ) : null}
          {error ? <p role="alert">{error}</p> : null}
        </div>
      ) : null}
    </div>
  );
}
