import ts from "typescript";

/**
 * Spec 104 FR-002 (US4): every path the app routes, read from its route tree
 * with the TypeScript compiler, so the layout suite's coverage table cannot
 * quietly fall behind the app.
 */
export interface ParsedRoute {
  /** The full path, a child's joined onto its parent's. */
  path: string;
  /** 1-based line of the `<Route>` in the source. */
  line: number;
  /**
   * `page`: renders something of its own.
   * `redirect`: its element is a `<Navigate>` and nothing else.
   * `stream-child`: `element={null}`, a section of its parent's page.
   * `dynamic`: its path is an expression, not a string (a `.map` over a
   *   list); `path` is the parent's path followed by `/*`.
   */
  kind: "page" | "redirect" | "stream-child" | "dynamic";
  /** The enclosing route's full path, for children. */
  parent?: string;
}

const join = (parent: string | undefined, path: string) => {
  if (path.startsWith("/") || parent === undefined) return path;
  return `${parent.replace(/\/$/, "")}/${path}`;
};

function tagName(node: ts.Node): string | undefined {
  if (ts.isJsxElement(node)) return node.openingElement.tagName.getText();
  if (ts.isJsxSelfClosingElement(node)) return node.tagName.getText();
  return undefined;
}

function attributes(node: ts.JsxElement | ts.JsxSelfClosingElement) {
  const opening = ts.isJsxElement(node) ? node.openingElement : node;
  const found = new Map<string, ts.JsxAttribute>();
  for (const attribute of opening.attributes.properties) {
    if (ts.isJsxAttribute(attribute)) {
      found.set(attribute.name.getText(), attribute);
    }
  }
  return found;
}

const expressionOf = (attribute: ts.JsxAttribute | undefined) => {
  const init = attribute?.initializer;
  if (!init) return undefined;
  if (ts.isStringLiteral(init)) return init;
  if (ts.isJsxExpression(init)) return init.expression;
  return undefined;
};

function kindOf(
  node: ts.JsxElement | ts.JsxSelfClosingElement,
): ParsedRoute["kind"] {
  const element = expressionOf(attributes(node).get("element"));
  if (element && element.kind === ts.SyntaxKind.NullKeyword) {
    return "stream-child";
  }
  if (element && tagName(element) === "Navigate") return "redirect";
  return "page";
}

/** Every `<Route path>` in `source` (a `.tsx` file's text). */
export function parseRoutes(source: string, fileName = "AppRoutes.tsx") {
  const file = ts.createSourceFile(
    fileName,
    source,
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TSX,
  );
  const found: ParsedRoute[] = [];
  const line = (node: ts.Node) =>
    file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1;

  const visit = (node: ts.Node, parent: string | undefined): void => {
    if (
      (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node)) &&
      tagName(node) === "Route"
    ) {
      const path = expressionOf(attributes(node).get("path"));
      let own = parent;
      if (path && ts.isStringLiteralLike(path)) {
        own = join(parent, path.text);
        found.push({
          path: own,
          line: line(node),
          kind: kindOf(node),
          ...(parent !== undefined && !path.text.startsWith("/")
            ? { parent }
            : {}),
        });
      } else if (path) {
        found.push({
          path: `${parent ?? ""}/*`,
          line: line(node),
          kind: "dynamic",
          ...(parent !== undefined ? { parent } : {}),
        });
      }
      ts.forEachChild(node, (child) => visit(child, own));
      return;
    }
    ts.forEachChild(node, (child) => visit(child, parent));
  };
  visit(file, undefined);
  return found;
}
