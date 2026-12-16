#!/usr/bin/env node
// Spec 109 (T008, research R10.1): rename Diesel's migration directories to
// the files the sqlx migrator reads, keeping every byte of SQL.
//
//   migrations/2026-12-14-100004-0000_lore_kinds/up.sql
//   → migrations/202612141000040000_lore_kinds.up.sql   (and .down.sql)
//
// The new version is exactly the digits Diesel records in
// `__diesel_schema_migrations`, so the baseline maps each migration to
// itself. A directory without `down.sql` becomes a one-way `<V>_<name>.sql`.
// Files already in the flat form are left alone, so this can be rerun after
// merging migrations main added.
//
//   node scripts/sqlx-rename-migrations.mjs           # show what would move
//   node scripts/sqlx-rename-migrations.mjs --apply   # git mv, then verify
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, rmdirSync, statSync } from "node:fs";
import { join } from "node:path";

const dir = "crates/thunderforge-server/migrations";
const apply = process.argv.includes("--apply");
const sha = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

const moves = [];
for (const name of readdirSync(dir).sort()) {
  const path = join(dir, name);
  if (!statSync(path).isDirectory()) continue;
  const m = /^(\d{4})-(\d{2})-(\d{2})-(\d{6})-(\d{4})_(.+)$/.exec(name) ?? /^(\d{14})_(.+)$/.exec(name);
  if (!m) throw new Error(`not a Diesel migration name: ${name}`);
  const digits = m.length === 7 ? m.slice(1, 6).join("") : m[1];
  const description = m.length === 7 ? m[6] : m[2];
  const up = join(path, "up.sql");
  const down = join(path, "down.sql");
  if (!existsSync(up)) throw new Error(`${name} has no up.sql`);
  const extra = readdirSync(path).filter((f) => f !== "up.sql" && f !== "down.sql");
  if (extra.length) throw new Error(`${name} holds more than up.sql/down.sql: ${extra.join(", ")}`);
  const reversible = existsSync(down);
  moves.push({
    name,
    version: BigInt(digits),
    files: reversible
      ? [
          [up, join(dir, `${digits}_${description}.up.sql`)],
          [down, join(dir, `${digits}_${description}.down.sql`)],
        ]
      : [[up, join(dir, `${digits}_${description}.sql`)]],
  });
}

// A version may be used once: by one directory, or by one file already in
// the flat form (a rerun after main added migrations).
const owner = new Map();
for (const f of readdirSync(dir)) {
  const m = /^(\d+)_(.+?)(\.up|\.down)?\.sql$/.exec(f);
  if (m) owner.set(BigInt(m[1]), `${m[1]}_${m[2]}`);
}
for (const move of moves) {
  if (move.version > 9223372036854775807n) throw new Error(`${move.name}: version does not fit i64`);
  if (owner.has(move.version)) {
    throw new Error(`${move.name}: version ${move.version} already used by ${owner.get(move.version)}`);
  }
  owner.set(move.version, move.name);
}

if (!moves.length) {
  console.log("nothing to rename");
  process.exit(0);
}
if (!apply) {
  for (const move of moves) for (const [from, to] of move.files) console.log(`${from} → ${to}`);
  console.log(`${moves.length} migrations would move; rerun with --apply`);
  process.exit(0);
}

const before = new Map();
for (const move of moves) for (const [from, to] of move.files) before.set(to, sha(from));
for (const move of moves) {
  for (const [from, to] of move.files) execFileSync("git", ["mv", from, to]);
  rmdirSync(join(dir, move.name));
}
let changed = 0;
for (const [to, hash] of before) {
  if (sha(to) !== hash) {
    console.error(`changed in the move: ${to}`);
    changed += 1;
  }
}
if (changed) process.exit(1);
console.log(`${moves.length} migrations renamed, ${before.size} files, every byte unchanged`);
