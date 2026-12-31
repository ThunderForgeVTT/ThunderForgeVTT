#!/usr/bin/env node
/**
 * One command for "is this repository tidy" — formatting and lint, both
 * languages, from anywhere.
 *
 * # Why this exists
 *
 * The four checks below live in three directories and two toolchains, and
 * before this they were four separate invocations nobody ran in the same
 * sitting. The root `format` script came closest and could not fail: it
 * joined its steps with `;`, so a failing prettier was followed by a `cargo
 * fmt` that rewrote files and returned zero, and the whole thing reported
 * success. A gate that cannot fail is not a gate.
 *
 * Every step runs even when an earlier one fails, and the summary at the end
 * lists all of them. Stopping at the first failure means finding out about
 * the next one only after fixing this one, which is how a tidy-up turns into
 * an afternoon.
 *
 * # `--fix`
 *
 * Without it, nothing is written and the exit code answers the question.
 * With it, the two formatters and eslint rewrite what they can, and the
 * summary says what was changed. Kept behind a flag because a check that
 * silently edits the working tree is a check you stop trusting.
 *
 * # Scope
 *
 * Deliberately *not* the test suites. Those take minutes, need a database
 * and a dev server, and answer a different question.
 *
 * # Cost, and what the hooks make of it
 *
 * This was written expecting to be cheap enough to run before every commit.
 * Measured, it is two things rather than one. rustfmt, prettier, the node
 * checkers and the file-length script read files and exit — a few seconds
 * together, and that number does not move. clippy, eslint and the compiled
 * checks are sub-second on a warm tree and minutes after a rebase or a change
 * to a widely-included header.
 *
 * So `.hooks/pre-commit` runs the flat-cost seven by id and `.hooks/pre-push`
 * runs them all. The point of the split is not that the compiled checks
 * matter less; it is that a hook with an unbounded worst case teaches people
 * to pass `--no-verify`, and a gate that is routinely bypassed gates nothing.
 */

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { fileURLToPath } from "node:url";
import path from "node:path";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const fix = process.argv.includes("--fix");

/**
 * `--only=<id>,<id>` runs a subset, by the `id` on each step below.
 *
 * This exists so the git hooks in `.hooks/` can select from *this* list
 * rather than restating the commands. A hook holding its own copy of
 * `cargo fmt --all --check` is a second gate that drifts from the first, and
 * the drift is silent: both keep passing, they just stop checking the same
 * thing. The hooks name ids; the commands live here only.
 */
const onlyArg = process.argv.find((arg) => arg.startsWith("--only="));
const only = onlyArg
  ? onlyArg.slice("--only=".length).split(",").filter(Boolean)
  : null;

/**
 * `--skip=<id>,<id>` runs everything else. For `scripts/ci.sh`, whose
 * `make lint-host lint-wasm` runs the two clippy checks again with more targets and
 * `-D warnings`: compiling the workspace twice proved nothing more.
 */
const skipArg = process.argv.find((arg) => arg.startsWith("--skip="));
const skip = skipArg
  ? skipArg.slice("--skip=".length).split(",").filter(Boolean)
  : [];

/**
 * One check. `cwd` is relative to the repo root so this works from anywhere,
 * which matters: `cargo test` from `apps/web` cannot find the root `.env`,
 * and the same class of mistake is easy to make here.
 */
