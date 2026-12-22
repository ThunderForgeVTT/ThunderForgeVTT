import { spawn } from "child_process";
import { fileURLToPath } from "url";
import { dirname, join } from "path";
import {
  createWriteStream,
  existsSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "fs";
import { createHash } from "crypto";
import readline from "readline";

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

export const ROOT_DIR = join(__dirname, "..");
const ENGINE_DIR = join(ROOT_DIR, "crates/thunderforge-engine");
const ENGINE_SRC_DIR = join(ENGINE_DIR, "src");
const ENGINE_CARGO_TOML = join(ENGINE_DIR, "Cargo.toml");
const ENGINE_PKG_DIR = join(ROOT_DIR, "dist/engine");
const PDF_DIR = join(ROOT_DIR, "crates/thunderforge-pdf");
/**
 * The crates the PDF reader is built out of besides its own.
 *
 * `thunderforge-content` holds the readers that turn a book's text into a
 * system's content, and `thunderforge-canvas-core` the types they speak. Both
 * are compiled into the wasm, so both belong in the hash below — a bundle that
 * is present but stale does not fail, it succeeds for the wrong reason, which
 * is the whole point of hashing inputs rather than checking the package
 * exists.
 */
const PDF_SOURCE_DIRS = [
  PDF_DIR,
  join(ROOT_DIR, "crates/thunderforge-content"),
  join(ROOT_DIR, "crates/thunderforge-canvas-core"),
];
const PDF_PKG_DIR = join(ROOT_DIR, "dist/pdf");
const COMBAT_DIR = join(ROOT_DIR, "crates/thunderforge-combat");
/**
 * The crates the fight rules are built out of (spec 079, ADR-113): the rules
 * themselves, the dice they roll, and the geometry reach is measured with.
 * Hashed for the PDF reader's reason: present but stale succeeds wrongly.
 */
const COMBAT_SOURCE_DIRS = [
  COMBAT_DIR,
  // Spec 126: what conditions, saves and criticals do, which the fight rules
  // call; compiled into the same wasm package.
  join(ROOT_DIR, "crates/thunderforge-rules"),
  join(ROOT_DIR, "crates/thunderforge-dice"),
  join(ROOT_DIR, "crates/thunderforge-canvas-core"),
];
const COMBAT_PKG_DIR = join(ROOT_DIR, "dist/combat");
const ENGINE_PKG_SUM = join(ENGINE_PKG_DIR, "pkg.sum");
const ENGINE_PKG_PACKAGE_JSON = join(ENGINE_PKG_DIR, "package.json");
const WORKSPACE_CARGO_TOML = join(ROOT_DIR, "Cargo.toml");
const WORKSPACE_CARGO_LOCK = join(ROOT_DIR, "Cargo.lock");

const ANSI_RESET = "\x1b[0m";
const PREFIX_COLORS = {
  dev: "\x1b[36m",
  build: "\x1b[34m",
  engine: "\x1b[35m",
  backend: "\x1b[31m",
  frontend: "\x1b[32m",
  tunnel: "\x1b[33m",
};

const runningChildren = new Set();
let shuttingDown = false;

const SHUTDOWN_GRACE_MS = 2500;
const SHUTDOWN_TERM_MS = 2000;
const SHUTDOWN_KILL_MS = 1000;

export function log(prefix, message, stream = process.stdout) {
  const color = PREFIX_COLORS[prefix] ?? "";
  stream.write(`${color}[${prefix}]${ANSI_RESET} ${message}\n`);
}

function pipeWithPrefix(stream, prefix, target, logStream = null) {
  const rl = readline.createInterface({ input: stream });
  rl.on("line", (line) => {
    // The file copy is written unprefixed and uncoloured, because something
    // reads it rather than someone: an e2e test scraping a process's own
    // output should not have to know this script's presentation.
    logStream?.write(`${line}\n`);
    if (line.length === 0) {
      target.write("\n");
      return;
    }
    const color = PREFIX_COLORS[prefix] ?? "";
    target.write(`${color}[${prefix}]${ANSI_RESET} ${line}\n`);
  });
  return rl;
}

/**
 * `logPath` additionally writes this process's output to a file.
 *
 * Added for spec 040's first-run e2e, which has to read the setup link the
 * server prints. That link cannot come from the database — only the Argon2
 * hash of the bootstrap code is stored, deliberately — so the log is the only
 * place it exists in plaintext, which is exactly the operator's own situation.
 */
export function spawnManaged(
  command,
  { cwd = ROOT_DIR, prefix, detached = true, env = {}, logPath = null },
) {
  const child = spawn(command, {
    cwd,
    shell: true,
    detached,
    env: {
      ...process.env,
      FORCE_COLOR: process.env.FORCE_COLOR ?? "1",
      // Last, so a caller can override anything inherited. `e2e-parallel.mjs`
      // runs several stacks at once and each needs its own database, bucket,
      // ports and data path — values that are otherwise inherited identically
      // from this process and would have every shard writing to one place.
      ...env,
    },
    stdio: ["inherit", "pipe", "pipe"],
  });

  runningChildren.add(child);

  // Both streams into one file, in arrival order, because `tracing` writes to
  // stderr and a reader wants the process's output rather than one half of it.
  const logStream = logPath ? createWriteStream(logPath, { flags: "a" }) : null;
  const stdoutRl = pipeWithPrefix(child.stdout, prefix, process.stdout, logStream);
  const stderrRl = pipeWithPrefix(child.stderr, prefix, process.stderr, logStream);

  child.on("close", () => {
    stdoutRl.close();
    stderrRl.close();
    logStream?.end();
    runningChildren.delete(child);
  });

  return child;
}

export function waitForProcess(child, name) {
  return new Promise((resolve, reject) => {
    child.once("error", (err) => {
      reject(new Error(`${name} failed to start: ${err.message}`));
    });

    child.once("exit", (code, signal) => {
      if (signal) {
        resolve({ code: 0, signal });
        return;
      }
      resolve({ code: code ?? 0, signal: null });
    });
  });
}

function hashFile(hash, filePath) {
  hash.update(filePath);
  hash.update(readFileSync(filePath));
}

function hashDirectoryRecursive(hash, dirPath) {
  const entries = readdirSync(dirPath).sort();
  for (const entry of entries) {
    const fullPath = join(dirPath, entry);
    const stat = statSync(fullPath);
    if (stat.isDirectory()) {
      hashDirectoryRecursive(hash, fullPath);
      continue;
    }
    hashFile(hash, fullPath);
  }
}

/**
 * The workspace crates the engine is built from, read out of its own
 * `Cargo.toml` rather than listed here.
 *
 * Derived on purpose: a hardcoded list is a list that goes stale the day
 * someone adds a `path` dependency, and the symptom of it being stale is a
 * silently skipped rebuild — the worst failure available here, because it
 * looks like it worked. Whatever the engine says it depends on is what gets
 * hashed.
 */
function engineLocalCrateDirs() {
  if (!existsSync(ENGINE_CARGO_TOML)) {
    return [];
  }
  const manifest = readFileSync(ENGINE_CARGO_TOML, "utf-8");
  const dirs = new Set();
  for (const match of manifest.matchAll(/path\s*=\s*"([^"]+)"/g)) {
    dirs.add(join(ENGINE_DIR, match[1]));
  }
  return [...dirs].sort();
}

