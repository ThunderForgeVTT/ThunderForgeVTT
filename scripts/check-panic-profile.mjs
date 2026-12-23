#!/usr/bin/env node
/**
 * Spec 127 (research R8): the server's release build unwinds.
 *
 * With `panic = "abort"`, any panic anywhere (one request's bad input, one
 * socket, one background pass) ends the whole process and every table with
 * it. The server unwinds instead, and `resilience::panic` contains each
 * panic to its request, socket or loop pass. This check refuses the profile
 * flipping back, in the commit that flips it.
 *
 * It also refuses a shipped build naming the test-only `panic-probe`
 * feature (routes and fields that panic on purpose, for
 * `pnpm resilience:probe`): the `Dockerfile`, the `Makefile` and
 * `scripts/ci.sh` must never enable it.
 *
 * The wasm engine is unaffected: its target aborts by default and cargo
 * passes `-C panic=` only for an abort profile.
 */
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The `[profile.release]` table's lines, comments dropped. */
function releaseProfile(toml) {
  const lines = toml.split("\n");
  const out = [];
  let inside = false;
  for (const raw of lines) {
    const line = raw.replace(/#.*$/, "").trim();
    if (line.startsWith("[")) {
      inside = line === "[profile.release]";
      continue;
    }
    if (inside && line) out.push(line);
  }
  return out;
}

/** Every problem under `root`, as sentences. */
export function panicProfileProblems(root) {
  const problems = [];
  const cargo = path.join(root, "Cargo.toml");
  if (existsSync(cargo)) {
    for (const line of releaseProfile(readFileSync(cargo, "utf8"))) {
      const m = line.match(/^panic\s*=\s*["']([^"']+)["']/);
      if (m && m[1] !== "unwind") {
        problems.push(
          `Cargo.toml: [profile.release] panic = "${m[1]}": the server must unwind so a panic ends one request, not the process (spec 127).`,
        );
      }
    }
  }
  for (const file of ["Dockerfile", "Makefile", "scripts/ci.sh"]) {
    const full = path.join(root, file);
    if (!existsSync(full)) continue;
    readFileSync(full, "utf8")
      .split("\n")
      .forEach((line, i) => {
        if (line.includes("panic-probe")) {
          problems.push(
            `${file}:${i + 1}: names the test-only panic-probe feature; no shipped build may enable it (spec 127).`,
          );
        }
      });
  }
  return problems;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const problems = panicProfileProblems(root);
  for (const p of problems) process.stdout.write(`${p}\n`);
  if (problems.length > 0) process.exit(1);
  process.stdout.write("release profile unwinds; no shipped build names panic-probe\n");
}