const steps = [
  {
    id: "rust-fmt",
    name: "rust format",
    cwd: ".",
    command: fix
      ? ["cargo", "fmt", "--all"]
      : ["cargo", "fmt", "--all", "--check"],
  },
  {
    id: "rust-lint",
    compiles: true,
    name: "rust lint",
    cwd: ".",
    // `--all-targets` includes tests and benches, which is where lint debt
    // hides — code nobody reads until it fails to compile. The engine crate
    // is excluded for the same reason the test command excludes it: bevy is
    // taken with no windowing backend, so it cannot build for the host.
    command: [
      "cargo",
      "clippy",
      "--workspace",
      "--exclude",
      "thunderforge-engine",
      "--all-targets",
    ],
  },
  {
    // The engine is excluded above because bevy is taken with no windowing
    // backend and cannot build for the host — which left the crate with no
    // lint gate at all, and 11 warnings nobody had seen. It builds fine for
    // the target it actually ships to: `wasm-pack` produces
    // wasm32-unknown-unknown, so any environment that can build the engine
    // can lint it here. `--lib` rather than `--all-targets` because the unit
    // tests are host tests and are covered by the workspace run above.
    id: "engine-lint",
    compiles: true,
    name: "engine lint (wasm)",
    cwd: ".",
    command: [
      "cargo",
      "clippy",
      "-p",
      "thunderforge-engine",
      "--target",
      "wasm32-unknown-unknown",
      "--lib",
    ],
  },
  {
    id: "web-fmt",
    name: "web format",
    cwd: "apps/web",
    // The project's own glob, from `apps/web`'s `format` script. It excludes
    // e2e; widening it is a decision to make deliberately, not inside a
    // convenience wrapper.
    command: [
      "pnpm",
      "exec",
      "prettier",
      fix ? "--write" : "--check",
      "{index.html,vite.config.mts,eslint.config.mjs,.prettierrc.json,src/**/*.{ts,tsx,scss},scripts/**/*.mjs}",
    ],
  },
  {
    // Spec 104 US8: the primitives left `apps/web/src`, and so the two steps
    // either side of this one; these keep them formatted and linted where
    // they live now.
    id: "ui-fmt",
    name: "ui format",
    cwd: "packages/ui",
    command: fix
      ? [
          "pnpm",
          "exec",
          "prettier",
          "--write",
          "{src,harness}/**/*.{ts,tsx,css,html}",
          "*.{ts,mjs,json}",
        ]
      : ["pnpm", "run", "format"],
  },
  {
    id: "ui-lint",
    name: "ui lint",
    cwd: "packages/ui",
    command: fix
      ? ["pnpm", "exec", "eslint", ".", "--fix"]
      : ["pnpm", "exec", "eslint", ".", "--max-warnings=0"],
  },
  {
    id: "web-lint",
    name: "web lint",
    cwd: "apps/web",
    command: fix
      ? ["pnpm", "exec", "eslint", ".", "--ext", ".ts,.tsx", "--fix"]
      : [
          "pnpm",
          "exec",
          "eslint",
          ".",
          "--ext",
          ".ts,.tsx",
          "--max-warnings=0",
          // Some 1,500 files, split over four workers: 54 s down to 16 s.
          "--concurrency=4",
        ],
  },
  {
    // Playtest 2026-09-10 P8. The hero factory is a package of its own, which
    // no web check reaches: its types and its tests would otherwise run only
    // when someone remembered to. Both together take about a second.
    //
    // Not affected by `--fix`: a failing hero test is a drawing to look at.
    id: "heroes",
    name: "heroes package",
    cwd: "packages/heroes",
    command: ["pnpm", "run", "check"],
  },
  {
    // Spec 044 T036. The hero builder library is a package of its own for the
    // same reason, and its check carries contract B1: the guard that fails if
    // the builder names a catalogue key instead of reading it. Its behaviour is
    // proved by `pnpm -F @thunderforge/hero-builder-app test:e2e`, which needs
    // a browser and so is not a verify step.
    id: "hero-builder",
    name: "hero builder package",
    cwd: "packages/hero-builder",
    command: ["pnpm", "run", "check"],
  },
  {
    // Spec 029 T064. The TypeScript SDK types are generated from the Rust
    // types by ts-rs, and a generated file that has drifted from its source
    // is worse than no generated file: the compiler goes on cheerfully
    // checking callers against a contract the engine no longer speaks, which
    // is precisely the silent-drift failure the typed SDK exists to retire.
    //
    // `--fix` regenerates; a plain run only reports, so the gate cannot
    // quietly rewrite the tree it is meant to be checking. The check exports
    // into a temporary directory and compares, never into `apps/web/src`:
    // this runs from the pre-push hook, often beside a live e2e run, and a
    // write there makes Vite full-reload every page under test.
    id: "sdk",
    compiles: true,
    name: "sdk bindings",
    cwd: ".",
    command: fix
      ? ["pnpm", "run", "sdk:bindings"]
      : ["pnpm", "run", "sdk:check"],
  },
  {
    // Spec 032 FR-029. A system pack declares what it contributes and
    // nothing lists it — a property a behavioural test cannot catch eroding,
    // because a hand-maintained registry passes every test it has right up
    // until the eighth system costs as much to add as the first.
    //
    // Not affected by `--fix`: a violation is shared code that has learned a
    // system's name, and moving that knowledge back into the pack needs a
    // person.
    id: "registry",
    name: "system registry",
    cwd: ".",
    command: ["node", "./scripts/check-system-registry.mjs"],
  },
  {
    // Spec 030 T076. FR-039 says the interaction plugin owns no effect, and
    // that is a claim a behavioural test cannot catch eroding until something
    // has already broken. This catches it in the diff.
    //
    // Not affected by `--fix`: there is nothing mechanical to rewrite. A
    // violation is either an effect that belongs in a contributor or a word in
    // a comment, and both need a person.
    id: "seam",
    name: "interaction seam",
    cwd: ".",
    command: ["node", "./scripts/check-interaction-seam.mjs"],
  },
  {
    // Spec 032 SC-010: a pack author works from the published contract alone,
    // and that contract has zero references to documents that do not exist.
    // The tree moves under a document that is written once, and a dead link
    // sends an author to read something that is not there — with no way to
    // tell whether it was renamed or never written.
    //
    // Not affected by `--fix`: the choice between correcting a link and
    // writing the document it promises is not one a script can make.
    id: "packdocs",
    name: "pack contracts",
    cwd: ".",
    command: ["node", "./scripts/check-pack-docs.mjs"],
  },
  {
    // Spec 033 SC-003: a new ability type for one game system costs zero
    // changes to files shared with other systems. The comfortable way to make
    // a type work is to teach shared code about it, and that works perfectly
    // until the next system ships — which is why this is a check rather than a
    // convention, and why the ids come from the packs rather than from a list
    // here that would go stale.
    //
    // Not affected by `--fix`: a violation is shared code that has learned one
    // ruleset's vocabulary, and moving that knowledge back into the pack needs
    // a person.
    id: "abilityvocab",
    name: "ability vocabulary",
    cwd: ".",
    command: ["node", "./scripts/check-ability-vocabulary.mjs"],
  },
  {
    // The web speaks to the server in hand-written query strings, so a field
    // renamed in Rust compiled, passed every Rust test and broke a button.
    // This half prints the merged schema and holds `apps/thunderforge/schema.graphql`
    // to it, so the operations check below reads the server as it is and a
    // schema change is a line in the review diff.
    //
    // Compiled, so it belongs with clippy on push, not on commit. `--fix`
    // rewrites the file — it is generated, like the sdk bindings.
    id: "graphql-schema",
    compiles: true,
    name: "graphql schema",
    cwd: ".",
    command: fix
      ? ["node", "./scripts/check-graphql-contract.mjs", "--schema", "--fix"]
      : ["node", "./scripts/check-graphql-contract.mjs", "--schema"],
  },
  {
    // Every operation `apps/web` and the packs' web code send, validated
    // against that schema with graphql-js. Reads files and exits, so it runs
    // on commit too.
    //
    // Not affected by `--fix`: an invalid call site is a choice between
    // changing the caller and changing the server.
    id: "graphql-ops",
    name: "graphql operations",
    cwd: ".",
    command: ["node", "./scripts/check-graphql-contract.mjs"],
  },
  {
    // Spec 127 (FR-001): the server's release profile unwinds, so a panic is
    // contained in its request, socket or loop instead of aborting the
    // process, and no shipped build carries the `panic-probe` feature (routes
    // that panic on purpose). Reads three files; runs on every commit.
    id: "panic-profile",
    name: "panic profile",
    cwd: ".",
    command: ["node", "./scripts/check-panic-profile.mjs"],
  },
  {
    // The file-level counterpart to clippy's per-function length cap. Wired
    // in on 2026-09-05, once the backlog it would otherwise have failed on
    // reached zero — a gate that is red on `main` the day it lands teaches
    // everyone to bypass it, which is exactly what happened to `make lint`
    // before it was split by target.
    //
    // TypeScript joined on 2026-10-12 with a backlog of eleven files, carried
    // as owed splits until the last of them came under the limit the same
    // day; it now holds TypeScript to the same cap as Rust, with no backlog.
    //
    // Cheap: `git ls-files` plus a `wc -l` each, so it belongs in the class
    // that runs on every commit rather than on push.
    //
    // Not affected by `--fix`: where a 1000-line file's seam falls is a
    // judgement about what the halves are called, and no script has it.
    id: "filelength",
    name: "file length",
    cwd: ".",
    command: ["./scripts/check-file-length.sh"],
  },
  {
    // Spec 060, FR-013. Principle VI says a change is proven by its feature's
    // slice, and a slice is only as good as its list: a spec committed without
    // an owner is a spec no slice run ever executes, and nothing says so,
    // because the full suite still runs it. This fails on that orphan, on an
    // entry or glob that stopped matching after a rename, and on a slice
    // script in `package.json` that drifted from its name.
    //
    // Reads a few JSON files and `git ls-files`, so it runs on every commit.
    // `--fix` rewrites only the slice scripts; which slice a spec belongs to
    // is a judgement about the feature, and no script has it.
    id: "e2e-slices",
    name: "e2e slices",
    cwd: ".",
    command: fix
      ? ["node", "./scripts/check-e2e-slices.mjs", "--fix"]
      : ["node", "./scripts/check-e2e-slices.mjs"],
  },
  {
    // Spec 065, FR-007 to FR-009. Binaries in `apps/`, Rust libraries in
    // `crates/`, game systems in `packs/systems/<id>/`, and no app importing
    // from another. Four crates once sat under a root `src/` because that is
    // where the first one was put; this refuses the next one in the commit
    // that adds it.
    //
    // Reads the workspace manifests and the apps' tracked sources, so it runs
    // on every commit. Not affected by `--fix`: where a crate belongs is a
    // judgement about what it is.
    id: "layout",
    name: "repository layout",
    cwd: ".",
    command: ["node", "./scripts/check-layout.mjs"],
  },
  {
    // Spec 104 T049. The layout suite's measuring rules; its route table
    // against `AppRoutes.tsx` (a page added without a layout entry, covered
    // or excluded with a reason, fails here, naming the file and line); and
    // its GraphQL mock against every operation the app sends (T012). Plain
    // Node, no browser, about three seconds; the screens themselves are
    // `pnpm e2e:layout`. Not affected by `--fix`: where a page renders from is
    // a judgement.
    id: "layout-fit",
    name: "layout fit rules and routes",
    cwd: ".",
    command: [
      "node",
      "--test",
      "packages/layout-fit/src/*.test.ts",
      "apps/web/e2e-layout/routes.test.ts",
      "apps/web/e2e-layout/mock/fixtures.test.ts",
    ],
  },
  {
    // Spec 107 T007. The e2e MCP client's own helpers (PKCE against RFC
    // 7636); plain Node, under a second.
    id: "e2e-fixtures",
    name: "e2e fixture helpers",
    cwd: ".",
    command: ["node", "--test", "apps/web/e2e/fixtures/*.test.ts"],
  },
  {
    // Spec 066, FR-005. A pack is `system.json` and at most a server crate, a
    // web half the host can find something in, seed content, a README and
    // data its own crate reads. Seven packs once carried an engine crate
    // nothing loaded and five a web package nothing mounted, each copied from
    // the pack before; this refuses the shape in the commit that adds it.
    //
    // Reads `git ls-files` and a handful of manifests, so it runs on every
    // commit. Not affected by `--fix`: what a stray directory should become
    // is a judgement about what it was for.
    id: "packs",
    name: "system pack shape",
    cwd: ".",
    command: ["node", "./scripts/check-packs.mjs"],
  },
];

