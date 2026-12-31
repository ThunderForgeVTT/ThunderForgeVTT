import type { Content, Role } from "./mock/generate";

/**
 * Spec 104 (data-model "Route coverage"): every path in
 * `apps/web/src/routes/AppRoutes.tsx`, covered or excluded with a reason.
 * `routes.test.ts` fails when the app has a path this table does not.
 */
export interface CoveredRoute {
  path: string;
  status: "covered";
  /** `web`: the web app over `mock/server.ts`; `demo`: the demo's backend. */
  host: "web" | "demo";
  /** The address visited; defaults to `path`. */
  url?: string;
  /** Roles whose layout differs. */
  roles: Role[];
  /** A section-stream page: every section is mounted first (R9). */
  stream?: boolean;
  /** Part of the quick tier (false for engine routes, R7). */
  quick: boolean;
  /** Content sets that make sense; default all three. */
  contents?: Content[];
  /** Selectors left out of every rule but a11y (the board canvas). */
  ignore?: string[];
  /** Render as an instance not yet set up (the `/setup` pages). */
  setup?: boolean;
  /** Feature flags the mock reports on for this route; the rest are off. */
  flags?: readonly string[];
}

export interface ExcludedRoute {
  path: string;
  status: "excluded";
  reason: string;
}

export type RouteEntry = CoveredRoute | ExcludedRoute;

/**
 * The demo's seeded world and rows in it (`apps/demo/src/seed/world.ts`,
 * `seedId`); `demo.ts` checks the world id against the generated worlds.
 */
export const DEMO_WORLD = "d0000000-0000-4000-0002-000000000001";
const W = `/world/${DEMO_WORLD}`;
const HERO = "d0000000-0000-4000-0009-000000000001";
const NPC = "d0000000-0000-4000-0009-000000000003";
const SCENE = "d0000000-0000-4000-0003-000000000001";
const LORE = "the-grassy-path";
/** Any id: the web host's mock answers every query for it. */
const ANY = "0190aaaa-0000-7000-8000-000000000001";

/** The flags that offer spec 114's two kinds of connection. */
// Spec 118 US9: every kind on, so all three groups are measured.
const CONNECTION_FLAGS = [
  "feature.ai_assistants",
  "feature.image_generation",
  "feature.dndbeyond_import",
];

/**
 * Every switch on the admin's Features section (spec 115): with them on, each
 * of /admin's fourteen sections shows and is measured.
 */
const ADMIN_FEATURE_FLAGS = [
  "feature.image_generation",
  "feature.ai_assistants",
  "feature.book_import",
  "feature.sheet_import",
  "feature.demo",
  "feature.download_in_parts",
  "mail.enabled",
  "telemetry.enabled",
];

/** Pages on the web host's mock, signed in as a player. */
const player = (path: string, quick = false, url?: string): CoveredRoute => ({
  path,
  status: "covered",
  host: "web",
  roles: ["player"],
  quick,
  ...(url ? { url } : {}),
});
const signedOut = (
  path: string,
  quick = false,
  url?: string,
): CoveredRoute => ({
  ...player(path, quick, url),
  roles: ["signed-out"],
});
/** World pages on the demo's backend, as its GM; rows must exist. */
const world = (path: string, url: string, quick = false): CoveredRoute => ({
  path,
  status: "covered",
  host: "demo",
  url,
  roles: ["gm"],
  quick,
  // An empty world has no rows for these pages to show.
  contents: ["ordinary", "stress"],
});
/** World pages on the web host's mock: any id is answered. */
const worldOnMock = (path: string, url: string): CoveredRoute => ({
  ...player(path, false, url),
  roles: ["gm"],
});

