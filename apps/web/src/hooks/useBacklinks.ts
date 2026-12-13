import { useCallback, useEffect, useState } from "react";
import { getBacklinks, type Backlink, type LinkKind } from "@/api/backlinks";

/**
 * Spec 105 US5: a thing's backlinks, read when it changes. A failure leaves
 * the list empty rather than breaking the page it sits on.
 */
export function useBacklinks(
  worldId: string,
  kind: LinkKind,
  id: string,
): { backlinks: Backlink[]; loading: boolean; refetch: () => void } {
  const [state, setState] = useState<{
    key: string;
    backlinks: Backlink[];
  } | null>(null);
  const [round, setRound] = useState(0);
  const key = `${worldId}:${kind}:${id}:${round}`;

  useEffect(() => {
    let live = true;
    getBacklinks(worldId, kind, id)
      .catch(() => [] as Backlink[])
      .then((backlinks) => {
        if (live) setState({ key, backlinks });
      });
    return () => {
      live = false;
    };
  }, [worldId, kind, id, key]);

  const refetch = useCallback(() => setRound((r) => r + 1), []);
  return {
    backlinks: state?.backlinks ?? [],
    loading: state?.key !== key,
    refetch,
  };
}
