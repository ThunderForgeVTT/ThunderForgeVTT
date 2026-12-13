import { Link } from "react-router-dom";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { objectiveProgress } from "@/types/objectives";
import { useWorldObjectives } from "./useObjectives";

/**
 * Spec 106: the world home's section of objectives. The active ones the
 * reader may see, with how far each has come, and the way to the full page.
 */
export function ObjectivesSection({
  worldId,
  isGm,
}: {
  worldId: string;
  isGm: boolean;
}) {
  const { objectives, error } = useWorldObjectives(worldId, {
    status: "ACTIVE",
  });
  return (
    <div className="grid gap-3" data-testid="objectives-section">
      {error ? (
        <p className="text-sm text-destructive" role="alert">
          The objectives could not be loaded: {error}
        </p>
      ) : objectives === null ? (
        <Loader label="Loading objectives" />
      ) : objectives.length === 0 ? (
        <p className="text-sm text-muted-foreground italic">
          {isGm
            ? "No active objectives."
            : "Nothing has been shared with you yet."}
        </p>
      ) : (
        <ul className="grid gap-1" data-testid="objectives-section-list">
          {objectives.map((objective) => {
            const { done, required } = objectiveProgress(objective);
            return (
              <li key={objective.id} className="flex items-baseline gap-2">
                <Link
                  to={`/world/${worldId}/objectives/${objective.id}`}
                  className="hover:underline"
                >
                  {objective.title}
                </Link>
                {required > 0 ? (
                  <span className="text-xs text-muted-foreground">
                    {done} of {required}
                  </span>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
      <Link
        to={`/world/${worldId}/objectives`}
        className="justify-self-start text-sm underline underline-offset-4"
        data-testid="objectives-section-all"
      >
        All objectives
      </Link>
    </div>
  );
}