/**
 * Environment for the engine's `wasm-pack build`, by profile.
 *
 * The dev engine keeps line tables and drops the rest of the debug info
 * (spec 087). wasm-bindgen strips DWARF from the shipped module either way,
 * but full debug info still changes the code rustc emits: on bevy 0.20 it
 * made the code section 86 MB where line tables give 70 MB. Set through the
 * environment so it reaches only this build — the host's `cargo` runs keep
 * the workspace's `[profile.dev]` — and only the dev one.
 */
export function engineBuildEnv(profile) {
  return profile === "dev"
    ? { CARGO_PROFILE_DEV_DEBUG: "line-tables-only" }
    : {};
}

export function getEngineInputsHash(
  profile = engineProfile(),
  { buildEnv = engineBuildEnv(profile) } = {},
) {
  const hash = createHash("sha256");

  if (existsSync(WORKSPACE_CARGO_TOML)) {
    hashFile(hash, WORKSPACE_CARGO_TOML);
  }

  if (existsSync(WORKSPACE_CARGO_LOCK)) {
    hashFile(hash, WORKSPACE_CARGO_LOCK);
  }

  hashFile(hash, ENGINE_CARGO_TOML);
  hashDirectoryRecursive(hash, ENGINE_SRC_DIR);

  // The engine is not only `crates/thunderforge-engine`. It compiles `crates/thunderforge-*`
  // in, and editing one of those used to leave this hash unchanged: the dev
  // loop would report "Engine is up to date, skipping build" and serve the
  // previous wasm. Every cache change lives in those crates, so the whole of
  // spec 028 was invisible to the dev loop — and a test run against a stale
  // bundle does not fail, it passes for the wrong reason.
  //
  // `Cargo.lock` does not cover this either: a path dependency's *contents*
  // are not in it, only the fact of it.
  for (const crateDir of engineLocalCrateDirs()) {
    const crateManifest = join(crateDir, "Cargo.toml");
    if (existsSync(crateManifest)) {
      hashFile(hash, crateManifest);
    }
    const crateSrc = join(crateDir, "src");
    if (existsSync(crateSrc)) {
      hashDirectoryRecursive(hash, crateSrc);
    }
  }
  // The profile is part of the cache key. Without it, switching between dev
  // and release leaves pkg.sum matching and the rebuild is silently skipped —
  // you would get whichever bundle happened to be on disk, which is the worst
  // failure available here because it looks like it worked.
  hash.update(profile);
  // So is how it is built: a bundle from before a build setting changed must
  // not read as current.
  const envKey = Object.entries(buildEnv)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
  if (envKey) hash.update(envKey);
  return hash.digest("hex");
}

