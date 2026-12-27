#!/usr/bin/env node
// Spec 109 (contracts §3, FR-012/FR-013): the committed `.sqlx/` is enough
// to build, and holds nothing for a query that is gone. No database.
//
// Compiling offline proves every checked query has metadata. A file whose
// query text appears in no source of a sqlx-using package is stale: rerun
// `make sqlx-prepare`.
//
// `--stale-only` skips the compile. For `scripts/ci.sh`, where `make
// lint-host` has just compiled every target of these packages offline
// (`.cargo/config.toml` sets SQLX_OFFLINE), so missing metadata has already
// failed there.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { sourcesOf, sqlxPackages, squash } from "./sqlx-crates.mjs";

const root = resolve(import.meta.dirname, "..");
const packages = sqlxPackages(root);
if (!process.argv.includes("--stale-only")) compileOffline();

function compileOffline() {
  const env = { ...process.env, SQLX_OFFLINE: "true" };
  delete env.SQLX_OFFLINE_DIR;
  execFileSync("cargo", ["check", ...packages.flatMap((p) => ["-p", p.name]), "--all-targets"], {
    cwd: root,
    env,
    stdio: "inherit",
  });
}

const sources = squash(sourcesOf(packages).join("\n"));
const dir = join(root, ".sqlx");
const files = readdirSync(dir).filter((f) => f.endsWith(".json"));
const stale = files.filter((f) => {
  const { query } = JSON.parse(readFileSync(join(dir, f), "utf8"));
  return !sources.includes(squash(query));
});
if (stale.length) {
  console.error(`check-sqlx: ${stale.length} stale file(s) in .sqlx/; run \`make sqlx-prepare\`:`);
  for (const f of stale) console.error(`  ${f}`);
  process.exit(1);
}
console.log(`check-sqlx: ${files.length} queries, metadata complete and current`);
