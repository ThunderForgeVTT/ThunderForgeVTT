#!/usr/bin/env node
/**
 * Spec 127 (quickstart §2): the release-profile proof that a panic is an
 * error, never an outage.
 *
 * Unit tests run in the dev profile, which always unwinds; the claim that
 * matters is about the release build. This builds the server with the
 * release profile's panic strategy (`--profile release-probe`: release
 * without LTO, so it builds in minutes) and the test-only `panic-probe`
 * feature, starts it against this checkout's own e2e stack (spec 089), and
 * makes it panic on every surface:
 *
 * 1. a socket subscribes to `probeTicks` and keeps listening;
 * 2. `GET /api/__probe/panic` (http) answers 500 `internal_error`;
 * 3. `{ _probePanic }` (graphql) answers 500;
 * 4. `POST /mcp/__probe/panic` (mcp) answers 500;
 * 5. a second socket subscribes to `probePanic` (websocket) and is closed;
 *
 * then asserts the process is alive, `/api/readyz` answers 200, an ordinary
 * query answers, the first socket is still receiving, and the log has one
 * `panic contained` line per panic, each with its surface.
 *
 * `--hostile` (US3) also sends quickstart §4's hostile requests (over-deep,
 * an alias bomb, a literal nested 5 000 deep, a 2 MiB JSON body) and asserts
 * each is refused by its named budget while the server keeps serving.
 *
 * `--lifecycle` (US7) proves startup waits for the database and SIGTERM
 * closes sockets with 1012 and exits inside 20 s.
 *
 * `--no-build` reuses the last build. With `panic = 'abort'` in
 * `[profile.release]` the first panic ends the process and this fails: that
 * is the red run T021 keeps.
 */
import { spawn, spawnSync } from "node:child_process";
import { createWriteStream, existsSync, readFileSync, writeFileSync } from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { freePorts } from "./e2e/ports.mjs";
import { ensureStack } from "./e2e/stack.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const build = !args.includes("--no-build");
const hostile = args.includes("--hostile") || args.includes("--all");
const lifecycle = args.includes("--lifecycle") || args.includes("--all");
const BINARY = path.join(ROOT, "target/release-probe/thunderforge");
const DATABASE = "thunderforge_resilience_probe";
const LOG = path.join(ROOT, "target/resilience-probe.log");

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const failures = [];
function check(ok, what) {
  process.stdout.write(`${ok ? "ok  " : "FAIL"} ${what}\n`);
  if (!ok) failures.push(what);
}

function run(command, argv, options = {}) {
  const out = spawnSync(command, argv, {
    cwd: ROOT,
    stdio: "inherit",
    ...options,
  });
  if (out.status !== 0) {
    throw new Error(`${command} ${argv.join(" ")} exited ${out.status}`);
  }
}

if (build) {
  process.stdout.write("building --profile release-probe --features panic-probe\n");
  run("cargo", [
    "build",
    "--profile",
    "release-probe",
    "-p",
    "thunderforge",
    "--features",
    "panic-probe",
  ]);
}
if (!existsSync(BINARY)) throw new Error(`${BINARY} is missing; build first`);

const stack = ensureStack(ROOT);
stack.psql("postgres", `DROP DATABASE IF EXISTS ${DATABASE} WITH (FORCE);`);
stack.psql("postgres", `CREATE DATABASE ${DATABASE};`);
const databaseUrl = stack.databaseUrl(DATABASE);
run(BINARY, ["migrate"], { env: { ...process.env, DATABASE_URL: databaseUrl } });
stack.psql(
  DATABASE,
  readFileSync(path.join(ROOT, "crates/thunderforge-server/seeds/demo_accounts.sql"), "utf8"),
);

function serverEnv(extra = {}) {
  return {
    ...process.env,
    DATABASE_URL: databaseUrl,
    RUSTFS_ENDPOINT: stack.rustfsEndpoint,
    RUSTFS_BUCKET: "tf-resilience-probe",
    TELEMETRY: "false",
    MASTER_KEY: "e2e0".repeat(16),
    DATABASE_POOL_MAX_SIZE: "8",
    THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT: "1",
    RUST_LOG: "info",
    ...extra,
  };
}

