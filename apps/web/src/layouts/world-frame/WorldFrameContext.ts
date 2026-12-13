import { createContext, useContext, useEffect } from "react";
import type { SectionStreamHandle } from "@thunderforge/ui/section-stream/SectionStream.tsx";
import type { WorldRole } from "@/hooks/useWorldRole";
import type { KnownWorld } from "@/hooks/world-chrome-context";
import type { useAbilityVocabulary } from "@/pages/world/compendium/CompendiumSections";
import type { WorldArea, WorldAreaId } from "./worldAreas";

/**
 * Spec 105 US1: what a world's frame knows, for the pages inside it. The
 * frame stays mounted while the reader moves between the world's pages, so
 * the world, the reader's role in it and the navigation are fetched once.
 */
export interface WorldFrameValue {
  world: NonNullable<KnownWorld["world"]>;
  role: WorldRole;
  roleLoading: boolean;
  isGm: boolean;
  managesContent: boolean;
  ownsWorld: boolean;
  vocabulary: ReturnType<typeof useAbilityVocabulary>;
  areas: readonly WorldArea[];
  /** The home's stream, while the home is showing. */
  registerStream: (handle: SectionStreamHandle | null) => void;
  /** The home reports the section in view. */
  reportStreamActive: (id: string) => void;
  /** A page that knows its area better than its address does (an actor is
   * an NPC or a player's character) says so. */
  setPageArea: (area: WorldAreaId | null) => void;
}

export const WorldFrameContext = createContext<WorldFrameValue | null>(null);

/** The frame around this page. Throws outside one: every world page is in it. */
export function useWorldFrame(): WorldFrameValue {
  const frame = useContext(WorldFrameContext);
  if (!frame) throw new Error("useWorldFrame outside a WorldFrame");
  return frame;
}

/** The frame around this page, or `null` (a page also rendered elsewhere). */
export function useOptionalWorldFrame(): WorldFrameValue | null {
  return useContext(WorldFrameContext);
}

/** Mark `area` in the frame's navigation while this page shows. */
export function useWorldPageArea(area: WorldAreaId | null): void {
  const setPageArea = useContext(WorldFrameContext)?.setPageArea;
  useEffect(() => {
    if (!setPageArea) return;
    setPageArea(area);
    return () => setPageArea(null);
  }, [area, setPageArea]);
}
