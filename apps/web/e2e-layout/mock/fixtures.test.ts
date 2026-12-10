/**
 * Spec 104 FR-003 (T012): the web host's mock answers every GraphQL operation
 * the app sends, in every content set and for every role, and every override
 * names a field the schema has. No browser: `pnpm layout:fixtures`.
 *
 * The operations are the ones `scripts/check-graphql-contract.mjs` collects
 * and validates; it writes them for this check (`--emit-operations`). A
 * server change that renames a field fails the contract check; one that the
 * mock cannot answer (a new scalar, a required argument it cannot fill)
 * fails here, naming the operation and its call site.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import {
  isEnumType,
  isInputObjectType,
  isListType,
  isNonNullType,
  isScalarType,
  parse,
  typeFromAST,
  type GraphQLInputType,
  type OperationDefinitionNode,
} from "graphql";
import { overrides } from "../fixtures/overrides.ts";
import { repoRoot } from "../repo.ts";
import {
  checkOverrides,
  executeMock,
  schema,
  type Content,
  type Role,
} from "./generate.ts";

interface Operation {
  name: string;
  site: string;
  text: string;
}

const out = path.join(mkdtempSync(path.join(tmpdir(), "layout-ops-")), "ops.json");
execFileSync(
  process.execPath,
  [
    path.join(repoRoot(), "scripts/check-graphql-contract.mjs"),
    `--emit-operations=${out}`,
  ],
  { stdio: "ignore" },
);
const operations = JSON.parse(readFileSync(out, "utf8")) as Operation[];

/** A value of `type`, filling only what is required. */
function sample(type: GraphQLInputType, depth = 0): unknown {
  if (isNonNullType(type)) return sample(type.ofType, depth);
  if (isListType(type)) return [];
  if (isEnumType(type)) return type.getValues()[0]?.value;
  if (isInputObjectType(type)) {
    if (depth > 4) return {};
    const value: Record<string, unknown> = {};
    for (const field of Object.values(type.getFields())) {
      if (isNonNullType(field.type) && field.defaultValue === undefined) {
        value[field.name] = sample(field.type, depth + 1);
      }
    }
    return value;
  }
  if (isScalarType(type)) {
    switch (type.name) {
      case "Int":
        return 1;
      case "Float":
        return 1.5;
      case "Boolean":
        return true;
      case "ID":
      case "UUID":
        return "0190aaaa-0000-7000-8000-000000000001";
      case "DateTime":
        return "2026-12-01T12:00:00Z";
      case "JSON":
        return {};
      default:
        return "layout-fit";
    }
  }
  return null;
}

function variablesFor(text: string): Record<string, unknown> {
  const s = schema();
  const variables: Record<string, unknown> = {};
  for (const definition of parse(text).definitions) {
    if (definition.kind !== "OperationDefinition") continue;
    for (const v of (definition as OperationDefinitionNode).variableDefinitions ?? []) {
      const type = typeFromAST(s, v.type as never) as GraphQLInputType | undefined;
      if (type && isNonNullType(type) && !v.defaultValue) {
        variables[v.variable.name.value] = sample(type);
      }
    }
  }
  return variables;
}

test("every override names a field the schema has", () => {
  assert.deepEqual(checkOverrides(overrides), []);
});

test("the contract check hands over the app's operations", () => {
  assert.ok(operations.length > 100, `only ${operations.length} operations`);
});

const SETS: Array<[Content, Role]> = [
  ["ordinary", "player"],
  ["stress", "operator"],
  ["empty", "gm"],
];

for (const [content, role] of SETS) {
  test(`the mock answers every operation (${content}, ${role})`, () => {
    const failed: string[] = [];
    for (const op of operations) {
      const result = executeMock(
        { query: op.text, variables: variablesFor(op.text) },
        { content, role },
        overrides,
      ) as { errors?: Array<{ message: string }> };
      if (result.errors?.length) {
        failed.push(`${op.name} (${op.site}): ${result.errors[0].message}`);
      }
    }
    assert.deepEqual(failed, []);
  });
}
