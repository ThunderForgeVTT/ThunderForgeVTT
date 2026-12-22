/**
 * Spec 125: the signed-in person's shares of their connections, and the
 * worlds they could share with.
 *
 * `myConnectionShares` is polled every 10 s while mounted, so a request
 * made through a share shows on its row without a reload. Requests carry
 * who asked, for what kind of picture, and how it stands; never a
 * description or a picture.
 */

import { useCallback, useEffect, useState } from "react";
import {
  fetchMyConnectionShares,
  fetchShareableWorlds,
  shareConnection,
  stopConnectionShare,
  updateConnectionShare,
  type ConnectionShare,
  type ConnectionShareRules,
  type ShareConnectionInput,
  type ShareableWorld,
} from "@/api/connectionSharing";

export const CONNECTION_SHARES_POLL_MS = 10_000;

export interface UseConnectionSharesResult {
  shares: ConnectionShare[] | null;
  error: string | null;
  refetch: () => Promise<void>;
  share: (input: ShareConnectionInput) => Promise<ConnectionShare>;
  /** Asked for on first use, by the share dialog. */
  loadWorlds: () => Promise<ShareableWorld[]>;
  /** Spec 125 US3/US4: change a share's rules, pause or resume it. */
  update: (
    shareId: string,
    change: { rules?: ConnectionShareRules; paused?: boolean },
  ) => Promise<ConnectionShare>;
  stop: (shareId: string) => Promise<void>;
}

export function useConnectionShares(
  enabled: boolean,
): UseConnectionSharesResult {
  const [shares, setShares] = useState<ConnectionShare[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    if (!enabled) return;
    try {
      setShares(await fetchMyConnectionShares());
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [enabled]);

  useEffect(() => {
    if (!enabled) return;
    let live = true;
    const load = () => {
      if (typeof document !== "undefined" && document.hidden) return;
      fetchMyConnectionShares()
        .then((s) => {
          if (!live) return;
          setShares(s);
          setError(null);
        })
        .catch(
          (e: unknown) =>
            live && setError(e instanceof Error ? e.message : String(e)),
        );
    };
    load();
    const timer = setInterval(load, CONNECTION_SHARES_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [enabled]);

  const share = useCallback(
    async (input: ShareConnectionInput) => {
      const made = await shareConnection(input);
      await refetch();
      return made;
    },
    [refetch],
  );

  const update = useCallback(
    async (
      shareId: string,
      change: { rules?: ConnectionShareRules; paused?: boolean },
    ) => {
      const changed = await updateConnectionShare(shareId, change);
      await refetch();
      return changed;
    },
    [refetch],
  );

  const stop = useCallback(
    async (shareId: string) => {
      await stopConnectionShare(shareId);
      await refetch();
    },
    [refetch],
  );

  return {
    shares,
    error,
    refetch,
    share,
    loadWorlds: fetchShareableWorlds,
    update,
    stop,
  };
}
