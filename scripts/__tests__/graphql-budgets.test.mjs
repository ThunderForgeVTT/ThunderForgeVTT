// Spec 127 T032: the JS budget counter (used by check-graphql-contract.mjs)
// agrees with the shared fixtures the server's own counter also asserts
// (config/graphql-budgets.fixtures.json), and names an operation over budget.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  loadBudgets,
  literalNesting,
  measure,
  overBudget,
} from "../graphql-budgets.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const { parse } = createRequire(path.join(root, "apps/web/package.json"))("graphql");
const fixtures = JSON.parse(
  readFileSync(path.join(root, "config/graphql-budgets.fixtures.json"), "utf8"),
).fixtures;

for (const f of fixtures) {
  test(`fixture ${f.name}: depth, fields, aliases and literal nesting`, () => {
    const m = measure(parse(f.document));
    assert.equal(m.depth, f.depth, "depth");
    assert.equal(m.fields, f.fields, "fields");
    assert.equal(m.complexity, f.fields, "complexity is one per field");
    assert.equal(m.aliases, f.aliases, "aliases");
    assert.equal(literalNesting(f.document), f.literal_nesting, "literal_nesting");
  });
}

test("the budgets file has both endpoints with every budget", () => {
  const b = loadBudgets();
  for (const side of ["signed_in", "anonymous"]) {
    for (const key of ["literal_nesting", "depth", "complexity", "fields", "aliases"]) {
      assert.equal(typeof b[side][key], "number", `${side}.${key}`);
    }
  }
});

test("a fragment spread many times counts each time, in linear time", () => {
  const spreads = Array.from({ length: 200 }, (_, i) => `n${i}: node { ...F }`).join(" ");
  const m = measure(parse(`query Q { ${spreads} } fragment F on Node { id name }`));
  assert.equal(m.fields, 200 * 3);
  assert.equal(m.aliases, 200);
});

test("fragments spreading fragments do not blow up the walk", () => {
  let doc = "query Q { node { ...F0 } }\n";
  for (let i = 0; i < 40; i += 1) doc += `fragment F${i} on Node { ...F${i + 1} ...F${i + 1} }\n`;
  doc += "fragment F40 on Node { id }\n";
  const started = Date.now();
  const m = measure(parse(doc));
  assert.ok(Date.now() - started < 500, "memoised, not 2^40");
  assert.ok(m.fields > 1e9, "the count still says how big it is");
});

test("a fragment cycle terminates", () => {
  const m = measure(parse("query Q { node { ...A } } fragment A on Node { id ...B } fragment B on Node { ...A }"));
  assert.ok(m.fields >= 2);
});

test("over budget names every budget it exceeds", () => {
  const over = overBudget(
    { depth: 20, fields: 10, complexity: 10, aliases: 60, literal_nesting: 3 },
    { depth: 16, fields: 1500, complexity: 1000, aliases: 50, literal_nesting: 32 },
  );
  assert.deepEqual(over.map((o) => o.budget).sort(), ["aliases", "depth"]);
  assert.match(over[0].message, /\(\d+ > \d+\)/);
});
