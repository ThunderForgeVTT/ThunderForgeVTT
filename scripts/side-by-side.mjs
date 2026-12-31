#!/usr/bin/env node
// Runs named lanes of commands at the same time, for `scripts/ci.sh`:
//
//   node scripts/side-by-side.mjs --lane rust 'make lint' 'cargo test' \
//     --lane web 'pnpm typecheck'
//
// A lane's commands run in order. The first command to fail stops every lane,
// and its exit status is this script's. Each line of output carries its lane's
// name, and each command reports how long it took.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const lanes = [];
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--lane") lanes.push({ name: args[++i], commands: [] });
  else if (lanes.length) lanes.at(-1).commands.push(args[i]);
  else lanes.push({ name: undefined, commands: [] });
}
if (!lanes.length || lanes.some((l) => !l.name || !l.commands.length)) {
  console.error(
    "usage: side-by-side.mjs --lane <name> <command>... [--lane ...]",
  );
  process.exit(2);
}

const running = new Set();
let status = 0;

/** Stops every lane; the first caller's status is the one reported. */
function stop(code) {
  if (status) return;
  status = code;
  for (const child of running) {
    try {
      // The whole group: a command is a shell with children of its own.
      process.kill(-child.pid, "SIGTERM");
    } catch {
      // Already gone.
    }
  }
}
process.on("SIGINT", () => stop(130));
process.on("SIGTERM", () => stop(143));

function run(lane, command) {
  return new Promise((done) => {
    const say = (line) => console.log(`[${lane}] ${line}`);
    const started = Date.now();
    say(`$ ${command}`);
    const child = spawn("bash", ["-euo", "pipefail", "-c", command], {
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
    });
    running.add(child);
    for (const stream of [child.stdout, child.stderr])
      createInterface({ input: stream }).on("line", say);
    child.on("error", (error) => {
      say(error.message);
      running.delete(child);
      stop(1);
      done();
    });
    child.on("close", (code, signal) => {
      running.delete(child);
      const seconds = Math.round((Date.now() - started) / 1000);
      if (code === 0) say(`done in ${seconds}s: ${command}`);
      else {
        say(
          `${status ? "stopped" : "FAILED"} (${signal ?? code}) after ${seconds}s: ${command}`,
        );
        stop(code || 1);
      }
      done();
    });
  });
}

await Promise.all(
  lanes.map(async ({ name, commands }) => {
    for (const command of commands) {
      if (status) return;
      await run(name, command);
    }
  }),
);
process.exit(status);
