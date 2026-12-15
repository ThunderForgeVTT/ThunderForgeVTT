import { useState } from "react";
import { deleteObjectiveTask, settleObjectiveTask } from "@/api/objectives";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Checkbox } from "@thunderforge/ui/checkbox.tsx";
import { RevealControl } from "@/pages/world/reveals/RevealControl";
import type {
  ObjectiveTaskRecord,
  ObjectiveTaskStatus,
} from "@/types/objectives";
import { AiAssistedTag } from "@thunderforge/ui/ai-assisted-tag.tsx";

const MARK: Record<ObjectiveTaskStatus, string> = {
  OPEN: "○",
  CLEARED: "✓",
  FAILED: "✗",
};

/**
 * One step of an objective. The Game Master clears, fails or reopens it;
 * for a hidden step, they choose whether players then see it: shown when
 * cleared and kept hidden when failed, unless they say otherwise (FR-016).
 */
export function ObjectiveTaskRow({
  worldId,
  task,
  isGm,
  busy,
  run,
}: {
  worldId: string;
  task: ObjectiveTaskRecord;
  isGm: boolean;
  busy: boolean;
  run: (work: () => Promise<unknown>) => Promise<void>;
}) {
  const shown = task.shownTo.length > 0;
  // Only asked for a hidden step nobody has been shown yet.
  const asks = task.hidden && !shown;
  const [showOnClear, setShowOnClear] = useState(true);
  const [showOnFail, setShowOnFail] = useState(false);
  const [revealing, setRevealing] = useState(false);

  const settle = (status: ObjectiveTaskStatus, show?: boolean) =>
    void run(() =>
      settleObjectiveTask(task.id, status, asks ? show : undefined),
    );

  return (
    <li
      className="grid gap-2 rounded-lg border border-border p-3"
      data-testid={`objective-task-${task.id}`}
      data-status={task.status}
    >
      <div className="flex flex-wrap items-baseline gap-2">
        <span aria-hidden className="w-4 text-center">
          {MARK[task.status]}
        </span>
        <span
          className={task.status === "FAILED" ? "line-through" : undefined}
          data-testid="objective-task-title"
        >
          {task.title}
        </span>
        {task.aiAssisted ? (
          <AiAssistedTag
            tag={task.aiAssisted}
            data-testid="objective-task-ai-assisted"
          />
        ) : null}
        <span className="text-xs text-muted-foreground">
          {[
            task.status === "CLEARED" && "Done",
            task.status === "FAILED" && "Failed",
            task.optional && "Optional",
            task.hidden && !shown && "Hidden",
            task.secret && "Only you",
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
      {isGm ? (
        <div className="flex flex-wrap items-center gap-2">
          {task.status === "OPEN" ? (
            <>
              <Button
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={() => settle("CLEARED", showOnClear)}
                data-testid="objective-task-clear"
              >
                Clear
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => settle("FAILED", showOnFail)}
                data-testid="objective-task-fail"
              >
                Fail
              </Button>
              {asks ? (
                <span className="flex flex-wrap gap-3 text-xs">
                  <label className="flex items-center gap-1">
                    <Checkbox
                      checked={showOnClear}
                      onCheckedChange={(c) => setShowOnClear(c === true)}
                      data-testid="objective-task-show-on-clear"
                    />
                    Show players when cleared
                  </label>
                  <label className="flex items-center gap-1">
                    <Checkbox
                      checked={showOnFail}
                      onCheckedChange={(c) => setShowOnFail(c === true)}
                      data-testid="objective-task-show-on-fail"
                    />
                    Show players when failed
                  </label>
                </span>
              ) : null}
            </>
          ) : (
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => settle("OPEN")}
              data-testid="objective-task-reopen"
            >
              Reopen
            </Button>
          )}
          {task.hidden ? (
            <Button
              size="sm"
              variant="ghost"
              aria-expanded={revealing}
              onClick={() => setRevealing((open) => !open)}
              data-testid="objective-task-reveal-toggle"
            >
              Who sees it
            </Button>
          ) : null}
          <Button
            size="sm"
            variant="ghost"
            icon="trash"
            disabled={busy}
            aria-label={`Delete ${task.title}`}
            onClick={() => void run(() => deleteObjectiveTask(task.id))}
            data-testid="objective-task-delete"
          >
            Delete
          </Button>
        </div>
      ) : null}
      {isGm && revealing ? (
        <RevealControl
          worldId={worldId}
          target="OBJECTIVE_TASK"
          targetId={task.id}
          note="A hidden step reaches only those shown it, and only if they see its objective."
        />
      ) : null}
    </li>
  );
}
