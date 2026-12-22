/**
 * Spec 126 FR-036: `systemId -> ability catalogue`, discovered as
 * `systemStatBlocks.ts` discovers stat blocks: a pack that ships generated
 * abilities puts an `AbilityCatalogueSource` at
 * `packs/systems/<id>/web/src/AbilityCatalogue.ts`. The source itself is a
 * few lines; its `load()` imports the entries on demand, so nothing large
 * rides in the page's own chunk.
 */

import type {
  AbilityCatalogue,
  AbilityCatalogueSource,
} from "@thunderforge/host";

const DISCOVERED = import.meta.glob<{ default: AbilityCatalogueSource }>(
  "../../../../../../packs/systems/*/web/src/AbilityCatalogue.ts",
  { eager: true },
);

const SOURCES: Record<string, AbilityCatalogueSource> = Object.fromEntries(
  Object.entries(DISCOVERED).flatMap(([modulePath, module]) => {
    const match =
      /packs\/systems\/([^/]+)\/web\/src\/AbilityCatalogue\.ts$/.exec(
        modulePath,
      );
    return match ? [[match[1], module.default]] : [];
  }),
);

/** Whether the system ships an ability catalogue. */
export function hasAbilityCatalogue(
  gameSystemId: string | null | undefined,
): boolean {
  return Boolean(gameSystemId && SOURCES[gameSystemId]);
}

/** The system's catalogue, or `null` where it ships none. */
export async function loadAbilityCatalogue(
  gameSystemId: string | null | undefined,
): Promise<AbilityCatalogue | null> {
  const source = gameSystemId ? SOURCES[gameSystemId] : undefined;
  return source ? source.load() : null;
}