// An unknown id is a failure, not an empty run: a hook whose step was renamed
// must say so rather than quietly gating on nothing.
for (const [flag, ids] of [
  ["--only", only ?? []],
  ["--skip", skip],
]) {
  const known = new Set(steps.map((step) => step.id));
  const unknown = ids.filter((id) => !known.has(id));
  if (unknown.length > 0) {
    process.stdout.write(
      `unknown ${flag} id(s): ${unknown.join(", ")}\nknown: ${[...known].join(", ")}\n`,
    );
    process.exit(2);
  }
}

const selected = steps.filter(
  (step) => (!only || only.includes(step.id)) && !skip.includes(step.id),
);

/**
 * A full run remembers the tree it passed, and the next full run on the same
 * tree says so instead of repeating every check (~4.5 minutes, most of it
 * compiling). The usual case is verifying by hand and then pushing: the
 * pre-push hook ran everything a second time on identical files.
 *
 * The key is the committed tree, every uncommitted change and every untracked
 * file that is not ignored, plus the toolchain versions, so any edit, a new
 * file or a toolchain update means a real run. Only a full, passing run with
 * no `--fix` writes it; `--only` and `--skip` subsets and failures never do.
 * The stamp lives in this worktree's git dir, so it never travels. `--force`
 * (or VERIFY_FORCE=1) runs everything regardless.
 */
