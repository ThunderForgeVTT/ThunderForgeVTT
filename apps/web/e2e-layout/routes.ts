import { DEMO_WORLD } from "./demo";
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
}

export interface ExcludedRoute {
  path: string;
  status: "excluded";
  reason: string;
}

export type RouteEntry = CoveredRoute | ExcludedRoute;

export const ROUTES: RouteEntry[] = [
  {
    path: "/login",
    status: "covered",
    host: "web",
    roles: ["signed-out"],
    quick: true,
  },
  {
    path: "/register",
    status: "covered",
    host: "web",
    roles: ["signed-out"],
    quick: true,
  },
  {
    path: "/worlds",
    status: "covered",
    host: "web",
    roles: ["player"],
    quick: true,
  },
  {
    path: "/settings/account",
    status: "covered",
    host: "web",
    roles: ["player"],
    quick: true,
  },
  {
    path: "/admin",
    status: "covered",
    host: "web",
    roles: ["operator"],
    stream: true,
    quick: true,
  },
  {
    path: "/world/:id",
    status: "covered",
    host: "demo",
    url: `/world/${DEMO_WORLD}`,
    roles: ["gm", "player"],
    stream: true,
    quick: true,
  },
];

export const covered = (): CoveredRoute[] =>
  ROUTES.filter((r): r is CoveredRoute => r.status === "covered");