/** Start the binary; resolves with the child, its port and its log text. */
async function startServer(extraEnv = {}, { wait = true } = {}) {
  const [port] = await freePorts(1);
  const log = createWriteStream(LOG, { flags: "a" });
  const child = spawn(BINARY, ["--port", String(port)], {
    cwd: ROOT,
    env: serverEnv(extraEnv),
    stdio: ["ignore", "pipe", "pipe"],
  });
  const server = { child, port, text: "", exited: null };
  for (const stream of [child.stdout, child.stderr]) {
    stream.on("data", (chunk) => {
      server.text += chunk.toString();
      log.write(chunk);
    });
  }
  child.on("exit", (code, signal) => {
    server.exited = { code, signal, at: Date.now() };
  });
  if (wait) {
    const base = `http://127.0.0.1:${port}`;
    for (let i = 0; i < 600; i += 1) {
      if (server.exited) throw new Error(`the server exited at start: ${server.text.slice(-2000)}`);
      try {
        const res = await fetch(`${base}/api/readyz`);
        if (res.status === 200) return server;
      } catch {}
      await sleep(100);
    }
    throw new Error("the server never became ready");
  }
  return server;
}

async function stopServer(server) {
  if (server.exited) return;
  server.child.kill("SIGKILL");
  for (let i = 0; i < 50 && !server.exited; i += 1) await sleep(100);
}

/** One graphql-transport-ws socket, its messages collected. */
function openSocket(port, cookie) {
  const ws = new WebSocket(`ws://127.0.0.1:${port}/api/ws`, {
    protocols: ["graphql-transport-ws"],
    headers: { cookie },
  });
  const socket = { ws, messages: [], closed: null };
  ws.addEventListener("message", (e) => socket.messages.push(JSON.parse(e.data)));
  ws.addEventListener("close", (e) => {
    socket.closed = { code: e.code, reason: e.reason };
  });
  socket.ready = new Promise((resolve, reject) => {
    ws.addEventListener("open", () => {
      ws.send(JSON.stringify({ type: "connection_init" }));
    });
    ws.addEventListener("error", reject);
    const poll = setInterval(() => {
      if (socket.messages.some((m) => m.type === "connection_ack")) {
        clearInterval(poll);
        resolve();
      }
    }, 20);
  });
  socket.subscribe = (id, query) =>
    ws.send(JSON.stringify({ id, type: "subscribe", payload: { query } }));
  socket.count = (id) => socket.messages.filter((m) => m.id === id && m.type === "next").length;
  return socket;
}

async function signIn(base) {
  const res = await fetch(`${base}/api/authentication/login`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ identifier: "user1", password: "user1" }),
  });
  if (res.status !== 200) throw new Error(`sign-in answered ${res.status}`);
  return res.headers
    .getSetCookie()
    .map((c) => c.split(";")[0])
    .join("; ");
}

async function publicQuery(base, query, extra = {}) {
  const res = await fetch(`${base}/api/graphql/public`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ query, ...extra }),
  });
  let body = null;
  try {
    body = await res.json();
  } catch {}
  return { status: res.status, body };
}

