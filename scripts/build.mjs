#!/usr/bin/env node

import {
  ROOT_DIR,
  ensureCombatBuild,
  ensureDiceBuild,
  engineProfile,
  ensureEngineBuild,
  ensurePdfBuild,
  buildSheetReaders,
  log,
  parseArgs,
  runCommand,
  terminateChildren,
} from "./shared.mjs";

async function run() {
  const args = parseArgs(process.argv.slice(2), { allowOnlyWasm: true });

  process.on("SIGINT", () => {
    void terminateChildren("SIGINT").then(() => process.exit(0));
  });

  process.on("SIGTERM", () => {
    void terminateChildren("SIGTERM").then(() => process.exit(0));
  });

  // Release only where CI=true (CI, and the Dockerfile, which sets it): a
  // local build is a check that things compile, and a release engine is
  // minutes of wasm-opt for it. ENGINE_PROFILE still overrides either way.
  await ensureEngineBuild({
    force: args.force,
    profile: engineProfile(process.env.CI === "true" ? "release" : "dev"),
  });
  // The dice (the demo's in-page backend rolls with them, spec 074) go before
  // the rest and alone: the first release build fetches wasm-pack's wasm-opt,
  // which must not be fetched twice at once.
  await ensureDiceBuild({ force: args.force });
  // The web and the demo import these the way they import the engine, so they
  // exist before any frontend is built: the PDF and sheet readers, and the
  // fight rules (spec 079). Side by side: cargo takes turns on target/, and
  // the wasm-opt passes, one core each and most of the time, overlap.
  await Promise.all([
    ensurePdfBuild({ force: args.force }),
    buildSheetReaders({ force: args.force }),
    ensureCombatBuild({ force: args.force }),
  ]);

  if (args.onlyWasm) {
    log("build", "--only-wasm set, skipping frontend/backend builds.");
    return;
  }

  log("build", "Building frontend...");
  await runCommand("pnpm -F @thunderforge/web run build", {
    name: "frontend build",
    cwd: ROOT_DIR,
    prefix: "frontend",
  });

  log("build", "Building backend...");
  await runCommand("cargo build -p thunderforge", {
    name: "backend build",
    cwd: ROOT_DIR,
    prefix: "backend",
  });

  log("build", "Build completed.");
}

run().catch(async (err) => {
  log("build", `${err.stack ?? err.message}`, process.stderr);
  await terminateChildren("SIGTERM");
  process.exit(1);
});