/**
 * Which wasm-pack profile to build the engine with.
 *
 * `--dev` is seconds to build and 220MB to ship; `--release` is ~7 minutes to
 * build and 29.8MB, of which 4.92MB after brotli (2026-09-01, after spec 031;
 * it was 24.7MB and 4.15MB before). The gap is not mostly code:
 * 71% of the dev bundle is the wasm `name` section — unmangled Rust and Bevy
 * symbols — which is why it gzips 10:1 and why stripping it is worth so much.
 *
 * So the default follows the caller rather than being one global choice. The
 * dev loop keeps `--dev`, because a seven-minute wait after every engine edit
 * would be intolerable and nobody is measuring load time there. Everything
 * else — production builds, and e2e runs where a 57MB unoptimized code
 * section is compiled by the browser on every page load — gets `--release`.
 *
 * Override with ENGINE_PROFILE=dev|release when you want the other one.
 */
export function engineProfile(defaultProfile = "release") {
  const requested = process.env.ENGINE_PROFILE;
  if (requested === "dev" || requested === "release") {
    return requested;
  }
  return defaultProfile;
}

/**
 * Whether to skip `wasm-opt` on a release build.
 *
 * Measured on this repo: `cargo build --release` takes about 35 seconds and
 * `wasm-opt` takes the rest of a multi-minute build. Neither gets much from
 * more cores — `[profile.release]` sets `codegen-units = 1` on purpose, and
 * `wasm-opt` (binaryen 117, 2026-10-14) already runs its function passes on
 * every core, with whole-module passes serial between them — so a bigger
 * machine does not help. Skipping the optimiser is the only lever that moves
 * the number; keeping the output (`pkg.sum`) is what avoids paying it again.
 *
 * The cost is real: an unoptimised module is larger for the browser to fetch
 * and compile, and slower to run. That is why this is opt-in per run rather
 * than a default, and why `scripts/e2e-parallel.mjs` refuses it for the lane
 * that measures frame rates — `engine-limits` gates `fps > 20`, and a
 * deliberately slower build would turn that assertion into a lie in either
 * direction.
 *
 * Use it for targeted verification, where the question is "does this behave
 * correctly" and never "how fast is it".
 */
export function skipWasmOpt() {
  return process.env.ENGINE_SKIP_WASM_OPT === "1";
}

