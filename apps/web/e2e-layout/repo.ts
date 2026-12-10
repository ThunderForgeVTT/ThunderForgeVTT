import { existsSync } from "node:fs";
import path from "node:path";

/**
 * The repository root, found from the working directory. These files load as
 * CommonJS under Playwright and as ES modules under node scripts, so neither
 * `__dirname` nor `import.meta` works in both.
 */
export function repoRoot(): string {
  for (let at = process.cwd(); ; at = path.dirname(at)) {
    if (existsSync(path.join(at, "pnpm-workspace.yaml"))) return at;
    if (path.dirname(at) === at)
      throw new Error("no pnpm-workspace.yaml above the working directory");
  }
}
