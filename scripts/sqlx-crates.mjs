// Spec 109: the workspace packages that depend on sqlx, the ones whose
// checked queries `.sqlx/` holds metadata for.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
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
  const out = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "--", "*.rs"], { cwd: dir, encoding: "utf8" });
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

/** The checkout's test database URL, from its e2e stack. */
/** An exported TEST_DATABASE_URL wins, so a worktree without a stack of its
 * own (an area agent's) can use another checkout's. */
export function testDatabaseUrl(root) {
  if (process.env.TEST_DATABASE_URL) return process.env.TEST_DATABASE_URL;
  const env = execFileSync("node", ["scripts/e2e/stack.mjs", "env"], { cwd: root, encoding: "utf8" });
  const url = /TEST_DATABASE_URL=['"]?([^'"\n]+)/.exec(env)?.[1];
  if (!url) throw new Error("no TEST_DATABASE_URL: start the checkout's stack with `make e2e-stacks`");
  return url;
}

/** A database name unique to this checkout. */
export function checkoutDatabaseName(root, prefix) {
  return `${prefix}_${createHash("sha1").update(root).digest("hex").slice(0, 8)}`;
}

const psql = (url, args) =>
  execFileSync("psql", ["-X", "-q", "-v", "ON_ERROR_STOP=1", url, ...args], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });

/** Drop `name` (beside the test database) if it exists. */
export function dropDatabase(testUrl, name) {
  const admin = new URL(testUrl);
  admin.pathname = "/postgres";
  psql(admin.href, ["-c", `DROP DATABASE IF EXISTS ${name} WITH (FORCE)`]);
}

/** The migrations in version order, and a hash of their contents. */
function migrationSet(root) {
  const dir = join(root, "crates/thunderforge-server/migrations");
  const ups = readdirSync(dir)
    .filter((f) => f.endsWith(".sql") && !f.endsWith(".down.sql"))
    .sort((a, b) => {
      const [va, vb] = [BigInt(a.split("_")[0]), BigInt(b.split("_")[0])];
      return va < vb ? -1 : va > vb ? 1 : 0;
    });
  const hash = createHash("sha1");
  for (const f of ups) hash.update(f).update(readFileSync(join(dir, f)));
  return { dir, ups, hash: hash.digest("hex").slice(0, 16) };
}

/**
 * Create `name` beside the test database and apply every migration in
 * version order with psql, so it never depends on the code being compiled.
 * Returns its URL and the number of migrations applied.
 */
export function freshMigratedDatabase(root, testUrl, name) {
  dropDatabase(testUrl, name);
  const admin = new URL(testUrl);
  admin.pathname = "/postgres";
  psql(admin.href, ["-c", `CREATE DATABASE ${name}`]);
  const url = new URL(testUrl);
  url.pathname = `/${name}`;
  const { dir, ups, hash } = migrationSet(root);
  for (const f of ups) psql(url.href, ["-1", "-f", join(dir, f)]);
  psql(admin.href, ["-c", `COMMENT ON DATABASE ${name} IS 'migrations ${hash}'`]);
  return { url: url.href, migrations: ups.length, rebuilt: true };
}

/**
 * `freshMigratedDatabase`, but only when the migrations changed since it was
 * last built (the hash lives in the database's comment). Rebuilding drops
 * the database, which breaks every compile using it at that moment, so a
 * second shell sourcing the environment must not do it for nothing.
 */
export function migratedDatabase(root, testUrl, name) {
  const admin = new URL(testUrl);
  admin.pathname = "/postgres";
  const comment = psql(admin.href, [
    "-At",
    "-c",
    `SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = '${name}'`,
  ]).trim();
  const { ups, hash } = migrationSet(root);
  if (comment === `migrations ${hash}`) {
    const url = new URL(testUrl);
    url.pathname = `/${name}`;
    return { url: url.href, migrations: ups.length, rebuilt: false };
  }
  return freshMigratedDatabase(root, testUrl, name);
}