export async function buildEngine({
  profile = engineProfile(),
  noOpt = skipWasmOpt(),
} = {}) {
  const optNote = noOpt && profile === "release" ? ", wasm-opt skipped" : "";
  log("engine", `Building WebAssembly engine (${profile}${optNote})...`);
  // Bevy prints "<Enable the debug feature to see the name>" in place of every
  // system, component and resource name unless `bevy/debug` is on — see the
  // `debug-names` feature in `crates/thunderforge-engine/Cargo.toml`. It rides the dev profile
  // and only the dev profile: the names are string data that survives the
  // symbol stripping the release build depends on, and the dev bundle is 71%
  // unmangled symbols already, so this is free exactly where it is useful.
  // After `--`: wasm-pack has no `--features` of its own, and takes trailing
  // positional EXTRA_OPTIONS to hand to `cargo build`.
  const features = profile === "dev" ? " -- --features debug-names" : "";
  // Only meaningful on release: the dev profile does not run `wasm-opt` in the
  // first place, so passing it there would advertise a saving that is not
  // there.
  const optFlag = noOpt && profile === "release" ? " --no-opt" : "";
  const child = spawnManaged(
    `wasm-pack build ./ --${profile}${optFlag} --target web --out-dir ../../dist/engine --scope thunderforge --out-name engine${features}`,
    {
      cwd: ENGINE_DIR,
      prefix: "engine",
      env: engineBuildEnv(profile),
    },
  );
  const result = await waitForProcess(child, "engine build");

  if (result.code !== 0) {
    throw new Error(`Engine build failed with exit code ${result.code}`);
  }

  // Set package name to the scoped package expected by the web app imports.
  const pkg = JSON.parse(readFileSync(ENGINE_PKG_PACKAGE_JSON, "utf-8"));
  pkg.name = "@thunderforge/engine";
  writeFileSync(ENGINE_PKG_PACKAGE_JSON, JSON.stringify(pkg, null, 2), "utf-8");

  const currentInputsHash = getEngineInputsHash(profile);
  writeFileSync(ENGINE_PKG_SUM, currentInputsHash, "utf-8");
  log("engine", "Build complete and pkg.sum updated.");
}

/**
 * Build the PDF reader for the browser.
 *
 * The same crate the server runs, compiled for a different target — never a
 * second parser. A Game Master reads a source book into their own world from
 * their own machine, which costs the instance nothing and means a 70 MB book
 * never moves.
 *
 * Release only, and always: unlike the engine there is no debugging value in
 * an unoptimised build here, and the difference is megabytes a person waits
 * for.
 */
export async function buildPdf() {
  log("pdf", "Building the WebAssembly PDF reader...");
  const child = spawnManaged(
    "wasm-pack build ./ --release --target web --out-dir ../../dist/pdf --scope thunderforge --out-name pdf -- --features wasm",
    { cwd: PDF_DIR, prefix: "pdf" },
  );
  const result = await waitForProcess(child, "pdf build");
  if (result.code !== 0) {
    throw new Error(`PDF reader build failed with exit code ${result.code}`);
  }

  // The scoped name the web app imports, as the engine build does.
  const manifest = join(PDF_PKG_DIR, "package.json");
  const pkg = JSON.parse(readFileSync(manifest, "utf-8"));
  pkg.name = "@thunderforge/pdf";
  writeFileSync(manifest, JSON.stringify(pkg, null, 2), "utf-8");
  writeFileSync(join(PDF_PKG_DIR, "pkg.sum"), getPdfInputsHash(), "utf-8");
  log("pdf", "Build complete and pkg.sum updated.");
}

/**
 * What the PDF reader is built from.
 *
 * Hashed rather than merely checking the package exists, for the reason the
 * engine's own note above records the hard way: a bundle that is present but
 * stale does not fail, it succeeds for the wrong reason. Editing the crate and
 * being served the previous wasm is exactly the kind of wrong nobody notices.
 */
