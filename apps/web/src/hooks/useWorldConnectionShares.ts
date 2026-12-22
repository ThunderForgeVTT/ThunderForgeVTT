/**
 * Spec 125: the generators shared with a world, as the signed-in member
 * sees them (state, and what they have left today, are theirs). A plain
 * fetch, asked again every 10 s while shown, with `refetch()`.
 */

import { useCallback, useEffect, useState } from "react";
import {
  fetchWorldConnectionShares,
  type WorldConnectionSharing,
} from "@/api/connectionSharing";

export const WORLD_SHARES_POLL_MS = 10_000;

export interface UseWorldConnectionSharesResult {
  sharing: WorldConnectionSharing | null;
  error: string | null;
  refetch: () => Promise<void>;
}

export function useWorldConnectionShares(
  worldId: string,
): UseWorldConnectionSharesResult {
  const [sharing, setSharing] = useState<WorldConnectionSharing | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setSharing(await fetchWorldConnectionShares(worldId));
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [worldId]);

  useEffect(() => {
    let live = true;
    const load = () => {
      if (typeof document !== "undefined" && document.hidden) return;
      fetchWorldConnectionShares(worldId)
        .then((s) => {
          if (!live) return;
          setSharing(s);
          setError(null);
        })
        .catch(
          (e: unknown) =>
            live && setError(e instanceof Error ? e.message : String(e)),
        );
    };
    load();
    const timer = setInterval(load, WORLD_SHARES_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [worldId]);

  return { sharing, error, refetch };
}
