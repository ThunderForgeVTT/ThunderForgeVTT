/**
 * Spec 105 US6 (T070): the compendium's kinds that moved to pages of their
 * own. A kind's old address, `/world/:id/compendium?tab=<kind>`, opens its
 * page; the tabs still on the home (lore, brought by players) stay there.
 * Spec 132: the NPCs' page became Actors, so their old addresses open it
 * showing NPCs. The bare `/world/:id/compendium` always opened on NPCs, so
 * it does the same.
 */
const MOVED_KINDS: Record<string, string> = {
  npcs: "actors?show=npcs",
  actors: "actors",
  items: "items",
  abilities: "abilities",
  books: "books",
};

/** `/world/:id/compendium?tab=items` → `/world/:id/items`, else `null`. */
export function compendiumDestination(
  pathname: string,
  search: string,
): string | null {
  const match = /^(\/world\/[^/]+)\/compendium\/?$/.exec(pathname);
  const tab = new URLSearchParams(search).get("tab") ?? "npcs";
  if (!match || !Object.hasOwn(MOVED_KINDS, tab)) return null;
  return `${match[1]}/${MOVED_KINDS[tab]}`;
}
