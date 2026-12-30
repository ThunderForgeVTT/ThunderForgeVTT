import assert from "node:assert/strict";
import { relative } from "node:path";
import { test } from "node:test";

import { ROOT_DIR, crateClosure } from "../shared.mjs";

// What a wasm package's pkg.sum covers. A crate missing here is an edit that
// leaves the old wasm in place, so the closure goes all the way down.

const closure = (dir) =>
  crateClosure(`${ROOT_DIR}/${dir}`).map((d) => relative(ROOT_DIR, d));

test("the PDF reader's inputs include what its dependencies depend on", () => {
  const dirs = closure("crates/thunderforge-pdf");
  // thunderforge-pdf -> thunderforge-content -> thunderforge-rules
  assert.ok(dirs.includes("crates/thunderforge-content"));
  assert.ok(dirs.includes("crates/thunderforge-rules"));
  assert.ok(dirs.includes("crates/thunderforge-dice"));
});

test("a sheet reader's inputs reach out of its pack", () => {
  const dirs = closure("packs/systems/dnd5e/sheet");
  assert.ok(dirs.includes("packs/systems/dnd5e/sheet"));
  assert.ok(dirs.includes("crates/thunderforge-pdf"));
  assert.ok(dirs.includes("crates/thunderforge-rules"));
});
