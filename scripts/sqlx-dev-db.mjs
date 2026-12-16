#!/usr/bin/env node
// Spec 109: a migrated database for the query macros to check against while
// you iterate, so a new query compiles before `make sqlx-prepare` writes its
// metadata. Per checkout, beside the test database, and never the test
// database itself (the test harness refuses a DATABASE_URL naming it).
//
//   eval "$(node scripts/sqlx-dev-db.mjs)"   # (re)builds it, prints the env
//   cargo test -p thunderforge-server …      # macros check online
//
// Rebuilds only when the migrations changed, so sourcing it again is safe. Prints shell `export` lines on stdout.
import { resolve } from "node:path";
import { checkoutDatabaseName, migratedDatabase, testDatabaseUrl } from "./sqlx-crates.mjs";

const root = resolve(import.meta.dirname, "..");
const testUrl = testDatabaseUrl(root);
const { url, migrations, rebuilt } = migratedDatabase(
  root,
  testUrl,
  checkoutDatabaseName(root, "thunderforge_sqlx_dev"),
);
console.error(`sqlx-dev-db: ${rebuilt ? "migrated" : "current"} (${migrations} migrations)`);
console.log(`export SQLX_OFFLINE=false DATABASE_URL='${url}' TEST_DATABASE_URL='${testUrl}'`);
