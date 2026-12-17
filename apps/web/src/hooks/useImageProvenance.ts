import { useCallback, useEffect, useState } from "react";
import {
  fetchImageProvenance,
  type ImageProvenance,
  type ProvenanceSource,
} from "@/api/imageProvenance";

/**
 * Spec 112 US5: the generated mark and record for a place's images.
 * `version` is whatever changes when the images do (an id, a URL), so the
 * marks follow an upload or a used picture. A failed read shows no marks.
 */
export function useImageProvenance(
  source: ProvenanceSource | null,
  version: unknown,
): {
  marks: Record<string, ImageProvenance>;
  refetch: () => Promise<void>;
} {
  const [marks, setMarks] = useState<Record<string, ImageProvenance>>({});
  const key = source ? JSON.stringify(source) : null;
  const refetch = useCallback(async () => {
    if (!key) return;
    try {
      setMarks(await fetchImageProvenance(JSON.parse(key)));
    } catch {
      setMarks({});
    }
  }, [key]);
  useEffect(() => {
    if (!key) return;
    let live = true;
    fetchImageProvenance(JSON.parse(key))
      .then((found) => live && setMarks(found))
      .catch(() => live && setMarks({}));
    return () => {
      live = false;
    };
  }, [key, version]);
  return { marks, refetch };
}
