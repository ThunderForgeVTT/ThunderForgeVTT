#!/usr/bin/env node
// Spec 109 (T005, SC-004): the schema of a database, without the two
// migration bookkeeping tables, so a database built by Diesel's migrations
// and one built by the sqlx migrator can be compared line for line.
//
//   node scripts/sqlx-schema-dump.mjs <database-url> <out-file>
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";

const [url, out] = process.argv.slice(2);
if (!url || !out) {
  console.error("usage: sqlx-schema-dump.mjs <database-url> <out-file>");
  process.exit(2);
}
const args = [
  "--schema-only",
  "--no-owner",
  "--no-privileges",
  "--exclude-table=__diesel_schema_migrations",
  "--exclude-table=_sqlx_migrations",
];
const options = { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 };

// pg_dump refuses a server newer than itself, and the stacks run a newer
// Postgres than most machines install. Then run the server's own pg_dump,
// in the container publishing the URL's port, against its own socket.
function dumpSchema() {
  try {
    return execFileSync("pg_dump", [...args, url], { ...options, stdio: ["ignore", "pipe", "pipe"] });
  } catch (err) {
    if (!String(err.stderr).includes("server version mismatch")) throw err;
  }
  const parsed = new URL(url);
  const container = execFileSync(
    "docker",
    ["ps", "--filter", `publish=${parsed.port || 5432}`, "--format", "{{.Names}}"],
    options,
  ).trim().split("\n")[0];
  if (!container) throw new Error(`no container publishes port ${parsed.port}`);
  const database = decodeURIComponent(parsed.pathname.slice(1));
  const user = decodeURIComponent(parsed.username || "postgres");
  return execFileSync("docker", ["exec", container, "pg_dump", ...args, "-U", user, database], options);
}
const dump = dumpSchema();
// Drop what differs between two dumps of the same schema: the dump's own
// header comments and pg_dump's per-run restrict key.
const stable = dump
  .split("\n")
  .filter((line) => !line.startsWith("-- Dumped "))
  .filter((line) => !/^\\(un)?restrict /.test(line))
  .join("\n");
writeFileSync(out, stable);
console.log(`schema of ${url.replace(/\/\/[^@]*@/, "//…@")} → ${out}`);
