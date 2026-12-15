import { useEffect, useRef, useState } from "react";

import {
  subscribeToWorldEvents,
  type WorldEventLike,
} from "@/engine/world/sync";
import { assistantWriteKind, type AssistantWriteKind } from "./assistantWrites";

/**
 * Spec 107 (US2 scenario 1): a number that goes up each time an assistant
 * writes one of `kinds` in this world, so a list can read again. The event
 * says only what was written; the read answers for this reader.
 */
export function useAssistantWrites(
  worldId: string,
  kinds: readonly AssistantWriteKind[],
): number {
  const [tick, setTick] = useState(0);
  const wanted = useRef(kinds);
  useEffect(() => {
    wanted.current = kinds;
  }, [kinds]);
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
          const kind = value
            ? assistantWriteKind(value as WorldEventLike)
            : null;
          if (kind && (wanted.current as readonly string[]).includes(kind)) {
            setTick((n) => n + 1);
          }
        }
      } catch (error) {
        console.error("Assistant write sync error:", error);
      }
    })();
    return () => {
      cancelled = true;
      void iterator.return?.();
    };
  }, [worldId]);
  return tick;
}