const full = !only && skip.length === 0 && !fix;
const force =
  process.argv.includes("--force") || process.env.VERIFY_FORCE === "1";
const git = (...args) =>
  spawnSync("git", args, { cwd: repoRoot, encoding: "buffer" });
const stampPath = full
  ? path.resolve(
      repoRoot,
      git("rev-parse", "--git-path", "verify-pass").stdout.toString().trim(),
    )
  : null;

function treeKey() {
  const hash = createHash("sha256");
  const head = git("rev-parse", "HEAD^{tree}");
  if (head.status !== 0) return null;
  hash.update(head.stdout);
  hash.update(git("diff", "HEAD", "--binary").stdout);
  const untracked = git(
    "ls-files",
    "--others",
    "--exclude-standard",
    "-z",
  ).stdout.toString();
  for (const file of untracked.split("\0").filter(Boolean).sort()) {
    hash.update(`\0${file}\0`);
    try {
      hash.update(readFileSync(path.join(repoRoot, file)));
    } catch {
      hash.update("unreadable");
    }
  }
  for (const [tool, flag] of [
    ["rustc", "-V"],
    ["node", "-v"],
    ["pnpm", "-v"],
  ]) {
    hash.update(spawnSync(tool, [flag], { encoding: "buffer" }).stdout ?? "");
  }
  return hash.digest("hex");
}

