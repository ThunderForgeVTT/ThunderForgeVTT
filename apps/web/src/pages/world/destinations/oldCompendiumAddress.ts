/**
 * Spec 105 US6 (T070): the compendium's kinds that moved to pages of their
 * own. A kind's old address, `/world/:id/compendium?tab=<kind>`, opens its
 * page; the tabs still on the home (lore, brought by players) stay there.
 * The bare `/world/:id/compendium` always opened on NPCs, so it opens their
 * page.
 */
const MOVED_KINDS = new Set(["npcs", "items", "abilities", "books"]);

/** `/world/:id/compendium?tab=items` → `/world/:id/items`, else `null`. */
export function compendiumDestination(
  pathname: string,
  search: string,
): string | null {
  const match = /^(\/world\/[^/]+)\/compendium\/?$/.exec(pathname);
  const tab = new URLSearchParams(search).get("tab") ?? "npcs";
  return match && tab && MOVED_KINDS.has(tab) ? `${match[1]}/${tab}` : null;
}
