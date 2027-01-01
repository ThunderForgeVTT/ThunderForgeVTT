/**
 * The handlers that live in their own files, one file per area, gathered for
 * `../handlers.ts` to add to the declared list (spec 074 FR-009).
 */
import { affiliationMutations, affiliationQueries } from "./affiliations";
import { actorsGalleryMutations, actorsGalleryQueries } from "./actorsGallery";
import { assistantQueries } from "./assistants";
import type { Handler } from "./common";
import { assetMutations, assetQueries } from "./assets";
import { diceMutations, diceQueries } from "./dice";
import { levelMutations, levelQueries } from "./levels";
import { lightingMutations, lightingQueries } from "./lighting";
import { pictureQueries } from "./pictures";
import { rulesQueries } from "./rules";
import { saveQueries } from "./saves";
import { sceneMutations, sceneQueries } from "./scenes";
import { shapeMutations, shapeQueries } from "./shapes";
import { tokenSheetQueries } from "./tokenSheets";

export const areaQueries: Record<string, Handler> = {
  ...actorsGalleryQueries,
  ...affiliationQueries,
  ...diceQueries,
  ...lightingQueries,
  ...levelQueries,
  ...tokenSheetQueries,
  ...sceneQueries,
  ...assetQueries,
  ...shapeQueries,
  ...assistantQueries,
  ...pictureQueries,
  ...rulesQueries,
  ...saveQueries,
};

export const areaMutations: Record<string, Handler> = {
  ...actorsGalleryMutations,
  ...affiliationMutations,
  ...diceMutations,
  ...lightingMutations,
  ...levelMutations,
  ...sceneMutations,
  ...assetMutations,
  ...shapeMutations,
};
