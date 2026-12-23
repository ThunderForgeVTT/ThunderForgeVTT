/**
 * Spec 127 (contracts/budgets.md): the GraphQL budgets, counted the way the
 * server counts them (`crates/thunderforge-server/src/resilience/budgets.rs`).
 *
 * `check-graphql-contract.mjs` holds every operation the web ships to the
 * signed-in budget (and the public operations to the anonymous one), so a
 * budget can never refuse a real operation unnoticed. Both counters assert
 * the same fixtures, `config/graphql-budgets.fixtures.json`.
 *
 * - depth: the deepest field, a root field being 1, fragments expanded;
 * - fields: every field (`__typename` included), a fragment counted again
 *   at each spread; complexity is the same count (one per field);
 * - aliases: aliased fields, fragments expanded;
 * - literal_nesting: the deepest `{`, `[` or `(` in the raw text, outside
 *   strings, block strings and comments.
 *
 * Fragments are measured once each and reused, so a document whose
 * fragments spread each other twice per level costs linear time, however
 * large the count it reports.
 */
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** `config/graphql-budgets.json`: `{ signed_in, anonymous }`. */
export function loadBudgets() {
  return JSON.parse(readFileSync(path.join(ROOT, "config/graphql-budgets.json"), "utf8"));
}

const ZERO = { depth: 0, fields: 0, aliases: 0 };

function combine(a, b) {
  return {
    depth: Math.max(a.depth, b.depth),
    fields: a.fields + b.fields,
    aliases: a.aliases + b.aliases,
  };
}

/** `{ depth, fields, complexity, aliases }` of a parsed document (graphql-js AST). */
export function measure(document) {
  const fragments = new Map();
  for (const d of document.definitions) {
    if (d.kind === "FragmentDefinition") fragments.set(d.name.value, d);
  }
  const memo = new Map();
  const visiting = new Set();

  function fragment(name) {
    if (memo.has(name)) return memo.get(name);
    const def = fragments.get(name);
    if (!def || visiting.has(name)) return ZERO;
    visiting.add(name);
    const out = selections(def.selectionSet);
    visiting.delete(name);
    memo.set(name, out);
    return out;
  }

  function selections(set) {
    let out = ZERO;
    for (const s of set?.selections ?? []) {
      if (s.kind === "Field") {
        const child = s.selectionSet ? selections(s.selectionSet) : ZERO;
        out = combine(out, {
          depth: 1 + child.depth,
          fields: 1 + child.fields,
          aliases: (s.alias ? 1 : 0) + child.aliases,
        });
      } else if (s.kind === "InlineFragment") {
        out = combine(out, selections(s.selectionSet));
      } else if (s.kind === "FragmentSpread") {
        out = combine(out, fragment(s.name.value));
      }
    }
    return out;
  }

  let worst = ZERO;
  for (const d of document.definitions) {
    if (d.kind !== "OperationDefinition") continue;
    const m = selections(d.selectionSet);
    worst = {
      depth: Math.max(worst.depth, m.depth),
      fields: Math.max(worst.fields, m.fields),
      aliases: Math.max(worst.aliases, m.aliases),
    };
  }
  return { ...worst, complexity: worst.fields };
}

/** The deepest `{`/`[`/`(` outside strings, block strings and comments. */
export function literalNesting(text) {
  let depth = 0;
  let max = 0;
  let i = 0;
  const n = text.length;
  while (i < n) {
    const c = text[i];
    if (c === "#") {
      while (i < n && text[i] !== "\n") i += 1;
      continue;
    }
    if (c === '"') {
      if (text.startsWith('"""', i)) {
        i += 3;
        while (i < n && !text.startsWith('"""', i)) {
          i += text.startsWith('\\"""', i) ? 4 : 1;
        }
        i += 3;
        continue;
      }
      i += 1;
      while (i < n && text[i] !== '"' && text[i] !== "\n") {
        i += text[i] === "\\" ? 2 : 1;
      }
      i += 1;
      continue;
    }
    if (c === "{" || c === "[" || c === "(") {
      depth += 1;
      if (depth > max) max = depth;
    } else if ((c === "}" || c === "]" || c === ")") && depth > 0) {
      depth -= 1;
    }
    i += 1;
  }
  return max;
}

/** Every budget `m` exceeds, as `{ budget, value, limit, message }`. */
export function overBudget(m, budget) {
  const out = [];
  for (const key of ["literal_nesting", "depth", "complexity", "fields", "aliases"]) {
    if (m[key] !== undefined && m[key] > budget[key]) {
      out.push({
        budget: key,
        value: m[key],
        limit: budget[key],
        message: `over the ${key} budget (${m[key]} > ${budget[key]})`,
      });
    }
  }
  return out;
}
