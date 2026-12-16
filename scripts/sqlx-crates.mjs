// Spec 109: the workspace packages that depend on sqlx, the ones whose
// checked queries `.sqlx/` holds metadata for.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";

export function sqlxPackages(root) {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
      cwd: root,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    }),
  );
  return meta.packages
    .filter((p) => p.dependencies.some((d) => d.name === "sqlx"))
    .map((p) => ({ name: p.name, dir: dirname(p.manifest_path) }));
}

/** Every `.rs` file under a package's directory, `target/` excluded. */
export function rustFiles(dir) {
  const out = execFileSync("git", ["ls-files", "--", "*.rs"], { cwd: dir, encoding: "utf8" });
  return out
    .split("\n")
    .filter(Boolean)
    .map((f) => join(dir, f));
}

/** Text with every run of whitespace removed and `\"`/`\\` unescaped, so a
 * query's text can be found in the source it was written in. */
export function squash(text) {
  return text.replace(/\\(["\\])/g, "$1").replace(/\s+/g, "");
}

export function sourcesOf(packages) {
  return packages.flatMap((p) => rustFiles(p.dir).map((f) => readFileSync(f, "utf8")));
}
