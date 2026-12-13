import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import {
  describeLogEntry,
  getObjectiveLog,
  type ObjectiveLogEntry,
  type ObjectiveLogFilter,
} from "@/api/objectiveLog";
import { useObjectivesChanged } from "./useObjectives";

/**
 * Spec 106 US5: the log, newest first, as the server lets this reader read
 * it. Shared by the log page, an objective's page and a character's page.
 */
export function ObjectiveLogList({
  worldId,
  filter,
  emptyText = "Nothing has happened yet.",
}: {
  worldId: string;
  filter?: Omit<ObjectiveLogFilter, "before">;
  emptyText?: string;
}) {
  const [entries, setEntries] = useState<ObjectiveLogEntry[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const objectiveId = filter?.objectiveId ?? null;
  const actorId = filter?.actorId ?? null;
  const after = filter?.after ?? null;
  const limit = filter?.limit;

  const load = useCallback(() => {
    getObjectiveLog(worldId, { objectiveId, actorId, after, limit })
      .then((page) => {
        setEntries(page.entries);
        setNext(page.nextBefore);
      })
      .catch((err: unknown) =>
        setError(err instanceof Error ? err.message : String(err)),
      );
  }, [worldId, objectiveId, actorId, after, limit]);
  useEffect(load, [load]);
  useObjectivesChanged(worldId, load);

  const more = () => {
    if (!next) return;
    getObjectiveLog(worldId, {
      objectiveId,
      actorId,
      after,
      limit,
      before: next,
    })
      .then((page) => {
        setEntries((rows) => [...(rows ?? []), ...page.entries]);
        setNext(page.nextBefore);
      })
      .catch((err: unknown) =>
        setError(err instanceof Error ? err.message : String(err)),
      );
  };

  if (error) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {error}
      </p>
    );
  }
  if (entries === null) return null;
  if (entries.length === 0) {
    return (
      <p
        className="text-sm text-muted-foreground italic"
        data-testid="objective-log-empty"
      >
        {emptyText}
      </p>
    );
  }
  return (
    <div className="grid gap-2">
      <ol className="grid gap-1 text-sm" data-testid="objective-log">
        {entries.map((e) => (
          <li
            key={e.id}
            className="flex flex-wrap gap-x-2"
            data-testid={`objective-log-${e.action.toLowerCase()}`}
          >
            <time
              dateTime={e.createdAt}
              className="text-muted-foreground tabular-nums"
            >
              {new Date(e.createdAt).toLocaleString()}
            </time>
            {e.objectiveId ? (
              <Link to={`/world/${worldId}/objectives/${e.objectiveId}`}>
                {describeLogEntry(e)}
              </Link>
            ) : (
              <span>{describeLogEntry(e)}</span>
            )}
          </li>
        ))}
      </ol>
      {next ? (
        <Button
          size="sm"
          variant="ghost"
          className="justify-self-start"
          onClick={more}
          data-testid="objective-log-more"
        >
          Older
        </Button>
      ) : null}
    </div>
  );
}