function getPdfInputsHash() {
  const hash = createHash("sha256");
  if (existsSync(WORKSPACE_CARGO_LOCK)) {
    hashFile(hash, WORKSPACE_CARGO_LOCK);
  }
  for (const dir of PDF_SOURCE_DIRS) {
    hashFile(hash, join(dir, "Cargo.toml"));
    hashDirectoryRecursive(hash, join(dir, "src"));
  }
  return hash.digest("hex");
}

export async function ensurePdfBuild({ force = false } = {}) {
  const sumPath = join(PDF_PKG_DIR, "pkg.sum");
  if (force || !existsSync(PDF_PKG_DIR) || !existsSync(sumPath)) {
    await buildPdf();
    return;
  }
  if (readFileSync(sumPath, "utf-8").trim() === getPdfInputsHash()) {
    log("pdf", "PDF reader is up to date, skipping build...");
    return;
  }
  log("pdf", "PDF reader is out of date, building...");
  await buildPdf();
}

/**
 * The sheet readers each system pack ships (spec 048): a `sheet/` crate
 * beside the pack's `server/`, with a `wasm` feature. The browser reads a
 * character sheet with the same crate the server re-reads it with, so the
 * plan a player reviews is the plan the server applies.
 *
 * Found by looking, never by name: the host does not name a system.
 */
function sheetReaderCrates() {
  const packsDir = join(ROOT_DIR, "packs/systems");
  if (!existsSync(packsDir)) return [];
  return readdirSync(packsDir)
    .sort()
    .map((system) => ({ system, dir: join(packsDir, system, "sheet") }))
    .filter(({ dir }) => {
      const manifest = join(dir, "Cargo.toml");
      return (
        existsSync(manifest) &&
        /^\s*wasm\s*=/m.test(readFileSync(manifest, "utf-8"))
      );
    });
}

/** What a sheet reader is built from: its own crate, the core, the PDF reader. */
function getSheetReaderInputsHash(dir) {
  const hash = createHash("sha256");
  if (existsSync(WORKSPACE_CARGO_LOCK)) {
    hashFile(hash, WORKSPACE_CARGO_LOCK);
  }
  for (const source of [
    dir,
    join(ROOT_DIR, "crates/thunderforge-sheet-import"),
    ...PDF_SOURCE_DIRS,
  ]) {
    hashFile(hash, join(source, "Cargo.toml"));
    hashDirectoryRecursive(hash, join(source, "src"));
  }
  return hash.digest("hex");
}

/**
 * Build every pack's sheet reader for the browser, into
 * `dist/sheet-<system>` as `@thunderforge/sheet-<system>`. Release only, for
 * the PDF reader's reason.
 */
export async function buildSheetReaders({ force = false } = {}) {
  for (const { system, dir } of sheetReaderCrates()) {
    const outDir = join(ROOT_DIR, "dist", `sheet-${system}`);
    const sumPath = join(outDir, "pkg.sum");
    const inputs = getSheetReaderInputsHash(dir);
    if (
      !force &&
      existsSync(sumPath) &&
      readFileSync(sumPath, "utf-8").trim() === inputs
    ) {
      log("sheet", `The ${system} sheet reader is up to date, skipping build...`);
      continue;
    }
    log("sheet", `Building the ${system} sheet reader...`);
    const child = spawnManaged(
      `wasm-pack build ./ --release --target web --out-dir ${outDir} --scope thunderforge --out-name sheet -- --features wasm`,
      { cwd: dir, prefix: "sheet" },
    );
    const result = await waitForProcess(child, `${system} sheet reader build`);
    if (result.code !== 0) {
      throw new Error(
        `The ${system} sheet reader build failed with exit code ${result.code}`,
      );
    }
    const manifest = join(outDir, "package.json");
    const pkg = JSON.parse(readFileSync(manifest, "utf-8"));
    pkg.name = `@thunderforge/sheet-${system}`;
    writeFileSync(manifest, JSON.stringify(pkg, null, 2), "utf-8");
    writeFileSync(sumPath, inputs, "utf-8");
    log("sheet", `The ${system} sheet reader is built and pkg.sum updated.`);
  }
}

const DICE_DIR = join(ROOT_DIR, "crates/thunderforge-dice");
const DICE_PKG_DIR = join(ROOT_DIR, "dist/dice");

