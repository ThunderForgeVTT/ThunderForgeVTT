import { useCallback, useEffect, useState } from "react";
import type { ImageGenerationTarget } from "@/api/imageGeneration";
import type { ReferenceSubject } from "@/components/images/referenceChoice";
import {
  addPlaceView,
  fetchActorReferenceSheet,
  fetchPlaceViews,
  fetchReferenceCharacters,
  fetchReferencePlaces,
  fetchSuggestedReferences,
  removeActorReferenceSheet,
  removePlaceView,
  reorderPlaceViews,
  updateActorReferenceSheet,
  updatePlaceView,
  uploadActorReferenceSheet,
  uploadPlaceView,
  type ActorReferenceSheet,
  type PlaceView,
  type SheetDescription,
  type SuggestedReference,
} from "@/api/pictureReferences";

/**
 * Spec 129: a character's reference sheet, read when shown and again after
 * each change. `portrait` is whatever changes when the portrait does: a
 * sheet can be started from it.
 */
export function useActorReferenceSheet(actorId: string, portrait: unknown) {
  const [sheet, setSheet] = useState<ActorReferenceSheet | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setSheet(await fetchActorReferenceSheet(actorId));
      setError(null);
    } catch (e) {
      setError(messageOf(e));
    }
  }, [actorId]);

  useEffect(() => {
    let live = true;
    fetchActorReferenceSheet(actorId)
      .then((found) => {
        if (!live) return;
        setSheet(found);
        setError(null);
      })
      .catch((e: unknown) => live && setError(messageOf(e)));
    return () => {
      live = false;
    };
  }, [actorId, portrait]);

  return {
    sheet,
    error,
    refetch,
    describe: async (described: SheetDescription) =>
      setSheet(await updateActorReferenceSheet(actorId, described)),
    upload: async (described: SheetDescription, file: Blob) => {
      await uploadActorReferenceSheet(actorId, described, file);
      await refetch();
    },
    remove: async () => {
      await removeActorReferenceSheet(actorId);
      await refetch();
    },
  };
}

/**
 * Spec 129 US2: a location's views, in order, read when shown and again
 * after each change. Every change rejects with the server's reason.
 */
export function usePlaceViews(entryId: string) {
  const [views, setViews] = useState<PlaceView[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refetch = useCallback(async () => {
    try {
      setViews(await fetchPlaceViews(entryId));
      setError(null);
    } catch (e) {
      setError(messageOf(e));
    }
  }, [entryId]);

  useEffect(() => {
    let live = true;
    fetchPlaceViews(entryId)
      .then((found) => {
        if (!live) return;
        setViews(found);
        setError(null);
      })
      .catch((e: unknown) => live && setError(messageOf(e)));
    return () => {
      live = false;
    };
  }, [entryId]);

  const then = async (change: Promise<void>) => {
    await change;
    await refetch();
  };
  return {
    views,
    error,
    refetch,
    add: (name: string, words: string) =>
      then(addPlaceView(entryId, name, words)),
    update: (id: string, name: string, words: string) =>
      then(updatePlaceView(id, name, words)),
    reorder: (ids: string[]) => then(reorderPlaceViews(entryId, ids)),
    remove: (id: string) => then(removePlaceView(id)),
    upload: (id: string, file: Blob) => then(uploadPlaceView(id, file)),
  };
}

/** The views of a location that a picture can be painted from. Empty for a
 * null entry, while asking, and when they could not be read. */
export function usePicturedViews(entryId: string | null): SuggestedReference[] {
  const [found, setFound] = useState<{
    entryId: string;
    views: SuggestedReference[];
  } | null>(null);
  useEffect(() => {
    if (entryId === null) return;
    let live = true;
    fetchPlaceViews(entryId)
      .then((views) => {
        if (live) setFound({ entryId, views: asReferences(views) });
      })
      .catch(() => live && setFound({ entryId, views: [] }));
    return () => {
      live = false;
    };
  }, [entryId]);
  return found !== null && found.entryId === entryId ? found.views : NO_VIEWS;
}

const NO_VIEWS: SuggestedReference[] = [];

function asReferences(views: PlaceView[]): SuggestedReference[] {
  return views.flatMap(({ id, name, picture }) =>
    picture ? [{ kind: "VIEW" as const, id, name, picture }] : [],
  );
}

/**
 * What the Generate dialog preselects for a target. Null while it is being
 * asked, so nothing is generated before the person has seen it (FR-011);
 * empty while `enabled` is false, or when it could not be read.
 */
export function useSuggestedReferences(
  worldId: string,
  target: ImageGenerationTarget,
  enabled: boolean,
): SuggestedReference[] | null {
  const key = enabled ? JSON.stringify([worldId, target]) : null;
  const [found, setFound] = useState<{
    key: string;
    references: SuggestedReference[];
  } | null>(null);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    const [world, asked] = JSON.parse(key) as [string, ImageGenerationTarget];
    const answer = (references: SuggestedReference[]) => {
      if (live) setFound({ key, references });
    };
    fetchSuggestedReferences(world, asked)
      .then(answer)
      .catch(() => answer([]));
    return () => {
      live = false;
    };
  }, [key]);
  if (key === null) return [];
  return found?.key === key ? found.references : null;
}

/** Who and what a picture in this world can be painted from, for the caller;
 * empty while asking, while off, and when it could not be read. */
export function useReferenceSubjects(
  worldId: string,
  enabled: boolean,
): ReferenceSubject[] {
  const [found, setFound] = useState<{
    worldId: string;
    subjects: ReferenceSubject[];
  } | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    Promise.all([
      fetchReferenceCharacters(worldId),
      fetchReferencePlaces(worldId),
    ])
      .then(([characters, places]) => {
        if (!live) return;
        setFound({
          worldId,
          subjects: [
            ...characters.map(({ id, label }) => ({
              kind: "SHEET" as const,
              id,
              name: label,
              drawAt: `/world/${worldId}/actor/${id}/edit`,
            })),
            ...places.map(({ id, title }) => ({
              kind: "VIEW" as const,
              id,
              name: title,
              drawAt: `/world/${worldId}/lore/${id}/edit`,
            })),
          ],
        });
      })
      .catch(() => live && setFound({ worldId, subjects: [] }));
    return () => {
      live = false;
    };
  }, [worldId, enabled]);
  return enabled && found?.worldId === worldId ? found.subjects : NO_SUBJECTS;
}

const NO_SUBJECTS: ReferenceSubject[] = [];

/** The approved pictures of a character (its sheet) or a place (its views);
 * empty when there is none to paint from. */
export async function picturesOf(
  subject: ReferenceSubject,
): Promise<SuggestedReference[]> {
  if (subject.kind === "VIEW")
    return asReferences(await fetchPlaceViews(subject.id));
  const { picture } = await fetchActorReferenceSheet(subject.id);
  return picture
    ? [{ kind: "SHEET", id: subject.id, name: subject.name, picture }]
    : [];
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
