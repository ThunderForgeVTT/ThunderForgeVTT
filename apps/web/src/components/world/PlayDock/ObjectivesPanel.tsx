import { Link } from "react-router-dom";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useWorldObjectives } from "@/pages/world/objectives/useObjectives";
import { objectiveProgress } from "@/types/objectives";

/**
 * Spec 106 US2 (FR-011, Q5 A): the play dock's Objectives panel. The
 * active objectives this reader may see, each with the steps they may see
 * and how far it has come, kept current by the nudge (event 44). Opening
 * one leaves the board for its page.
 */
export function ObjectivesPanel({
  worldId,
  isGm,
}: {
  worldId: string;
  isGm: boolean;
}) {
  const { objectives, error } = useWorldObjectives(worldId, {
    status: "ACTIVE",
  });
  if (error) {
    return (
      <p role="alert" className="p-3 text-sm text-destructive">
        The objectives could not be loaded: {error}
      </p>
    );
  }
  if (objectives === null) return <Loader label="Loading objectives" />;
  return (
    <div className="grid gap-3 p-3" data-testid="objectives-panel">
      {objectives.length === 0 ? (
        <p className="text-sm text-muted-foreground italic">
          {isGm
            ? "No active objectives. Write them on the world's Objectives page."
            : "Nothing has been shared with you yet."}
        </p>
      ) : (
        <ul className="grid gap-3">
          {objectives.map((objective) => {
            const { done, required } = objectiveProgress(objective);
            return (
              <li
                key={objective.id}
                className="grid gap-1"
                data-testid={`objectives-panel-${objective.id}`}
              >
                <div className="flex items-baseline justify-between gap-2">
                  <span className="font-semibold">{objective.title}</span>
                  {required > 0 ? (
                    <span className="text-xs text-muted-foreground">
                      {done} of {required}
                    </span>
                  ) : null}
                </div>
                {objective.secret ? (
                  <span className="text-xs text-muted-foreground">
                    Only you
                  </span>
                ) : null}
                <ul className="grid gap-0.5 text-sm">
                  {objective.tasks.map((task) => (
                    <li
                      key={task.id}
                      className={
                        task.status === "FAILED"
                          ? "text-muted-foreground line-through"
                          : task.status === "CLEARED"
                            ? "text-muted-foreground"
                            : undefined
                      }
                      data-testid={`objectives-panel-task-${task.id}`}
                    >
                      {task.status === "CLEARED"
                        ? "✓ "
                        : task.status === "FAILED"
                          ? "✗ "
                          : "○ "}
                      {task.title}
                      {task.optional ? " (optional)" : ""}
                      {task.secret ? " · only you" : ""}
                    </li>
                  ))}
                </ul>
                <Link
                  to={`/world/${worldId}/objectives/${objective.id}`}
                  className="justify-self-start text-xs underline underline-offset-4"
                >
                  Open
                </Link>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
