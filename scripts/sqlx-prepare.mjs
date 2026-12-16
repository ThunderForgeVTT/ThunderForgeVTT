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
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, renameSync, rmSync, mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { rustFiles, sqlxPackages } from "./sqlx-crates.mjs";

const root = resolve(import.meta.dirname, "..");
const env = execFileSync("node", ["scripts/e2e/stack.mjs", "env"], { cwd: root, encoding: "utf8" });
const testUrl = /TEST_DATABASE_URL=['"]?([^'"\n]+)/.exec(env)?.[1] ?? process.env.TEST_DATABASE_URL;
if (!testUrl) throw new Error("no TEST_DATABASE_URL: start the checkout's stack with `make e2e-stacks`");
// One scratch database per checkout, so two worktrees preparing at once
// against one stack do not rebuild each other's.
const scratchName = `thunderforge_sqlx_prepare_${createHash("sha1").update(root).digest("hex").slice(0, 8)}`;
const scratch = new URL(testUrl);
scratch.pathname = `/${scratchName}`;
const admin = new URL(testUrl);
admin.pathname = "/postgres";

const psql = (url, args) =>
  execFileSync("psql", ["-X", "-q", "-v", "ON_ERROR_STOP=1", url, ...args], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });

psql(admin.href, ["-c", `DROP DATABASE IF EXISTS ${scratchName} WITH (FORCE)`]);
psql(admin.href, ["-c", `CREATE DATABASE ${scratchName}`]);
const dir = join(root, "crates/thunderforge-server/migrations");
const ups = readdirSync(dir)
  .filter((f) => f.endsWith(".sql") && !f.endsWith(".down.sql"))
  .sort((a, b) => {
    const [va, vb] = [BigInt(a.split("_")[0]), BigInt(b.split("_")[0])];
    return va < vb ? -1 : va > vb ? 1 : 0;
  });
for (const f of ups) psql(scratch.href, ["-1", "-f", join(dir, f)]);
console.log(`sqlx-prepare: scratch database migrated (${ups.length} migrations)`);

const packages = sqlxPackages(root);
const next = join(root, ".sqlx.next");
rmSync(next, { recursive: true, force: true });
mkdirSync(next);
const cargoEnv = {
  ...process.env,
  SQLX_OFFLINE: "false",
  SQLX_OFFLINE_DIR: next,
  DATABASE_URL: scratch.href,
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
psql(admin.href, ["-c", `DROP DATABASE IF EXISTS ${scratchName} WITH (FORCE)`]);
const added = after.filter((f) => !before.includes(f)).length;
const removed = before.filter((f) => !after.includes(f)).length;
console.log(`sqlx-prepare: ${after.length} queries (${added} new, ${removed} removed) in .sqlx/`);
