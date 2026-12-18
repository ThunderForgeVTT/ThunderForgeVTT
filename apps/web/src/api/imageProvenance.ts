import { postGraphQL } from "@/api/graphqlClient";
import type { ImageGenerationRecord } from "@/api/imageGeneration";

/**
 * Spec 112 US5: which of a place's images were generated, and how. Everyone
 * who sees an image learns `generated`; `generation` is null unless the
 * reader may edit what the image belongs to.
 */
export interface ImageProvenance {
  generated: boolean;
  generation: ImageGenerationRecord | null;
}

export type ProvenanceSource =
  | { kind: "actor"; actorId: string }
  | { kind: "lore"; loreEntryId: string }
  | { kind: "world"; worldId: string };

const FIELDS = `generated generation {
  prompt negativePrompt negativePromptUsed workerName modelLabel seed width height
  requestedByName assistantClient createdAt
}`;

type Row = ImageProvenance & { key: string };

/** Keyed by role for an actor or a world, by image id for a lore entry. */
export async function fetchImageProvenance(
  source: ProvenanceSource,
): Promise<Record<string, ImageProvenance>> {
  let rows: Row[];
  if (source.kind === "actor") {
    const data = await postGraphQL<{
      actorImages: (ImageProvenance & { role: string })[];
    }>(
      `query ActorImageProvenance($actorId: UUID!) {
        actorImages(actorId: $actorId) { role ${FIELDS} }
      }`,
      { actorId: source.actorId },
    );
    rows = data.actorImages.map((i) => ({ ...i, key: i.role }));
  } else if (source.kind === "lore") {
    const data = await postGraphQL<{
      loreEntryImages: (ImageProvenance & { id: string })[];
    }>(
      `query LoreImageProvenance($loreEntryId: UUID!) {
        loreEntryImages(loreEntryId: $loreEntryId) { id ${FIELDS} }
      }`,
      { loreEntryId: source.loreEntryId },
    );
    rows = data.loreEntryImages.map((i) => ({ ...i, key: i.id }));
  } else {
    const data = await postGraphQL<{
      worldImages: Record<string, ImageProvenance | null>;
    }>(
      `query WorldImageProvenance($worldId: UUID!) {
        worldImages(worldId: $worldId) {
          icon { ${FIELDS} } header { ${FIELDS} }
          background { ${FIELDS} } map { ${FIELDS} }
        }
      }`,
      { worldId: source.worldId },
    );
    rows = Object.entries(data.worldImages).flatMap(([role, i]) =>
      i ? [{ ...i, key: role }] : [],
    );
  }
  return Object.fromEntries(
    rows.map(({ key, generated, generation }) => [
      key,
      { generated, generation },
    ]),
  );
}
