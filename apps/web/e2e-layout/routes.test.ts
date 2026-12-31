/**
 * Spec 104 FR-002 (US4): the layout suite covers every page the app routes,
 * or says why not. No browser: `node --test e2e-layout/routes.test.ts`.
 *
 * Redirects and stream children (sections of their parent's page) need no
 * entry of their own; their parent must be covered.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { parseRoutes } from "@thunderforge/layout-fit/routes";
import { ROUTES } from "./routes.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
const parsed = parseRoutes(
  readFileSync(path.join(here, "../src/routes/AppRoutes.tsx"), "utf8"),
);
const listed = new Map(ROUTES.map((r) => [r.path, r]));

test("every page the app routes is covered or excluded with a reason", () => {
  const missing = parsed
    .filter((r) => r.kind === "page" && !listed.has(r.path))
    .map((r) => `${r.path} (AppRoutes.tsx:${r.line})`);
  assert.deepEqual(
    missing,
    [],
    "add these to apps/web/e2e-layout/routes.ts, covered or excluded with a reason",
  );
});

test("a section or redirect's parent page is covered", () => {
  const orphans = parsed
    .filter((r) => r.kind !== "page" && r.parent !== undefined)
    .filter((r) => listed.get(r.parent as string)?.status !== "covered")
    .map((r) => `${r.path} under ${r.parent}`);
  assert.deepEqual(orphans, []);
});

test("every entry names a path the app still routes", () => {
  const routed = new Set(parsed.map((r) => r.path));
  const stale = ROUTES.filter((r) => !routed.has(r.path)).map((r) => r.path);
  assert.deepEqual(
    stale,
    [],
    "remove these from apps/web/e2e-layout/routes.ts",
  );
});

test("an exclusion gives its reason", () => {
  const silent = ROUTES.filter(
    (r) => r.status === "excluded" && r.reason.trim().length < 20,
  ).map((r) => r.path);
  assert.deepEqual(silent, []);
});
