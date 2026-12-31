#!/usr/bin/env node
// Gives every tracked file the time its content last changed *in this build
// cache*. `scripts/ci.sh` runs it before each step that uses the cached
// target/, holding that cache's lock.
//
// Every checkout on a machine shares one target/ in `make ci`, and cargo calls
// a build fresh when no source file is newer than it. File times come from the
// checkout, so an older one looked fresh against a build of another checkout's
// newer code, and was tested as that code.
//
// target/.ci-file-times.json holds what each file was when this last ran. The
// same content keeps its time, and anything else is new now. That includes
// content that was here before: what was built since is from something else.
//
// Files of one crate share a time, and .sqlx/ counts towards every crate:
// cargo doesn't notice a migration or a query file that was added or removed.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  lutimesSync,
  mkdirSync,
  readFileSync,
  renameSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";

const git = spawnSync("git", ["ls-files", "--stage", "-z"], {
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});
if (git.status !== 0) {
  console.error(git.stderr || git.error);
  process.exit(1);
}
const files = git.stdout
  .split("\0")
  .filter(Boolean)
  .map((line) => {
    const [stage, name] = line.split("\t");
    return { name, id: stage.split(" ")[1] };
  });

const crates = new Set(
  files
    .filter(({ name }) => path.basename(name) === "Cargo.toml")
    .map(({ name }) => path.dirname(name))
    .filter((dir) => dir !== "."),
);

/** The crate a file is in, or the file itself when it is in none. */
function unitOf(name) {
  for (let dir = path.dirname(name); dir !== "."; dir = path.dirname(dir)) {
    if (crates.has(dir)) return dir;
  }
  return name;
}

const queries = files
  .filter(({ name }) => name.startsWith(".sqlx/"))
  .map(({ name, id }) => `${name} ${id}\n`)
  .join("");
const units = new Map();
for (const { name, id } of files) {
  const unit = unitOf(name);
  if (!units.has(unit)) {
    units.set(unit, createHash("sha256").update(unit === name ? "" : queries));
  }
  units.get(unit).update(`${name} ${id}\n`);
}

const record = "target/.ci-file-times.json";
let before = {};
try {
  before = JSON.parse(readFileSync(record, "utf8"));
} catch {
  // A new cache, or a damaged record: everything counts as changed.
}

const now = Date.now();
const after = {};
for (const [unit, hash] of units) {
  const id = hash.digest("hex");
  after[unit] = before[unit]?.id === id ? before[unit] : { id, changed: now };
}

// Before anything is built, and whole: a build that is stopped halfway must
// not leave output that the record doesn't know about.
mkdirSync("target", { recursive: true });
writeFileSync(`${record}.new`, JSON.stringify(after));
renameSync(`${record}.new`, record);

for (const { name } of files) {
  const time = after[unitOf(name)].changed / 1000;
  lutimesSync(name, time, time);
}

const changed = [...crates].filter((dir) => after[dir]?.changed === now);
console.log(
  `ci: ${changed.length} of ${crates.size} crates changed since this cache last saw them`,
);
