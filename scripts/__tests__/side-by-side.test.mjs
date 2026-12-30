import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

const script = resolve(import.meta.dirname, "../side-by-side.mjs");
const run = (...args) =>
  spawnSync("node", [script, ...args], { encoding: "utf8" });

test("lanes overlap, and a lane's commands run in order", () => {
  // Each lane waits for the file the other one makes.
  const dir = mkdtempSync(join(tmpdir(), "side-by-side-"));
  const meet = (mine, theirs) =>
    `touch ${dir}/${mine}; for i in $(seq 100); do [ -e ${dir}/${theirs} ] && exit 0; sleep 0.1; done; exit 1`;
  const r = run(
    "--lane",
    "a",
    meet("a", "b"),
    "echo ok",
    "echo second",
    "--lane",
    "b",
    meet("b", "a"),
    "echo other >&2",
  );
  rmSync(dir, { recursive: true });
  assert.equal(r.status, 0);
  assert.ok(r.stdout.indexOf("[a] ok") < r.stdout.indexOf("[a] second"));
  assert.match(r.stdout, /\[b\] other/);
});

test("a failure stops every lane and gives its own exit status", () => {
  const started = Date.now();
  const r = run(
    "--lane",
    "a",
    "sleep 30; echo late",
    "echo never",
    "--lane",
    "b",
    "exit 7",
  );
  assert.equal(r.status, 7);
  assert.ok(Date.now() - started < 10_000);
  assert.match(r.stdout, /\[b\] FAILED \(7\)/);
  assert.doesNotMatch(r.stdout, /\] (late|never)$/m);
});

test("a failure in the middle of a pipe counts", () => {
  assert.equal(run("--lane", "a", "false | cat").status, 1);
});

test("a command outside a lane, or a lane with none, is refused", () => {
  assert.equal(run("echo hi").status, 2);
  assert.equal(run("--lane", "a").status, 2);
});
