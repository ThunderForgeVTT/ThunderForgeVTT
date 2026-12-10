import { readFileSync } from "node:fs";
import path from "node:path";
import {
  buildSchema,
  execute,
  getNullableType,
  isEnumType,
  isListType,
  isNonNullType,
  isScalarType,
  parse,
  validate,
  type GraphQLFieldResolver,
  type GraphQLOutputType,
  type GraphQLSchema,
  type GraphQLTypeResolver,
} from "graphql";
import { repoRoot } from "../repo";

/**
 * Spec 104 R2: GraphQL answers for the web-hosted pages, generated from the
 * server's own schema (`apps/thunderforge/schema.graphql`).
 *
 * Every request the page sends is validated and executed against the real
 * schema, so a query the server would reject fails here too, and every answer
 * has exactly the shape the server's would. Values come from the field's type
 * and name, made long, many or absent by the content set (FR-004):
 *
 * - ordinary: short names, three rows per list;
 * - stress: names of 80+ characters (every third one a single unbroken word),
 *   free text holding a 200-character unbreakable string, 50 rows per list;
 * - empty: every list empty, every optional value absent.
 *
 * Where a page needs a particular value (a flag, a JSON string it parses),
 * an override names the field as `Type.field`. `checkOverrides` proves every
 * override names a field the schema still has, without a browser (FR-003).
 */

export type Content = "ordinary" | "stress" | "empty";
export type Role = "signed-out" | "player" | "gm" | "operator";

export interface MockContext {
  content: Content;
  role: Role;
}

/** A fixed value, or one computed from the request's context and args. */
export type Override =
  | unknown
  | ((
      ctx: MockContext,
      args: Record<string, unknown>,
      index: number,
    ) => unknown);

export type Overrides = Record<string, Override>;

let cached: GraphQLSchema | null = null;
export function schema(): GraphQLSchema {
  cached ??= buildSchema(
    readFileSync(
      path.join(repoRoot(), "apps/thunderforge/schema.graphql"),
      "utf8",
    ),
  );
  return cached;
}

/** A small stable hash, so the same path always gets the same value. */
function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

const WORDS = [
  "Ashen",
  "Vale",
  "Thorn",
  "Lantern",
  "Hollow",
  "Ember",
  "Crown",
  "Mire",
  "Gale",
  "Rook",
  "Cinder",
  "Marsh",
];
const UNBROKEN =
  "Ashenvalethornlanternhollowembercrownmiregalerookcindermarshfrostspire";
const LONG_TOKEN = `${UNBROKEN}${UNBROKEN}${UNBROKEN}`.slice(0, 200);

const words = (seed: number, count: number) =>
  Array.from(
    { length: count },
    (_, i) => WORDS[(seed + i * 7) % WORDS.length],
  ).join(" ");