/**
 * Build the dice for the browser, for the demo's in-page backend (spec 074).
 *
 * The crate `rollDice` resolves with on the server, compiled for the page as
 * the PDF reader is, so a formula reads the same in both. Release only, for
 * the PDF reader's reason.
 */
export async function buildDice() {
  log("dice", "Building the WebAssembly dice...");
  const child = spawnManaged(
    "wasm-pack build ./ --release --target web --out-dir ../../dist/dice --scope thunderforge --out-name dice -- --features wasm",
    { cwd: DICE_DIR, prefix: "dice" },
  );
  const result = await waitForProcess(child, "dice build");
  if (result.code !== 0) {
    throw new Error(`Dice build failed with exit code ${result.code}`);
  }
  const manifest = join(DICE_PKG_DIR, "package.json");
  const pkg = JSON.parse(readFileSync(manifest, "utf-8"));
  pkg.name = "@thunderforge/dice";
  writeFileSync(manifest, JSON.stringify(pkg, null, 2), "utf-8");
  writeFileSync(join(DICE_PKG_DIR, "pkg.sum"), getDiceInputsHash(), "utf-8");
  log("dice", "Build complete and pkg.sum updated.");
}

/** What the dice are built from; hashed for the PDF reader's reason. */
function getDiceInputsHash() {
  const hash = createHash("sha256");
  if (existsSync(WORKSPACE_CARGO_LOCK)) {
    hashFile(hash, WORKSPACE_CARGO_LOCK);
  }
  hashFile(hash, join(DICE_DIR, "Cargo.toml"));
  hashDirectoryRecursive(hash, join(DICE_DIR, "src"));
  return hash.digest("hex");
}

export async function ensureDiceBuild({ force = false } = {}) {
  const sumPath = join(DICE_PKG_DIR, "pkg.sum");
  if (
    force ||
    !existsSync(sumPath) ||
    readFileSync(sumPath, "utf-8").trim() !== getDiceInputsHash()
  ) {
    await buildDice();
    return;
  }
  log("dice", "Dice are up to date, skipping build...");
}

/**
 * Build the rules of a fight for the browser (spec 079 FR-001).
 *
 * The crate the server calls, compiled for the demo, which has no server to
 * call: never a second implementation. Release only, as the PDF reader is.
 */
export async function buildCombat() {
  log("combat", "Building the WebAssembly fight rules...");
  const child = spawnManaged(
    "wasm-pack build ./ --release --target web --out-dir ../../dist/combat --scope thunderforge --out-name combat -- --features wasm",
    { cwd: COMBAT_DIR, prefix: "combat" },
  );
  const result = await waitForProcess(child, "combat build");
  if (result.code !== 0) {
    throw new Error(`Fight rules build failed with exit code ${result.code}`);
  }
  const manifest = join(COMBAT_PKG_DIR, "package.json");
  const pkg = JSON.parse(readFileSync(manifest, "utf-8"));
  pkg.name = "@thunderforge/combat";
  writeFileSync(manifest, JSON.stringify(pkg, null, 2), "utf-8");
  writeFileSync(
    join(COMBAT_PKG_DIR, "pkg.sum"),
    getCombatInputsHash(),
    "utf-8",
  );
  log("combat", "Build complete and pkg.sum updated.");
}

function getCombatInputsHash() {
  const hash = createHash("sha256");
  if (existsSync(WORKSPACE_CARGO_LOCK)) {
    hashFile(hash, WORKSPACE_CARGO_LOCK);
  }
  for (const dir of COMBAT_SOURCE_DIRS) {
    hashFile(hash, join(dir, "Cargo.toml"));
    hashDirectoryRecursive(hash, join(dir, "src"));
  }
  return hash.digest("hex");
}

export async function ensureCombatBuild({ force = false } = {}) {
  const sumPath = join(COMBAT_PKG_DIR, "pkg.sum");
  if (force || !existsSync(COMBAT_PKG_DIR) || !existsSync(sumPath)) {
    await buildCombat();
    return;
  }
  if (readFileSync(sumPath, "utf-8").trim() === getCombatInputsHash()) {
    log("combat", "Fight rules are up to date, skipping build...");
    return;
  }
  log("combat", "Fight rules are out of date, building...");
  await buildCombat();
}

