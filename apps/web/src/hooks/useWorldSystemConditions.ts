import { useCallback, useEffect, useState } from "react";

import {
  getWorldSystemConditions,
  type WorldSystemCondition,
} from "@/api/actorConditions";
import { shouldQueue } from "@/engine/world/sync/offlineQueue";

/**
 * Spec 126: the conditions the world's system declares, with their levels
 * and the parts of their rules left to the table. Empty until read, offline,
 * or when the system declares none.
 */
export function useWorldSystemConditions(worldId: string): {
  conditions: WorldSystemCondition[];
  refetch: () => void;
} {
  const [conditions, setConditions] = useState<WorldSystemCondition[]>([]);
  const [asked, setAsked] = useState(0);
  const refetch = useCallback(() => setAsked((n) => n + 1), []);
  useEffect(() => {
    let active = true;
    if (shouldQueue()) return;
    getWorldSystemConditions(worldId)
      .then((answer) => {
        if (active) setConditions(answer);
      })
      .catch(() => {
        if (active) setConditions([]);
      });
    return () => {
      active = false;
    };
  }, [worldId, asked]);
  return { conditions, refetch };
}