/** Bunyan lines saying a panic was contained, by surface. */
function containedBySurface(text) {
  const out = {};
  for (const line of text.split("\n")) {
    if (!line.includes("panic contained")) continue;
    let surface = "?";
    try {
      surface = JSON.parse(line).surface ?? "?";
    } catch {
      surface = /surface[=":\s]+"?([a-z]+)/.exec(line)?.[1] ?? "?";
    }
    out[surface] = (out[surface] ?? 0) + 1;
  }
  return out;
}

async function panics() {
  const server = await startServer();
  const base = `http://127.0.0.1:${server.port}`;
  try {
    const cookie = await signIn(base);
    const watcher = openSocket(server.port, cookie);
    await watcher.ready;
    watcher.subscribe("ticks", "subscription { probeTicks }");
    for (let i = 0; i < 50 && watcher.count("ticks") === 0; i += 1) await sleep(100);
    check(watcher.count("ticks") > 0, "the watching socket receives ticks");

    const http = await fetch(`${base}/api/__probe/panic`);
    check(
      http.status === 500 && (await http.json()).error === "internal_error",
      `GET /api/__probe/panic answers 500 internal_error (${http.status})`,
    );
    const gql = await publicQuery(base, "{ _probePanic }");
    check(gql.status === 500, `{ _probePanic } answers 500 (${gql.status})`);
    const mcp = await fetch(`${base}/mcp/__probe/panic`, { method: "POST" });
    check(mcp.status === 500, `POST /mcp/__probe/panic answers 500 (${mcp.status})`);

    const doomed = openSocket(server.port, cookie);
    await doomed.ready;
    doomed.subscribe("boom", "subscription { probePanic }");
    for (let i = 0; i < 50 && !doomed.closed; i += 1) await sleep(100);
    check(
      doomed.closed?.code === 1013,
      `the panicking subscription's socket is closed with 1013, which the web client retries (${doomed.closed?.code})`,
    );

    const ticksBefore = watcher.count("ticks");
    await sleep(600);
    check(watcher.count("ticks") > ticksBefore, "the watching socket still receives ticks after");
    check(!server.exited, "the process is alive");
    const ready = await fetch(`${base}/api/readyz`).then((r) => r.status, () => 0);
    check(ready === 200, `/api/readyz answers 200 (${ready})`);
    const ordinary = await publicQuery(base, "{ __typename }");
    check(
      ordinary.status === 200 && ordinary.body?.data?.__typename,
      "an ordinary query answers",
    );
    await sleep(200);
    const contained = containedBySurface(server.text);
    for (const surface of ["http", "graphql", "mcp", "websocket"]) {
      check(contained[surface] === 1, `one contained-panic line for ${surface} (${contained[surface] ?? 0})`);
    }
    watcher.ws.close();
    const total = Object.values(contained).reduce((a, b) => a + b, 0);
    return total;
  } finally {
    await stopServer(server);
  }
}

/** quickstart §4: each refused by its named budget; the server keeps serving. */
async function hostileRequests() {
  const server = await startServer();
  const base = `http://127.0.0.1:${server.port}`;
  try {
    const refusedWith = (res, budget) =>
      res.body?.errors?.[0]?.extensions?.code === "BUDGET_EXCEEDED" &&
      res.body.errors[0].extensions.budget === budget;

    // Depth 10, over the anonymous budget of 8.
    const overDeep =
      "{ __schema { queryType { fields { type { ofType { ofType { ofType { ofType { ofType { name } } } } } } } } } }";
    const r1 = await publicQuery(base, overDeep);
    check(refusedWith(r1, "depth"), `an over-deep query is refused by depth (${JSON.stringify(r1.body?.errors?.[0]?.extensions)})`);

    const aliases = Array.from({ length: 60 }, (_, i) => `a${i}: __typename`).join(" ");
    const r2 = await publicQuery(base, `{ ${aliases} }`);
    check(refusedWith(r2, "aliases"), `an alias bomb is refused by aliases (${JSON.stringify(r2.body?.errors?.[0]?.extensions)})`);

    const literal = `${"[".repeat(5000)}1${"]".repeat(5000)}`;
    const started = Date.now();
    const r3 = await publicQuery(base, `{ submitTakedownNotice(input: ${literal}) { __typename } }`);
    check(
      refusedWith(r3, "literal_nesting") && Date.now() - started < 2000,
      `a literal nested 5 000 deep is refused by literal_nesting (${JSON.stringify(r3.body?.errors?.[0]?.extensions)}, ${Date.now() - started} ms)`,
    );

    // The server answers 413 as soon as it reads the declared length and
    // closes without reading the body (RFC 9110 allows it). Node's fetch
    // fails its write with EPIPE and drops that answer; curl reads it, as
    // a browser does, so curl sends this one.
    const bigFile = path.join(ROOT, "target/resilience-probe-2mib.json");
    writeFileSync(
      bigFile,
      JSON.stringify({ query: "{ __typename }", variables: { pad: "x".repeat(2 * 1024 * 1024) } }),
    );
    const curl = spawnSync(
      "curl",
      ["-s", "-w", "\n%{http_code}", "-H", "content-type: application/json", "--data-binary", `@${bigFile}`, `${base}/api/graphql/public`],
      { encoding: "utf8" },
    );
    const [bodyText, status4] = [curl.stdout.slice(0, curl.stdout.lastIndexOf("\n")), curl.stdout.slice(curl.stdout.lastIndexOf("\n") + 1)];
    let b4 = null;
    try {
      b4 = JSON.parse(bodyText);
    } catch {}
    check(status4 === "413" && b4?.error === "body_size", `a 2 MiB JSON body is refused 413 body_size (${status4} ${bodyText.slice(0, 80)})`);

    check(!server.exited, "the process is alive after the hostile requests");
    const ordinary = await publicQuery(base, "{ __typename }");
    check(ordinary.status === 200 && ordinary.body?.data?.__typename, "an ordinary query answers after them");
  } finally {
    await stopServer(server);
  }
}

/** A TCP forwarder to Postgres that starts accepting after `openAfterMs`. */
function delayedForwarder(targetPort, openAfterMs) {
  return new Promise((resolve) => {
    freePorts(1).then(([port]) => {
      let server = null;
      const open = () => {
        server = net.createServer((client) => {
          const upstream = net.connect(targetPort, "127.0.0.1");
          client.pipe(upstream).pipe(client);
          client.on("error", () => upstream.destroy());
          upstream.on("error", () => client.destroy());
        });
        server.listen(port, "127.0.0.1");
      };
      const timer = openAfterMs === Infinity ? null : setTimeout(open, openAfterMs);
      resolve({
        port,
        close: () => {
          if (timer) clearTimeout(timer);
          server?.close();
        },
      });
    });
  });
}

async function lifecycleChecks() {
  const viaForwarder = (fwd) =>
    databaseUrl.replace(`127.0.0.1:${stack.postgresPort}`, `127.0.0.1:${fwd.port}`);

  // Startup waits for a database that comes up within the window.
  const late = await delayedForwarder(stack.postgresPort, 10_000);
  const started = Date.now();
  const waited = await startServer({ DATABASE_URL: viaForwarder(late) }).catch((e) => e);
  check(!(waited instanceof Error), `the server waits for a database that opens after 10 s and serves (${Date.now() - started} ms)`);
  if (!(waited instanceof Error)) await stopServer(waited);
  late.close();

  // A database that never comes: a non-zero exit naming the cause.
  const never = await delayedForwarder(stack.postgresPort, Infinity);
  const doomed = await startServer(
    { DATABASE_URL: viaForwarder(never), THUNDERFORGE_DB_STARTUP_WAIT_SECS: "5" },
    { wait: false },
  );
  for (let i = 0; i < 300 && !doomed.exited; i += 1) await sleep(100);
  check(
    doomed.exited && doomed.exited.code !== 0 && /database/i.test(doomed.text),
    `with no database it exits non-zero naming the cause (${JSON.stringify(doomed.exited)})`,
  );
  await stopServer(doomed);
  never.close();

  // SIGTERM: every socket gets 1012 and the process exits inside 20 s.
  const server = await startServer();
  const base = `http://127.0.0.1:${server.port}`;
  const cookie = await signIn(base);
  const sockets = [];
  for (let i = 0; i < 3; i += 1) {
    const s = openSocket(server.port, cookie);
    await s.ready;
    s.subscribe("t", "subscription { probeTicks }");
    sockets.push(s);
  }
  await sleep(300);
  const sent = Date.now();
  server.child.kill("SIGTERM");
  for (let i = 0; i < 250 && !server.exited; i += 1) await sleep(100);
  const took = Date.now() - sent;
  check(server.exited && took < 20_000, `SIGTERM exits in < 20 s (${took} ms)`);
  check(
    sockets.every((s) => s.closed?.code === 1012),
    `every socket was closed with 1012 (${sockets.map((s) => s.closed?.code).join(", ")})`,
  );
  await stopServer(server);
}

try {
  const contained = await panics();
  if (hostile) await hostileRequests();
  if (lifecycle) await lifecycleChecks();
  if (failures.length > 0) {
    process.stdout.write(`\nresilience probe: ${failures.length} check(s) failed (log: ${LOG})\n`);
    process.exitCode = 1;
  } else {
    process.stdout.write(`\nresilience probe: ${contained} panics contained, server still serving\n`);
  }
} catch (error) {
  process.stdout.write(`\nresilience probe failed: ${error.message}\n(log: ${LOG})\n`);
  process.exitCode = 1;
} finally {
  try {
    stack.psql("postgres", `DROP DATABASE IF EXISTS ${DATABASE} WITH (FORCE);`);
  } catch {}
}
