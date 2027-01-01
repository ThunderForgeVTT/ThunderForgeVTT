import { useCallback, useEffect, useRef, useState } from "react";
import { getWorldActorImages, type ActorImageRecord } from "@/api/actors";
import { getActorsGallery, type ActorsGalleryData } from "@/api/actorsGallery";
import type { WorldEventLike } from "@/engine/world/sync";
import { subscribeToWorldEvents } from "@/engine/world/sync/subscriptionClient";
import { changesActors } from "./actorsEvents";

/** A busy table sends many events; the gallery reads at most this often. */
const REFRESH_EVERY_MS = 400;

export type ImagesByActor = Record<string, ActorImageRecord[]>;

/**
 * Calls `onChanged` when the world's actors changed. An event says only that
 * something did; the caller reads again and the server answers this reader.
 */
function useActorsChanged(worldId: string, onChanged: () => void): void {
  const latest = useRef(onChanged);
  useEffect(() => {
    latest.current = onChanged;
  }, [onChanged]);
  useEffect(() => {
    const iterator = subscribeToWorldEvents(worldId, {
      announcePause: false,
    })[Symbol.asyncIterator]();
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    void (async () => {
      try {
        while (!cancelled) {
          const { value, done } = await iterator.next();
          if (done || cancelled) break;
          if (value && !timer && changesActors(value as WorldEventLike)) {
            timer = setTimeout(() => {
              timer = undefined;
              latest.current();
            }, REFRESH_EVERY_MS);
          }
        }
      } catch (error) {
        console.error("Actors event sync error:", error);
      }
    })();
    return () => {
      cancelled = true;
      clearTimeout(timer);
      void iterator.return?.();
    };
  }, [worldId]);
}

/** The world's actors as this reader may see them, kept current. */
export function useActorsGallery(worldId: string): {
  data: ActorsGalleryData | null;
  error: string | null;
  images: ImagesByActor;
  /** False until the pictures are read, so none is called missing early. */
  imagesLoaded: boolean;
  refetch: () => void;
  mergeImages: (actorId: string, saved: ActorImageRecord[]) => void;
} {
  const [data, setData] = useState<ActorsGalleryData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [images, setImages] = useState<ImagesByActor>({});
  const [imagesLoaded, setImagesLoaded] = useState(false);
  const generation = useRef(0);

  const refetch = useCallback(() => {
    const mine = ++generation.current;
    const current = () => mine === generation.current;
    getActorsGallery(worldId)
      .then((read) => {
        if (!current()) return;
        setData(read);
        setError(null);
      })
      .catch((err: unknown) => {
        if (current()) {
          setError(err instanceof Error ? err.message : String(err));
        }
      });
    getWorldActorImages(worldId)
      .then((read) => {
        if (!current()) return;
        setImages(read);
        setImagesLoaded(true);
      })
      // Without its pictures the gallery is still a gallery.
      .catch(() => {});
  }, [worldId]);

  useEffect(() => {
    refetch();
    return () => {
      generation.current += 1;
    };
  }, [refetch]);
  useActorsChanged(worldId, refetch);

  const mergeImages = useCallback(
    (actorId: string, saved: ActorImageRecord[]) => {
      setImages((current) => {
        const roles = new Set(saved.map((image) => image.role));
        return {
          ...current,
          [actorId]: [
            ...(current[actorId] ?? []).filter(
              (image) => !roles.has(image.role),
            ),
            ...saved,
          ],
        };
      });
    },
    [],
  );

  return { data, error, images, imagesLoaded, refetch, mergeImages };
}