const key = full ? treeKey() : null;
if (full && !force && key && existsSync(stampPath)) {
  const [stamped, when] = readFileSync(stampPath, "utf8").trim().split(" ");
  if (stamped === key) {
    process.stdout.write(
      `verify: this exact tree passed all checks at ${when}; skipping.\n` +
        "Run with --force (or VERIFY_FORCE=1) to check it again.\n",
    );
    process.exit(0);
  }
}

/** Whether to keep colours, which the tools drop when writing to a pipe. */
const color = process.stdout.isTTY
  ? { FORCE_COLOR: "1", CARGO_TERM_COLOR: "always" }
  : {};

/** Runs one step and prints its output in one piece when it ends. */
function runStep(step) {
  const [command, ...args] = step.command;
  const started = Date.now();
  process.stdout.write(`   started: ${step.name}\n`);
  return new Promise((resolve) => {
    const output = [];
    const child = spawn(command, args, {
      cwd: path.join(repoRoot, step.cwd),
      env: { ...color, ...process.env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let done = false;
    // Both `error` and `close` fire for a tool that is not there.
    const finish = (ok, detail) => {
      if (done) return;
      done = true;
      const seconds = ((Date.now() - started) / 1000).toFixed(1);
      process.stdout.write(
        `\n── ${step.name}${fix ? " (fixing)" : ""} (${seconds}s)\n`,
      );
      process.stdout.write(Buffer.concat(output));
      resolve({ name: step.name, ok, detail });
    };
    child.stdout.on("data", (chunk) => output.push(chunk));
    child.stderr.on("data", (chunk) => output.push(chunk));
    // A step that could not be started at all is a failure, not a pass — a
    // missing toolchain must never read as "nothing to report".
    child.on("error", (error) => finish(false, error.message));
    child.on("close", (status, signal) =>
      finish(status === 0, signal ? `killed by ${signal}` : undefined),
    );
  });
}

/**
 * The checks that compile share cargo's lock on `target/`, so they run one
 * after another in a lane of their own; the rest only read files and run
 * beside them. `--fix` keeps to one at a time: its steps rewrite the tree the
 * others would be reading.
 */
const results = new Array(selected.length);
async function lane(queue) {
  for (let step = queue.shift(); step; step = queue.shift()) {
    results[selected.indexOf(step)] = await runStep(step);
  }
}
if (fix) {
  await lane([...selected]);
} else {
  const reading = selected.filter((step) => !step.compiles);
  const width = Math.min(4, availableParallelism());
  await Promise.all([
    lane(selected.filter((step) => step.compiles)),
    ...Array.from({ length: width }, () => lane(reading)),
  ]);
}

process.stdout.write("\n── summary\n");
for (const result of results) {
  process.stdout.write(
    `${result.ok ? "  ok  " : "  FAIL"}  ${result.name}${
      result.detail ? ` (${result.detail})` : ""
    }\n`,
  );
}

const failed = results.filter((result) => !result.ok);
if (failed.length > 0) {
  process.stdout.write(
    `\n${failed.length} of ${results.length} checks failed.${
      fix ? "" : " Re-run with --fix to rewrite what can be rewritten."
    }\n`,
  );
  process.exit(1);
}
process.stdout.write(`\nAll ${results.length} checks passed.\n`);
if (key) {
  // The tree as it was when the run started; an edit made during the run
  // changes the key, so the next run checks it rather than trusting this one.
  writeFileSync(stampPath, `${key} ${new Date().toISOString()}\n`);
}