export async function ensureEngineBuild({
  force = false,
  profile = engineProfile(),
} = {}) {
  if (force) {
    log("engine", "Forcing build...", process.stderr);
    await buildEngine({ profile });
    return;
  }

  if (!existsSync(ENGINE_PKG_DIR)) {
    log("engine", "No pkg directory found, building engine...");
    await buildEngine({ profile });
    return;
  }

  if (!existsSync(ENGINE_PKG_SUM)) {
    log("engine", "No pkg.sum file found, building engine...");
    await buildEngine({ profile });
    return;
  }

  const pkgSum = readFileSync(ENGINE_PKG_SUM, "utf-8").trim();
  const currentInputsHash = getEngineInputsHash(profile);
  if (pkgSum === currentInputsHash) {
    log("engine", "Engine is up to date, skipping build...");
    return;
  }

  log("engine", "Engine is out of date, building...");
  await buildEngine({ profile });
}

export async function terminateChildren(signal = "SIGINT") {
  if (shuttingDown) {
    return;
  }
  shuttingDown = true;

  const children = [...runningChildren];
  if (children.length === 0) {
    return;
  }

  const sendSignal = (targetSignal) => {
    for (const child of children) {
      if (!runningChildren.has(child)) {
        continue;
      }

      if (typeof child.pid === "number") {
        try {
          process.kill(-child.pid, targetSignal);
          continue;
        } catch {
          // Fall through to direct child kill below.
        }
      }

      try {
        child.kill(targetSignal);
      } catch {
        // Ignore if process already exited between checks.
      }
    }
  };

  const waitForClose = async (timeoutMs) => {
    const pending = children.filter((child) => runningChildren.has(child));
    if (pending.length === 0) {
      return true;
    }

    const allClosedPromise = Promise.all(
      pending.map(
        (child) =>
          new Promise((resolve) => {
            child.once("close", resolve);
          }),
      ),
    ).then(() => true);

    const timedOut = await Promise.race([
      allClosedPromise,
      new Promise((resolve) => {
        setTimeout(() => resolve(false), timeoutMs);
      }),
    ]);

    return Boolean(timedOut);
  };

  log("dev", `Stopping ${children.length} process(es) with ${signal}...`);
  sendSignal(signal);
  if (await waitForClose(SHUTDOWN_GRACE_MS)) {
    return;
  }

  if (signal !== "SIGTERM") {
    log("dev", "Processes still running, escalating to SIGTERM...");
    sendSignal("SIGTERM");
    if (await waitForClose(SHUTDOWN_TERM_MS)) {
      return;
    }
  }

  log(
    "dev",
    "Processes still running, escalating to SIGKILL...",
    process.stderr,
  );
  sendSignal("SIGKILL");
  await waitForClose(SHUTDOWN_KILL_MS);
}

export async function runCommand(command, { name, cwd = ROOT_DIR, prefix, env = {} }) {
  const child = spawnManaged(command, { cwd, prefix, env });
  const result = await waitForProcess(child, name);
  if (result.code !== 0) {
    throw new Error(`${name} exited with code ${result.code}`);
  }
}

export function parseArgs(argv = process.argv.slice(2), options = {}) {
  const { allowOnlyWasm = false, allowTunnel = false } = options;
  const args = {
    force: false,
    onlyWasm: false,
    tunnel: false,
  };

  for (const arg of argv) {
    switch (arg) {
      case "--force":
        args.force = true;
        break;
      case "--only-wasm":
        if (!allowOnlyWasm) {
          throw new Error("--only-wasm is only supported by scripts/build.mjs");
        }
        args.onlyWasm = true;
        break;
      case "--tunnel":
        if (!allowTunnel) {
          throw new Error("--tunnel is only supported by scripts/dev.mjs");
        }
        args.tunnel = true;
        break;
      default:
        throw new Error(`Unknown argument: ${arg}`);
    }
  }

  return args;
}
