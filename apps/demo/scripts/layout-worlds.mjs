#!/usr/bin/env node
/**
 * Spec 104: writes `<out>/{ordinary,stress,empty}.json`, the demo worlds the
 * layout suite renders world pages from (`layout-worlds.ts`). Loaded through
 * this app's Vite config, which already knows how to read its seed.
 *
 *   node apps/demo/scripts/layout-worlds.mjs <out-dir>
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..");
if (!process.argv[2]) {
  console.error("usage: node apps/demo/scripts/layout-worlds.mjs <out-dir>");
  process.exit(2);
}
const out = path.resolve(process.argv[2]);

const server = await createServer({
  root,
  configFile: path.join(root, "vite.config.mts"),
  logLevel: "error",
  server: { middlewareMode: true, hmr: false, ws: false },
  appType: "custom",
});
try {
  const { layoutWorld } = await server.ssrLoadModule(
    path.join(here, "layout-worlds.ts"),
  );
  const maps = JSON.parse(
    readFileSync(path.join(root, "public/maps/maps.json"), "utf8"),
  );
  mkdirSync(out, { recursive: true });
  for (const content of ["ordinary", "stress", "empty"]) {
    writeFileSync(
      path.join(out, `${content}.json`),
      JSON.stringify(layoutWorld(maps, content)),
    );
  }
  console.log(`layout worlds written to ${out}`);
} finally {
  await server.close();
}