function uuid(seed: string): string {
  const hex = Array.from({ length: 4 }, (_, i) =>
    hash(`${seed}:${i}`).toString(16).padStart(8, "0"),
  ).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-7${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}

const NAME = /(name|title|label|heading|caption)$/i;
const TEXT =
  /(description|body|notes?|text|message|summary|content|reason|bio|details|markdown|excerpt)$/i;

function scalarValue(
  typeName: string,
  field: string,
  seed: string,
  ctx: MockContext,
): unknown {
  const h = hash(seed);
  switch (typeName) {
    case "ID":
    case "UUID":
      return uuid(seed);
    case "DateTime":
      return "2026-12-01T12:00:00Z";
    case "NaiveDateTime":
      return "2026-12-01T12:00:00";
    case "JSON":
      return {};
    case "Boolean":
      return false;
    case "Int":
      return ctx.content === "stress" && /count|total|size|bytes/i.test(field)
        ? 987654321
        : 3;
    case "Float":
      return 3.5;
    case "Upload":
      return null;
  }
  // String and any other scalar.
  if (/email$/i.test(field)) {
    return ctx.content === "stress"
      ? `${UNBROKEN.toLowerCase()}@${UNBROKEN.toLowerCase()}.example`
      : `user${h % 100}@example.com`;
  }
  if (/(url|uri|href|link)$/i.test(field)) {
    return ctx.content === "stress"
      ? `https://example.com/${UNBROKEN.toLowerCase()}/${UNBROKEN.toLowerCase()}`
      : "https://example.com/a";
  }
  if (/(id|uuid)$/i.test(field)) return uuid(seed);
  if (/(at|date|time|since|until|expires)$/i.test(field)) {
    return "2026-12-01T12:00:00Z";
  }
  if (/(color|colour)$/i.test(field)) return "#7c3aed";
  if (
    /(code|key|slug|token|kind|type|status|state|role|format|mode|provider)$/i.test(
      field,
    )
  ) {
    return `${field.toLowerCase()}-${h % 10}`;
  }
  if (NAME.test(field) || /(username|owner|author|by)$/i.test(field)) {
    if (ctx.content === "stress") {
      return h % 3 === 0
        ? UNBROKEN.slice(0, 84)
        : `${words(h, 14)} ${words(h + 3, 4)}`.slice(0, 96);
    }
    return words(h, 2);
  }
  if (TEXT.test(field)) {
    if (ctx.content === "stress") {
      return `${words(h, 30)} ${LONG_TOKEN} ${words(h + 5, 30)}`;
    }
    return `${words(h, 9)}.`;
  }
  return ctx.content === "stress"
    ? `${words(h, 10)} ${UNBROKEN.slice(0, 40)}`
    : words(h, 2);
}

/**
 * Stress lists are long at the top (50 rows) and ordinary inside a row (3):
 * fifty rows of fifty is a page nobody has, and too large to measure.
 */
function listLength(ctx: MockContext, seed: string): number {
  if (ctx.content === "empty") return 0;
  const nested = seed.split(".").some((part) => /^\d+$/.test(part));
  return ctx.content === "stress" && !nested ? 50 : 3;
}

const pathKey = (info: { path: { prev: unknown; key: string | number } }) => {
  const parts: (string | number)[] = [];
  for (
    let at: { prev: unknown; key: string | number } | undefined = info.path;
    at;
    at = at.prev as typeof at
  ) {
    parts.unshift(at.key);
  }
  return parts.join(".");
};

/** Builds a value for a field of `type`, recursing into lists. */
function valueFor(
  type: GraphQLOutputType,
  field: string,
  seed: string,
  ctx: MockContext,
): unknown {
  const nonNull = isNonNullType(type);
  const inner = getNullableType(type);
  if (!nonNull && ctx.content === "empty" && !isListType(inner)) {
    return null;
  }
  if (isListType(inner)) {
    return Array.from({ length: listLength(ctx, seed) }, (_, i) =>
      valueFor(inner.ofType, field, `${seed}.${i}`, ctx),
    );
  }
  if (isEnumType(inner)) {
    const values = inner.getValues();
    return values[0]?.value;
  }
  if (isScalarType(inner)) {
    return scalarValue(inner.name, field, seed, ctx);
  }
  // Object, interface or union: an object the field resolver fills in.
  return { __seed: seed };
}

export function executeMock(
  body: {
    query: string;
    variables?: Record<string, unknown>;
    operationName?: string;
  },
  ctx: MockContext,
  overrides: Overrides,
): {
  data?: unknown;
  errors?: { message: string; path?: readonly (string | number)[] }[];
} {
  const s = schema();
  let document;
  try {
    document = parse(body.query);
  } catch (error) {
    return { errors: [{ message: `parse: ${(error as Error).message}` }] };
  }
  const invalid = validate(s, document);
  if (invalid.length > 0) {
    return {
      errors: invalid.map((e) => ({ message: `validate: ${e.message}` })),
    };
  }

  const fieldResolver: GraphQLFieldResolver<unknown, MockContext> = (
    source,
    args,
    context,
    info,
  ) => {
    const key = `${info.parentType.name}.${info.fieldName}`;
    const seed = pathKey(info);
    if (Object.prototype.hasOwnProperty.call(overrides, key)) {
      const override = overrides[key];
      const index = Number(
        seed
          .split(".")
          .filter((p) => /^\d+$/.test(p))
          .pop() ?? 0,
      );
      const value =
        typeof override === "function"
          ? (
              override as (
                c: MockContext,
                a: Record<string, unknown>,
                i: number,
              ) => unknown
            )(context, args, index)
          : override;
      return materialise(value, info.returnType, info.fieldName, seed, context);
    }
    const own = (source as Record<string, unknown> | null)?.[info.fieldName];
    if (own !== undefined) return own;
    return valueFor(info.returnType, info.fieldName, seed, context);
  };

  const typeResolver: GraphQLTypeResolver<unknown, MockContext> = (
    value,
    _context,
    _info,
    abstractType,
  ) => {
    const named = (value as { __typename?: string } | null)?.__typename;
    if (named) return named;
    const possible = s.getPossibleTypes(abstractType);
    return possible[0]?.name;
  };

  const result = execute({
    schema: s,
    document,
    variableValues: body.variables ?? {},
    operationName: body.operationName,
    contextValue: ctx,
    fieldResolver,
    typeResolver,
  }) as {
    data?: unknown;
    errors?: readonly {
      message: string;
      path?: readonly (string | number)[];
    }[];
  };
  return {
    data: result.data,
    ...(result.errors
      ? {
          errors: result.errors.map((e) => ({
            message: e.message,
            path: e.path,
          })),
        }
      : {}),
  };
}

/**
 * An override's value is used as given for scalars; a list given as a number
 * means "this many generated rows", and objects are filled in further by the
 * generator for any field they leave out.
 */
function materialise(
  value: unknown,
  type: GraphQLOutputType,
  field: string,
  seed: string,
  ctx: MockContext,
): unknown {
  const inner = getNullableType(type);
  if (isListType(inner) && typeof value === "number") {
    return Array.from({ length: value }, (_, i) =>
      valueFor(inner.ofType, field, `${seed}.${i}`, ctx),
    );
  }
  return value;
}

/** FR-003: every override must name a field the schema still has. */
export function checkOverrides(overrides: Overrides): string[] {
  const s = schema();
  const problems: string[] = [];
  for (const key of Object.keys(overrides)) {
    const [typeName, fieldName] = key.split(".");
    const type = s.getType(typeName);
    if (!type || !("getFields" in type)) {
      problems.push(`${key}: the schema has no type ${typeName}`);
      continue;
    }
    const fields = (
      type as { getFields(): Record<string, unknown> }
    ).getFields();
    if (!fields[fieldName]) {
      problems.push(`${key}: ${typeName} has no field ${fieldName}`);
    }
  }
  return problems;
}
