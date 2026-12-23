// Spec 127 T014: the server's release build unwinds, and no shipped build
// names the test-only `panic-probe` feature.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

import { panicProfileProblems } from "../check-panic-profile.mjs";

/** A throwaway tree: `{ relativePath: contents }`. */
function tree(files) {
  const root = mkdtempSync(path.join(os.tmpdir(), "panic-profile-"));
  for (const [file, contents] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    writeFileSync(path.join(root, file), contents);
  }
  return root;
}

function check(files) {
  const root = tree(files);
  try {
    return panicProfileProblems(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const cargo = (release) =>
  `[workspace]\nmembers = []\n\n[profile.dev]\nopt-level = 0\n\n[profile.release]\n${release}\n\n[profile.release-probe]\ninherits = "release"\n`;

test("an abort release profile fails, naming the key", () => {
  const problems = check({ "Cargo.toml": cargo(`panic = 'abort'\nlto = true`) });
  assert.equal(problems.length, 1);
  assert.match(problems[0], /\[profile\.release\] panic/);
});

test("double-quoted abort fails too", () => {
  const problems = check({ "Cargo.toml": cargo(`panic = "abort"`) });
  assert.equal(problems.length, 1);
});

test("unwind passes", () => {
  assert.deepEqual(check({ "Cargo.toml": cargo(`panic = "unwind"\nlto = true`) }), []);
});

test("no panic key passes (unwind is the default)", () => {
  assert.deepEqual(check({ "Cargo.toml": cargo(`lto = true`) }), []);
});

test("another profile's abort is not the release profile's", () => {
  const toml = `[profile.release]\nlto = true\n\n[profile.bench]\npanic = "abort"\n`;
  assert.deepEqual(check({ "Cargo.toml": toml }), []);
});

for (const file of ["Dockerfile", "Makefile", "scripts/ci.sh"]) {
  test(`${file} naming panic-probe fails`, () => {
    const problems = check({
      "Cargo.toml": cargo(`panic = "unwind"`),
      [file]: "cargo build --release -p thunderforge --features panic-probe\n",
    });
    assert.equal(problems.length, 1);
    assert.match(problems[0], new RegExp(file.replace(".", "\\.")));
    assert.match(problems[0], /panic-probe/);
  });
}

test("those files without the feature pass", () => {
  assert.deepEqual(
    check({
      "Cargo.toml": cargo(`panic = "unwind"`),
      Dockerfile: "RUN cargo build --release -p thunderforge\n",
      Makefile: "build:\n\tcargo build\n",
      "scripts/ci.sh": "make lint\n",
    }),
    [],
  );
});
