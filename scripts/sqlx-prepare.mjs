#!/usr/bin/env node
// Spec 109 (contracts §3): write `.sqlx/`, the metadata sqlx's checked
// queries compile against offline.
//
// 1. A scratch database next to the checkout's test database, built by
//    applying every migration in version order (psql, so no part of this
//    depends on the code being compiled).
// 2. The sqlx-using packages' sources touched, so every query macro runs again.
// 3. `cargo check --all-targets` against the scratch database, the macros
//    writing one file per query into a fresh directory.
// 4. That directory replaces `.sqlx/`: a query that no longer exists leaves
//    no file behind.
//
//   make sqlx-prepare    (needs the checkout's e2e stack: `make e2e-stacks`)
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, renameSync, rmSync, mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import {
  checkoutDatabaseName,
  dropDatabase,
  freshMigratedDatabase,
  rustFiles,
  sqlxPackages,
  testDatabaseUrl,
} from "./sqlx-crates.mjs";

const root = resolve(import.meta.dirname, "..");
const testUrl = testDatabaseUrl(root);
// One scratch database per checkout, so two worktrees preparing at once
// against one stack do not rebuild each other's.
const scratchName = checkoutDatabaseName(root, "thunderforge_sqlx_prepare");
const scratch = freshMigratedDatabase(root, testUrl, scratchName);
console.log(`sqlx-prepare: scratch database migrated (${scratch.migrations} migrations)`);

const packages = sqlxPackages(root);
const next = join(root, ".sqlx.next");
rmSync(next, { recursive: true, force: true });
mkdirSync(next);
const cargoEnv = {
  ...process.env,
  SQLX_OFFLINE: "false",
  SQLX_OFFLINE_DIR: next,
  DATABASE_URL: scratch.url,
};
const pkgArgs = packages.flatMap((p) => ["-p", p.name]);
// Make cargo run every query macro again by marking the sqlx packages'
// sources as changed. Not `cargo clean -p`: that deletes those packages'
// artifacts in every profile (45 GB on the shared target once), and the
// next test build pays for all of it.
const now = new Date();
for (const p of packages) for (const f of rustFiles(p.dir)) utimesSync(f, now, now);
execFileSync("cargo", ["check", ...pkgArgs, "--all-targets"], { cwd: root, env: cargoEnv, stdio: "inherit" });

const old = join(root, ".sqlx");
const before = existsSync(old) ? readdirSync(old).filter((f) => f.endsWith(".json")) : [];
const after = readdirSync(next).filter((f) => f.endsWith(".json"));
writeFileSync(join(next, ".gitkeep"), "");
rmSync(old, { recursive: true, force: true });
renameSync(next, old);
dropDatabase(testUrl, scratchName);
const added = after.filter((f) => !before.includes(f)).length;
const removed = before.filter((f) => !after.includes(f)).length;
console.log(`sqlx-prepare: ${after.length} queries (${added} new, ${removed} removed) in .sqlx/`);
