import { createContext, useContext, useEffect, useState } from "react";

import { getWorld } from "@/api/world";
import type { WorldPlayState } from "@/api/playPause";
import type { WorldMemberDoc } from "@/db/collections/worldMembersCollection";
import type { WorldRecord } from "@/types/world";
import { isRefusal } from "./world-chrome-store";

/**
 * What a world's pages draw around themselves, the same on every one of
 * them: the scene Play resumes in, and the look the world has chosen.
 *
 * Each world page mounts its own `WorldSectionShell`, so before this every
 * page change read both again from nothing: Play said "Play" until its query
 * answered, then "Resume in …", and a world's look fell back to the base
 * pack for a moment. Held above the routes instead, the last answer shows
 * at once and the page only refreshes it.
 *
 * Spec 101 widened it to what every world page reads again on arrival: the
 * world itself, its members, the cleared claim gate and the play state.
 */
export interface WorldChrome {
  /** The active scene's name; `null` when none is active or it is hidden. */
  resumeScene: string | null;
  /** The world; `null` when it is missing or refused to this person. */
  world: WorldRecord | null;
  /** The roster, sorted by role, replaced whole on every answer. */
  members: WorldMemberDoc[];
  /** The claim gate let this person in, earlier in this tab. */
  claimCleared: boolean;
  /** Whether play is paused; `null` when the read was refused. */
  playState: WorldPlayState | null;
}

export interface WorldChromeStore {
  chrome: Readonly<Record<string, Partial<WorldChrome>>>;
  remember: (worldId: string, patch: Partial<WorldChrome>) => void;
  /**
   * Reads `key` with `load`, joined with a read already out for it, and
   * remembers the answer unless the signed-in person changed meanwhile.
   */
  refresh: <K extends keyof WorldChrome>(
    worldId: string,
    key: K,
    load: (worldId: string) => Promise<WorldChrome[K]>,
  ) => Promise<WorldChrome[K]>;
}

export const WorldChromeContext = createContext<WorldChromeStore | null>(null);

/**
 * Counts arrivals on a page that stays mounted while its address changes
 * (`WorldSectionsPage`): a link, the nav, Back or Forward, but not the
 * address following the scroll. Every read here runs again on a new one, as
 * it would have when each section was a page of its own (spec 101: what was
 * known shows at once, and is refreshed behind the page). 0 everywhere else.
 */
export const WorldVisitContext = createContext(0);

/** The current visit, for a read that should run again on each one. */
export function useWorldVisit(): number {
  return useContext(WorldVisitContext);
}

/** The store itself, for a hook that needs more than one key's value. */
export function useWorldChromeStore(): WorldChromeStore {
  return useStore();
}

function useStore(): WorldChromeStore {
  const store = useContext(WorldChromeContext);
  if (!store) {
    throw new Error("World chrome needs a WorldChromeProvider above it.");
  }
  return store;
}

/** Records a value the page learned some other way, such as a live event. */
export function useRememberWorldChrome(): WorldChromeStore["remember"] {
  return useStore().remember;
}

/**
 * The last known `key` for `worldId` (`undefined` before the first answer),
 * refreshed from `load` each time a page asks. `load` should be stable: a
 * module-level function, not one made during render.
 */
export function useWorldChrome<K extends keyof WorldChrome>(
  worldId: string,
  key: K,
  load: (worldId: string) => Promise<WorldChrome[K]>,
): WorldChrome[K] | undefined {
  const { chrome, refresh } = useStore();
  const visit = useWorldVisit();
  useEffect(() => {
    // Answers are kept by world, so one for a world the page has left is
    // still right, just not shown here. What was known stays on a failed
    // read; a page never loses its chrome to one.
    refresh(worldId, key, load).catch(() => undefined);
  }, [worldId, key, load, refresh, visit]);
  return chrome[worldId]?.[key];
}

/** A refusal or a missing world is `null`; any other failure keeps the known one. */
function readWorld(worldId: string): Promise<WorldRecord | null> {
  return getWorld(worldId).catch((err: unknown) => {
    if (isRefusal(err)) return null;
    throw err;
  });
}

export interface KnownWorld {
  /** `null` before the first answer, and for a missing or refused world. */
  world: WorldRecord | null;
  /** False only before the first answer: the one time a page shows its loader. */
  known: boolean;
}

/**
 * The world as last known, shown at once and refreshed on every visit. A
 * first read that got no answer at all still ends the wait: the page shows
 * without its world, as it did before the store, rather than load forever.
 */
export function useKnownWorld(worldId: string): KnownWorld {
  const { chrome, refresh } = useStore();
  const [unanswered, setUnanswered] = useState<string | null>(null);
  const visit = useWorldVisit();
  useEffect(() => {
    let active = true;
    refresh(worldId, "world", readWorld).catch(() => {
      if (active) setUnanswered(worldId);
    });
    return () => {
      active = false;
    };
  }, [worldId, refresh, visit]);
  const world = chrome[worldId]?.world;
  return {
    world: world ?? null,
    known: world !== undefined || unanswered === worldId,
  };
}
