/**
 * Page views by route template, never by path (spec 086 FR-016): a world's
 * id, an invite code or a lore slug never leaves in a `route` attribute.
 *
 * `ROUTE_TEMPLATES` mirrors every `path` in `routes/AppRoutes.tsx`, and
 * `__tests__/routes.test.ts` reads that file to prove the two agree.
 */

import { matchPath } from "react-router-dom";

export const ROUTE_TEMPLATES = [
  "/",
  "/setup/:code",
  "/setup",
  "/setup/callback",
  "/login",
  "/register",
  "/signup",
  "/oauth/callback/:providerKey",
  "/invite/:code",
  "/collection/:shareCode",
  "/legal/dmca",
  "/legal/terms",
  "/legal/privacy",
  "/legal/operator",
  "/admin",
  "/admin/welcome",
  "/admin/settings",
  "/admin/configuration",
  "/admin/instance",
  "/admin/readiness",
  "/admin/mail",
  "/admin/legal",
  "/admin/analytics",
  "/admin/storage",
  "/admin/oauth",
  "/admin/system",
  "/admin/access",
  "/admin/security",
  "/admin/moderation",
  "/admin/play-pauses",
  // Spec 115: the sections that replaced Configuration, Instance, Readiness,
  // Security and Access (which now redirect).
  "/admin/features",
  "/admin/identity",
  "/admin/sign-in",
  "/admin/image-generation",
  "/admin/assistants",
  "/admin/integrations",
  "/admin/telemetry",
  "/admin/all-settings",
  "/admin/other",
  "/welcome",
  "/worlds",
  "/library",
  "/library/:compendiumId",
  "/worlds/create",
  "/world/:id",
  "/world/:id/paused",
  "/world/:id/staging",
  "/world/:id/actor-select",
  "/world/:id/collections",
  "/world/:id/compendium",
  "/world/:id/compendium/npc/new",
  "/world/:id/compendium/npc/:actorId/edit",
  "/world/:id/compendium/item/new",
  "/world/:id/compendium/item/:itemId/edit",
  "/world/:id/scenes",
  "/world/:id/scenes/:sceneId",
  "/world/:id/players",
  // Spec 105: the home's own pages and the compendium's kinds.
  "/world/:id/overview",
  "/world/:id/carry",
  "/world/:id/actors",
  "/world/:id/npcs",
  "/world/:id/items",
  "/world/:id/abilities",
  "/world/:id/books",
  "/world/:id/rules",
  // Spec 106: the world's objectives.
  "/world/:id/objectives",
  "/world/:id/objectives/log",
  "/world/:id/objectives/:objectiveId",
  "/world/:id/actor/:actorId/view",
  "/world/:id/actor/:actorId/edit",
  "/world/:id/actor/:actorId/import",
  "/world/:id/lore",
  // Spec 108 (US5): the world's history in order, and each session's recap.
  "/world/:id/lore/timeline",
  "/world/:id/lore/graph",
  "/world/:id/lore/recaps",
  "/world/:id/lore/:slug/view",
  "/world/:id/lore/:slug/edit",
  "/world/:id/lore/:slug/history",
  "/shared/actor/:code",
  "/world/:id/ability/:abilityId/view",
  "/world/:id/ability/:abilityId/edit",
  "/world/:id/item/:itemId/view",
  "/world/:id/item/:itemId/edit",
  "/shared/ability/:code",
  "/shared/item/:code",
  "/settings/storage",
  "/settings/feedback",
  "/settings/security",
  "/settings/account",
  "/settings/standing",
  // Spec 114: everything connected to an account, in one page.
  "/settings/connections",
  // Spec 107: connected assistants, and the consent page. Spec 114 made the
  // assistants address a redirect to its Connections section; it still
  // renders, so it stays.
  "/settings/assistants",
  // Spec 112: the local AI suite's keys; a redirect since spec 114.
  "/settings/local-ai",
  "/connect/assistant",
  "/world/:id/settings/system",
  // Spec 123 US3: the world's Connections page.
  "/world/:id/settings/connections",
  "/world/:id/play",
  "/join/:code",
  // Spec 123 US4: a Discord invite's link (the token never reported).
  "/join/discord/:token",
] as const;

/** What a path that matches no route reports. */
export const UNKNOWN_ROUTE = "*";

/**
 * The template a path is served by. A static segment wins over a parameter,
 * as it does in the router (`/worlds/create` is not `/world/:id`).
 */
export function routeTemplate(pathname: string): string {
  let best: string | undefined;
  let bestStatic = -1;
  for (const pattern of ROUTE_TEMPLATES) {
    if (!matchPath({ path: pattern, end: true }, pathname)) continue;
    const statics = pattern
      .split("/")
      .filter((s) => s && !s.startsWith(":")).length;
    if (statics > bestStatic) {
      best = pattern;
      bestStatic = statics;
    }
  }
  return best ?? UNKNOWN_ROUTE;
}

/**
 * Calls `onChange` with the new template whenever the router moves to a
 * different one. The router writes through `history`, so watching it keeps
 * React out of this. A change of query or of a parameter within the same
 * template is not a new page.
 */
export function watchRoutes(
  onChange: (template: string) => void,
  win: Window = window,
): void {
  let current = routeTemplate(win.location.pathname);
  const check = () => {
    const next = routeTemplate(win.location.pathname);
    if (next === current) return;
    current = next;
    onChange(next);
  };
  for (const method of ["pushState", "replaceState"] as const) {
    const original = win.history[method].bind(win.history);
    win.history[method] = (...args: Parameters<History["pushState"]>) => {
      original(...args);
      check();
    };
  }
  win.addEventListener("popstate", check);
}
