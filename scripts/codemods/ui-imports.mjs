#!/usr/bin/env node
/**
 * Spec 104 T032: the primitives and layout pieces moved from
 * `apps/web/src/components/{ui,layout/section-stream}` to `packages/ui/src`.
 * This rewrites `@/components/ui/<x>` and `@/components/layout/section-stream/<x>`
 * to `@thunderforge/ui/<x>` (`section-stream/<x>`) in every TypeScript file
 * under the roots given (default: apps/web/src, apps/demo/src, packages/*\/src),
 * leaving the two avatar components that stay in the app. Inside
 * `packages/ui/src` itself the same imports become relative. Idempotent.
 *
 *   node scripts/codemods/ui-imports.mjs [root ...]
 */
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

const repo = path.resolve(import.meta.dirname, "../..");
const pkg = path.join(repo, "packages/ui/src");
// `avatar.tsx`, the `avatar/` folder and `token-avatar/` read the app's
// avatar hook, so they stay in the app.
const STAYS = new Set(["avatar", "token-avatar"]);

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === "dist") continue;
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) walk(full, out);
    else if (/\.(ts|tsx|mts)$/.test(name)) out.push(full);
  }
  return out;
}

function relativeTo(file, target) {
  let rel = path.relative(path.dirname(file), target).split(path.sep).join("/");
  // `button/Button.tsx` importing `button` means the file `button.tsx` beside
  // its folder, not the folder it is in.
  if (rel === "") rel = `../${path.basename(target)}`;
  if (!rel.startsWith(".")) rel = `./${rel}`;
  return rel;
}

/**
 * The package's exports map is `"./*": "./src/*"`, which Node, Vite and
 * TypeScript all read the same way only when the path is exact: no
 * extension is added and no folder's index is looked for. So an import
 * names its file, `@thunderforge/ui/button/Button.tsx`.
 */
function exact(sub) {
  const base = path.join(pkg, sub);
  for (const candidate of [
    base,
    `${base}.tsx`,
    `${base}.ts`,
    path.join(base, "index.tsx"),
    path.join(base, "index.ts"),
  ]) {
    try {
      if (statSync(candidate).isFile()) {
        return path.relative(pkg, candidate).split(path.sep).join("/");
      }
    } catch {
      // try the next
    }
  }
  throw new Error(`@thunderforge/ui/${sub} matches no file in packages/ui/src`);
}

function rewrite(file) {
  const inside = file.startsWith(pkg + path.sep);
  const source = readFileSync(file, "utf8");
  const exactened = inside
    ? source
    : source.replace(
        /(["'])@thunderforge\/ui\/([^"']+)\1/g,
        (_, quote, sub) => `${quote}@thunderforge/ui/${exact(sub)}${quote}`,
      );
  const next = exactened.replace(
    /(["'])@\/(components\/ui|components\/layout\/section-stream|lib\/utils)(\/[^"']*)?\1/g,
    (whole, quote, where, rest = "") => {
      let sub;
      if (where === "lib/utils") {
        if (!inside) return whole;
        sub = "utils";
      } else if (where === "components/ui") {
        const first = rest.split("/")[1] ?? "";
        if (STAYS.has(first)) return whole;
        sub = rest.slice(1);
      } else {
        sub = `section-stream${rest}`;
      }
      const spec = inside
        ? relativeTo(file, path.join(pkg, sub))
        : `@thunderforge/ui/${exact(sub)}`;
      return `${quote}${spec}${quote}`;
    },
  );
  if (next !== source) {
    writeFileSync(file, next);
    return true;
  }
  return false;
}

const roots = process.argv.slice(2);
const defaults = [
  "apps/web/src",
  "apps/demo/src",
  ...readdirSync(path.join(repo, "packages")).map((p) => `packages/${p}/src`),
];
let changed = 0;
for (const root of roots.length ? roots : defaults) {
  const dir = path.resolve(repo, root);
  try {
    statSync(dir);
  } catch {
    continue;
  }
  for (const file of walk(dir)) if (rewrite(file)) changed += 1;
}
console.log(`ui-imports: ${changed} file(s) rewritten`);
