import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const script = path.resolve(import.meta.dirname, "../ci-file-times.mjs");

/** Two checkouts of a two-crate workspace that share one target/. */
function machine() {
  const root = mkdtempSync(path.join(os.tmpdir(), "ci-times-"));
  mkdirSync(path.join(root, "target"));
  const checkout = (name, files) => {
    const dir = path.join(root, name);
    const all = {
      "Cargo.toml": '[workspace]\nresolver = "3"\nmembers = ["a", "b"]\n',
      ".gitignore": "target\nCargo.lock\n",
      "a/Cargo.toml": '[package]\nname = "a"\nedition = "2024"\n',
      "a/src/lib.rs": "pub const N: u8 = 1;\n",
      "b/Cargo.toml": '[package]\nname = "b"\nedition = "2024"\n',
      "b/src/lib.rs": "",
      ...files,
    };
    for (const [file, text] of Object.entries(all)) {
      mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
      writeFileSync(path.join(dir, file), text);
      // As an old checkout: older than anything built here.
      utimesSync(path.join(dir, file), 1e9, 1e9);
    }
    symlinkSync(path.join(root, "target"), path.join(dir, "target"));
    execFileSync("git", ["init", "-q"], { cwd: dir });
    execFileSync("git", ["add", "-A"], { cwd: dir });
    return dir;
  };
  return { root, checkout };
}

/** Sets the times; says how many crates the cache takes as changed. */
function changed(dir) {
  const out = execFileSync("node", [script], { cwd: dir, encoding: "utf8" });
  return Number(/^ci: (\d+) of 2 crates/.exec(out)[1]);
}

test("the same tree changes nothing, and content that comes back does", () => {
  const { root, checkout } = machine();
  const one = checkout("one", {});
  const two = checkout("two", { "a/src/lib.rs": "pub const N: u8 = 2;\n" });
  assert.equal(changed(one), 2);
  assert.equal(changed(one), 0);
  assert.equal(changed(two), 1);
  assert.equal(changed(one), 1);
  rmSync(root, { recursive: true });
});

test("a file added to a crate changes it, a query file every crate", () => {
  const { root, checkout } = machine();
  const one = checkout("one", {});
  changed(one);
  assert.equal(changed(checkout("two", { "a/migrations/1.sql": "" })), 1);
  changed(one);
  assert.equal(changed(checkout("three", { ".sqlx/q.json": "{}" })), 2);
  rmSync(root, { recursive: true });
});

test("cargo builds the checkout it is run in, not the last one", () => {
  const { root, checkout } = machine();
  // `b` only compiles against `a` when N is 1.
  const uses = {
    "b/Cargo.toml":
      '[package]\nname = "b"\nedition = "2024"\n[dependencies]\na.path = "../a"\n',
    "b/src/lib.rs": "const _: () = assert!(a::N == 1);\n",
  };
  const good = checkout("good", uses);
  const bad = checkout("bad", {
    ...uses,
    "a/src/lib.rs": "pub const N: u8 = 2;\n",
  });
  // The container mounts every checkout at the same path; so does this.
  const src = path.join(root, "src");
  const builds = (dir) => {
    rmSync(src, { force: true });
    symlinkSync(dir, src);
    changed(dir);
    try {
      execFileSync("cargo", ["check", "--offline", "-q"], {
        cwd: src,
        env: { ...process.env, PWD: src, CARGO_TARGET_DIR: `${root}/target` },
        stdio: "pipe",
      });
      return true;
    } catch {
      return false;
    }
  };
  assert.equal(builds(good), true);
  assert.equal(builds(bad), false);
  assert.equal(builds(good), true);
  assert.equal(builds(bad), false);
  rmSync(root, { recursive: true });
});
