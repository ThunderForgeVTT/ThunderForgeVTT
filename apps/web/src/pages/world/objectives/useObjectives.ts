import { useCallback, useEffect, useRef, useState } from "react";
import {
  OBJECTIVES_CHANGED_EVENT_CODE,
  getWorldObjectives,
  type ObjectiveFilter,
} from "@/api/objectives";
import { subscribeToWorldEvents } from "@/engine/world/sync/subscriptionClient";
import type { ObjectiveRecord } from "@/types/objectives";

type WorldEventLike = { event_code?: number; eventCode?: number };

/** Whether `event` is spec 106's nudge (code 44). It carries nothing else. */
export function isObjectivesNudge(event: WorldEventLike): boolean {
  return (
    (event.event_code ?? event.eventCode) === OBJECTIVES_CHANGED_EVENT_CODE
  );
}

/**
 * Calls `onChanged` whenever the world's objectives change. The event says
 * only that something changed (research R4); the caller reads again, and
 * the server answers for this reader.
 */
export function useObjectivesChanged(
  worldId: string,
  onChanged: () => void,
): void {
  const latest = useRef(onChanged);
  useEffect(() => {
    latest.current = onChanged;
  }, [onChanged]);
  useEffect(() => {
    const iterator = subscribeToWorldEvents(worldId, {
      announcePause: false,
    })[Symbol.asyncIterator]();
    let cancelled = false;
    void (async () => {
      try {
        while (!cancelled) {
          const { value, done } = await iterator.next();
          if (done || cancelled) break;
          if (value && isObjectivesNudge(value as WorldEventLike)) {
            latest.current();
          }
        }
      } catch (error) {
        console.error("Objectives event sync error:", error);
      }
    })();
    return () => {
      cancelled = true;
      void iterator.return?.();
    };
  }, [worldId]);
}

/** The objectives this reader may see, kept current. */
export function useWorldObjectives(
  worldId: string,
  filter: ObjectiveFilter = {},
): {
  objectives: ObjectiveRecord[] | null;
  error: string | null;
  refetch: () => void;
} {
  const [objectives, setObjectives] = useState<ObjectiveRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { status, tag, search } = filter;
  const generation = useRef(0);

  const refetch = useCallback(() => {
    const mine = ++generation.current;
    getWorldObjectives(worldId, { status, tag, search })
      .then((rows) => {
        if (mine === generation.current) {
          setObjectives(rows);
          setError(null);
        }
      })
      .catch((err: unknown) => {
        if (mine === generation.current) {
          setError(err instanceof Error ? err.message : String(err));
        }
      });
  }, [worldId, status, tag, search]);

  useEffect(refetch, [refetch]);
  useObjectivesChanged(worldId, refetch);
  return { objectives, error, refetch };
}