export const ROUTES: RouteEntry[] = [
  signedOut("/login", true),
  signedOut("/register", true),
  {
    ...signedOut("/setup"),
    setup: true,
  },
  {
    ...signedOut("/setup/:code", false, "/setup/layout-fit-code"),
    setup: true,
  },
  {
    path: "/setup/callback",
    status: "excluded",
    reason:
      "OAuth's return leg during setup: it exchanges the code and navigates on; there is no page to lay out.",
  },
  {
    path: "/oauth/callback/:providerKey",
    status: "excluded",
    reason:
      "OAuth's return leg: it exchanges the code and navigates on; there is no page to lay out.",
  },
  signedOut("/invite/:code", false, "/invite/layout-fit-code"),
  player("/collection/:shareCode", false, "/collection/layout-fit-code"),
  signedOut("/legal/dmca"),
  signedOut("/legal/terms"),
  signedOut("/legal/privacy"),
  signedOut("/legal/operator"),
  {
    path: "/admin",
    status: "covered",
    host: "web",
    roles: ["operator"],
    stream: true,
    quick: true,
    flags: ADMIN_FEATURE_FLAGS,
  },
  {
    path: "/admin/configuration",
    status: "excluded",
    reason:
      "Spec 115 redirect: lands on Sign-in & access, or Integrations for its GitHub-applications anchor; both are sections of /admin.",
  },
  {
    path: "/admin/instance",
    status: "excluded",
    reason:
      "Spec 115 redirect: reads ?group= and lands on the section that group lives in, a section of /admin.",
  },
  player("/welcome", true),
  player("/worlds", true),
  player("/library", true),
  player("/library/:compendiumId", false, `/library/${ANY}`),
  player("/worlds/create"),
  {
    path: "/world/:id",
    status: "covered",
    host: "demo",
    url: W,
    roles: ["gm", "player"],
    stream: true,
    quick: true,
  },
  { ...world("/world/:id/paused", `${W}/paused`), contents: undefined },
  { ...world("/world/:id/staging", `${W}/staging`), contents: undefined },
  {
    ...world("/world/:id/actor-select", `${W}/actor-select`),
    roles: ["player"],
    contents: undefined,
  },
  {
    ...world("/world/:id/collections", `${W}/collections`),
    contents: undefined,
  },
  world("/world/:id/compendium/npc/new", `${W}/compendium/npc/new`),
  world(
    "/world/:id/compendium/npc/:actorId/edit",
    `${W}/compendium/npc/${NPC}/edit`,
  ),
  worldOnMock(
    "/world/:id/compendium/item/new",
    `/world/${ANY}/compendium/item/new`,
  ),
  worldOnMock(
    "/world/:id/compendium/item/:itemId/edit",
    `/world/${ANY}/compendium/item/${ANY}/edit`,
  ),
  world("/world/:id/scenes/:sceneId", `${W}/scenes/${SCENE}`),
  world("/world/:id/actor/:actorId/view", `${W}/actor/${HERO}/view`, true),
  world("/world/:id/actor/:actorId/edit", `${W}/actor/${HERO}/edit`),
  world("/world/:id/actor/:actorId/import", `${W}/actor/${HERO}/import`),
  // Spec 105 US2: the lore's own page, for the Game Master and a player
  // (spec 108 T016: both roles, the book look and the wiki panels).
  ...[
    world("/world/:id/lore", `${W}/lore`, true),
    world("/world/:id/lore/:slug/view", `${W}/lore/${LORE}/view`, true),
    // Spec 108 US5: the world's history in order, and each session's recap.
    // Each says so when it has nothing, so the empty world is measured too.
    {
      ...world("/world/:id/lore/timeline", `${W}/lore/timeline`, true),
      contents: ["ordinary", "stress", "empty"] as CoveredRoute["contents"],
    },
    {
      ...world("/world/:id/lore/recaps", `${W}/lore/recaps`, true),
      contents: ["ordinary", "stress", "empty"] as CoveredRoute["contents"],
    },
    // Spec 113 US3: the relationships graph, and its list.
    {
      ...world("/world/:id/lore/graph", `${W}/lore/graph`, true),
      contents: ["ordinary", "stress", "empty"] as CoveredRoute["contents"],
    },
  ].map((route) => ({
    ...route,
    roles: ["gm", "player"] as CoveredRoute["roles"],
  })),
  world("/world/:id/lore/:slug/edit", `${W}/lore/${LORE}/edit`),
  world("/world/:id/lore/:slug/history", `${W}/lore/${LORE}/history`),
  // Spec 105 US6: the compendium's kinds, each with its own page.
  ...["actors", "items", "abilities", "books"].map((kind) => ({
    ...world(`/world/:id/${kind}`, `${W}/${kind}`, true),
    roles: ["gm", "player"] as CoveredRoute["roles"],
  })),
  // Spec 106: the objectives' page, and one objective on the mock.
  world("/world/:id/objectives", `${W}/objectives`, true),
  world("/world/:id/objectives/log", `${W}/objectives/log`, true),
  worldOnMock(
    "/world/:id/objectives/:objectiveId",
    `/world/${ANY}/objectives/${ANY}`,
  ),
  worldOnMock(
    "/world/:id/ability/:abilityId/view",
    `/world/${ANY}/ability/${ANY}/view`,
  ),
  worldOnMock(
    "/world/:id/ability/:abilityId/edit",
    `/world/${ANY}/ability/${ANY}/edit`,
  ),
  // Spec 126 US4: the rules coverage page, for the Game Master.
  worldOnMock("/world/:id/rules", `/world/${ANY}/rules`),
  worldOnMock("/world/:id/item/:itemId/view", `/world/${ANY}/item/${ANY}/view`),
  worldOnMock("/world/:id/item/:itemId/edit", `/world/${ANY}/item/${ANY}/edit`),
  player("/shared/actor/:code", false, "/shared/actor/layout-fit-code"),
  player("/shared/ability/:code", false, "/shared/ability/layout-fit-code"),
  player("/shared/item/:code", false, "/shared/item/layout-fit-code"),
  player("/settings/storage"),
  player("/settings/feedback"),
  player("/settings/security"),
  player("/settings/account", true),
  player("/settings/standing"),
  // Spec 114: everything connected to the account, assistants and local AI
  // suites, in one page.
  // Both kinds' flags on, so their sections are measured.
  { ...player("/settings/connections"), flags: CONNECTION_FLAGS },
  // Spec 107's assistants and spec 112's local AI suite keys: since spec 114
  // both addresses redirect to their Connections section, and are measured
  // where they land.
  { ...player("/settings/assistants"), flags: CONNECTION_FLAGS },
  { ...player("/settings/local-ai"), flags: CONNECTION_FLAGS },
  // Spec 107: the consent page an assistant sends its person to (any
  // request id: the mock answers it).
  player("/connect/assistant", false, `/connect/assistant?request=${ANY}`),
  player("*", false, "/no-such-page"),
  {
    path: "/world/:id/play",
    status: "excluded",
    reason:
      "The play screen is the engine's board with chrome over it; it waits on spec 104's engine phase (R7: full tier only, canvas ignored), not yet wired.",
  },
  player("/join/:code", false, "/join/layout-fit-code"),
  // Spec 123: a Discord invite's link (any token: an unknown one is refused
  // on the page, which is what is measured).
  player("/join/discord/:token", false, "/join/discord/layout-fit-token"),
];

export const covered = (): CoveredRoute[] =>
  ROUTES.filter((r): r is CoveredRoute => r.status === "covered");
