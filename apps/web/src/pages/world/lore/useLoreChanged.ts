import { useEffect, useRef } from "react";
import { subscribeToWorldEvents } from "@/engine/world/sync/subscriptionClient";

/** Spec 113 (research R1): `EVENT_CODE_LORE_CHANGED` on the server. */
export const LORE_CHANGED_EVENT_CODE = 46;

/** One refetch per burst: a batch of accepted links is one reload. */
export const LORE_CHANGED_DEBOUNCE_MS = 250;

type WorldEventLike = {
  event_code?: number;
  eventCode?: number;
  token_event?: unknown;
  tokenEvent?: unknown;
};

/** What a lore event says, and nothing more: ids and a scope. */
export type LoreNudge =
  | { scope: "entry"; loreEntryId: string }
  | { scope: "relationship"; loreEntryIds: string[] }
  | { scope: "world" };

/** Which nudges a page cares about. */
export type LoreNudgeMatch =
  | "any"
  | { entryId: string; relationships?: boolean };

/** The nudge an event carries, or null for any other event. */
export function loreNudgeOf(event: WorldEventLike): LoreNudge | null {
  if ((event.event_code ?? event.eventCode) !== LORE_CHANGED_EVENT_CODE) {
    return null;
  }
  let payload = event.token_event ?? event.tokenEvent;
  if (typeof payload === "string") {
    try {
      payload = JSON.parse(payload) as unknown;
    } catch {
      return null;
    }
  }
  if (!payload || typeof payload !== "object") return null;
  const p = payload as Record<string, unknown>;
  switch (p.scope) {
    case "entry":
      return typeof p.loreEntryId === "string"
        ? { scope: "entry", loreEntryId: p.loreEntryId }
        : null;
    case "relationship":
      return Array.isArray(p.loreEntryIds)
        ? {
            scope: "relationship",
            loreEntryIds: p.loreEntryIds.filter(
              (id): id is string => typeof id === "string",
            ),
          }
        : null;
    case "world":
      return { scope: "world" };
    default:
      return null;
  }
}

/** Whether `nudge` is one `match` asks for. */
export function nudgeMatches(nudge: LoreNudge, match: LoreNudgeMatch): boolean {
  if (match === "any") return true;
  switch (nudge.scope) {
    case "entry":
      return nudge.loreEntryId === match.entryId;
    case "relationship":
      return (
        match.relationships === true &&
        nudge.loreEntryIds.includes(match.entryId)
      );
    case "world":
      return match.relationships === true;
  }
}

/**
 * Calls `onChanged` when the world's lore changes in a way `match` cares
 * about. The event says only that something changed; the caller reads again,
 * and the server answers for this reader.
 */
export function useLoreChanged(
  worldId: string | undefined,
  match: LoreNudgeMatch,
  onChanged: () => void,
): void {
  const latest = useRef(onChanged);
  const matchRef = useRef(match);
  useEffect(() => {
    latest.current = onChanged;
    matchRef.current = match;
  });
  useEffect(() => {
    if (!worldId) return;
    const iterator = subscribeToWorldEvents(worldId, {
      announcePause: false,
    })[Symbol.asyncIterator]();
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    void (async () => {
      try {
        while (!cancelled) {
          const { value, done } = await iterator.next();
          if (done || cancelled) break;
          const nudge = value ? loreNudgeOf(value as WorldEventLike) : null;
          if (!nudge || !nudgeMatches(nudge, matchRef.current)) continue;
          if (timer) clearTimeout(timer);
          timer = setTimeout(() => {
            timer = null;
            if (!cancelled) latest.current();
          }, LORE_CHANGED_DEBOUNCE_MS);
        }
      } catch (error) {
        console.error("Lore event sync error:", error);
      }
    })();
    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
      void iterator.return?.();
    };
  }, [worldId]);
}
