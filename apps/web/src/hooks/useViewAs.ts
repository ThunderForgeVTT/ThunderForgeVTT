import { useSyncExternalStore } from "react";
import { getViewAs, onViewAsChange, type ViewAs } from "@/api/viewAs";

/** The view-as for `worldId`, or null when the Game Master sees their own. */
export function useViewAs(worldId: string): ViewAs | null {
  const viewAs = useSyncExternalStore(onViewAsChange, getViewAs, () => null);
  return viewAs && viewAs.worldId === worldId ? viewAs : null;
}
