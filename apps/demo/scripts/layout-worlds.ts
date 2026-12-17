/**
 * Spec 104 T013/T018: the worlds the layout suite renders world pages from.
 *
 * The demo's own seed (`buildSeed`), transformed for each content set, so
 * the pages see exactly the rows the demo would:
 *
 * - ordinary: the seed as the demo ships it.
 * - stress: every name and title 80+ characters (every third one a single
 *   unbroken word), descriptions and lore bodies with a 200-character token,
 *   and 50 actors and 50 lore pages (every one dated, as its original is);
 *   recaps' titles and bodies likewise, padded to 20.
 * - empty: no actors, tokens, lore, recaps or chat. The scenes stay: a world always
 *   has the scene it was created with.
 *
 * Run by `layout-worlds.mjs`, through this app's own Vite config; the web
 * suite reads the JSON it writes and imports nothing from here (spec 065).
 */
import {
  stressName,
  stressText,
  type Content,
} from "@thunderforge/layout-fit/content";
import type { DemoState, Row } from "../src/backend/state";
import { buildSeed, seedId, type MapListing } from "../src/seed/world";

const stressRow = (row: Row, key: string, names: string[], texts: string[]) => {
  for (const field of names) {
    if (typeof row[field] === "string") {
      row[field] = stressName(`${key}.${field}`);
    }
  }
  for (const field of texts) {
    if (typeof row[field] === "string") {
      row[field] = stressText(`${key}.${field}`);
    }
  }
};

/** Pads a list to `count` with copies of its rows under fresh ids. */
function pad(rows: Row[], count: number, kind: number): Row[] {
  if (rows.length === 0) return rows;
  const out = [...rows];
  for (let i = rows.length; i < count; i += 1) {
    const copy = structuredClone(rows[i % rows.length]);
    copy.id = seedId(kind, 1000 + i);
    if (typeof copy.slug === "string") copy.slug = `${copy.slug}-${i}`;
    delete copy.castKey;
    out.push(copy);
  }
  return out;
}

export function layoutWorld(maps: MapListing[], content: Content): DemoState {
  const state = buildSeed(maps, "/demo/");
  if (content === "stress") {
    stressRow(state.world, "world", ["name"], ["description"]);
    state.scenes.forEach((s, i) =>
      stressRow(s, `scene.${i}`, ["name"], ["description"]),
    );
    state.actors = pad(state.actors, 50, 90);
    state.actors.forEach((a, i) =>
      stressRow(a, `actor.${i}`, ["label"], ["description"]),
    );
    state.lore = pad(state.lore, 50, 91).map((l) => ({ ...l, parentId: null }));
    state.lore.forEach((l, i) =>
      stressRow(l, `lore.${i}`, ["title"], ["content"]),
    );
    state.recaps = pad(state.recaps ?? [], 20, 92).map((r, i) => ({
      ...r,
      number: i + 1,
    }));
    state.recaps.forEach((r, i) =>
      stressRow(r, `recap.${i}`, ["title"], ["body"]),
    );
  }
  if (content === "empty") {
    state.actors = [];
    state.tokens = [];
    state.systemData = [];
    state.lore = [];
    state.recaps = [];
    state.chat = [];
    state.claimedActorId = null;
  }
  return state;
}
