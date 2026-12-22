/**
 * Spec 126 FR-036: the SRD 5.2.1's spells, for a Game Master to add to a
 * world from the abilities compendium (`systemAbilityCatalogue.ts` finds
 * this file). The spells are in `srdSpells.ts`, loaded on demand.
 */

import type { AbilityCatalogueSource } from "@thunderforge/host";

const source: AbilityCatalogueSource = {
  load: () => import("./srdSpells").then((module) => module.default),
};

export default source;
