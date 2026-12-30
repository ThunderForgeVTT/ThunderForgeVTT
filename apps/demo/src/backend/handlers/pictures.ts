/**
 * Where a creature's, a lore entry's and the world's own pictures came from
 * (spec 112 US5), as `graphql/image_assets.rs` answers. The demo has no
 * image generator and takes no uploads to these places: a creature wears the
 * art it was seeded with, and a lore entry and the world hold none.
 */
import { findActor } from "../actors";
import { demoState, type Row } from "../state";
import { refuse, type Handler } from "./common";
import { visibleLore } from "./lore";

const NOT_GENERATED = {
  generated: false,
  generatedPictureId: null,
  generation: null,
} as const;

export const pictureQueries: Record<string, Handler> = {
  actorImages: ({ actorId }) =>
    ((findActor(demoState(), actorId).images ?? []) as Row[]).map((image) => ({
      ...image,
      ...NOT_GENERATED,
    })),
  loreEntryImages: ({ loreEntryId }) => {
    const seen = visibleLore(demoState()).some((e) => e.id === loreEntryId);
    return seen ? [] : refuse("Lore entry not found");
  },
  worldImages: ({ worldId }) =>
    worldId === demoState().world.id
      ? { icon: null, header: null, background: null, map: null }
      : refuse("World not found"),
};
