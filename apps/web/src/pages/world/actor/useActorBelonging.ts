import { useCallback, useEffect, useState } from "react";
import {
  getActorBelonging,
  setActorsAffiliation,
  type ActorBelonging,
  type AffiliationKind,
} from "@/api/actorsGallery";
import {
  draftOf,
  isChanged,
  valueOf,
  type AffiliationDraft,
} from "@/pages/world/actors/affiliation";

export type BelongingDrafts = Record<AffiliationKind, AffiliationDraft>;

const draftsOf = (now: ActorBelonging | null): BelongingDrafts => ({
  HOME: draftOf(now?.homeTown ?? null),
  FACTION: draftOf(now?.faction ?? null),
});

/**
 * Spec 132 US6: an actor's home town and faction, and what is being typed
 * over them. Read again on each mode change, so leaving without saving drops
 * what was typed.
 */
export function useActorBelonging(
  worldId: string,
  actorId: string,
  mode: "view" | "edit",
) {
  const [now, setNow] = useState<ActorBelonging | null>(null);
  const [drafts, setDrafts] = useState(() => draftsOf(null));

  const show = useCallback((read: ActorBelonging | null) => {
    setNow(read);
    setDrafts(draftsOf(read));
  }, []);

  useEffect(() => {
    let live = true;
    getActorBelonging(worldId, actorId)
      .then((read) => live && show(read))
      .catch(() => live && show(null));
    return () => {
      live = false;
    };
  }, [worldId, actorId, mode, show]);

  const setDraft = useCallback(
    (kind: AffiliationKind, draft: AffiliationDraft) =>
      setDrafts((current) => ({ ...current, [kind]: draft })),
    [],
  );

  /** Saves whichever of the two changed; the server's refusal is thrown. */
  const save = async () => {
    if (!now) return;
    const changed = (["HOME", "FACTION"] as const).filter((kind) =>
      isChanged(drafts[kind], kind === "HOME" ? now.homeTown : now.faction),
    );
    if (changed.length === 0) return;
    for (const kind of changed) {
      await setActorsAffiliation([actorId], kind, valueOf(drafts[kind]));
    }
    show(await getActorBelonging(worldId, actorId));
  };

  return { now, drafts, setDraft, save };
}
