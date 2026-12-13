import { useCallback, useEffect, useState } from "react";
import { getMyCharacters } from "@/api/worldViews";
import type { WorldActorRecord } from "@/types/actor";

const key = (worldId: string) => `tf:world-focus:${worldId}`;
/** Tells every section on the page that the focus moved. */
const FOCUS_EVENT = "tf:world-focus";

function readFocus(worldId: string): string | null {
  try {
    return localStorage.getItem(key(worldId));
  } catch {
    return null;
  }
}

/**
 * Spec 105 (FR-016): which of the player's characters their home is about.
 *
 * The one they chose last in this browser, else the claimed one (the
 * server lists it first). Kept per world in `localStorage`, so a player
 * with two characters finds the same one when they come back.
 */
export function usePlayerFocus(worldId: string, enabled = true) {
  const [characters, setCharacters] = useState<WorldActorRecord[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(() => readFocus(worldId));

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    getMyCharacters(worldId)
      .then((rows) => active && setCharacters(rows))
      .catch(() => active && setCharacters([]));
    return () => {
      active = false;
    };
  }, [worldId, enabled]);

  useEffect(() => {
    const onFocus = (event: Event) => {
      const detail = (
        event as CustomEvent<{ worldId: string; actorId: string }>
      ).detail;
      if (detail.worldId === worldId) setChosen(detail.actorId);
    };
    window.addEventListener(FOCUS_EVENT, onFocus);
    return () => window.removeEventListener(FOCUS_EVENT, onFocus);
  }, [worldId]);

  const choose = useCallback(
    (actorId: string) => {
      try {
        localStorage.setItem(key(worldId), actorId);
      } catch {
        // A browser that refuses storage still switches for this visit.
      }
      window.dispatchEvent(
        new CustomEvent(FOCUS_EVENT, { detail: { worldId, actorId } }),
      );
    },
    [worldId],
  );

  const focus =
    characters?.find((actor) => actor.id === chosen) ?? characters?.[0] ?? null;

  return { characters, focus, choose, loading: enabled && characters === null };
}
