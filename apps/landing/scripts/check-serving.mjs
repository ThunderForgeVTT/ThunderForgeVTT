// How thunderforge.dev is served, checked over HTTP against a running
// container (specs/130-homepage-server/contracts/serving.md).
//
//   node check-serving.mjs                 stock nginx with this checkout's
//                                          template, dist/ and data/demo/
//                                          (needs both builds and compress.mjs)
//   node check-serving.mjs --image <tag>   a built image, nginx's `landing` or
//                                          our own server's `homepage`
//
// One table of expectations for both servers. Where nginx is known to answer
// otherwise, the row says so with `nginx(...)` and the reason, and the run
// prints it; those reasons are research R3 and R4 of spec 130, and nothing
// else may differ. Starts three containers (telemetry on, off and redirected)
// on free ports and removes them.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { request } from "node:http";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { brotliDecompressSync, gunzipSync } from "node:zlib";

const { values: flags } = parseArgs({ options: { image: { type: "string" } } });

const HERE = new URL(".", import.meta.url).pathname;
const ROOT = resolve(HERE, "../../..");
const DIST = resolve(HERE, "../dist");
const DEMO = join(ROOT, "data/demo");
const TEMPLATE = resolve(HERE, "../nginx.conf.template");
const GITHUB_AUTH = resolve(HERE, "../github-auth.sh");

const KEPT = "public, max-age=31536000, immutable";
const ENDPOINT = "https://telemetry.thunderforge.dev";

/** What `docker run` needs besides the telemetry settings. */
const stockNginx = () => {
  for (const need of [join(DIST, "index.html"), join(DEMO, "engine.json")]) {
    if (!existsSync(need)) throw new Error(`check-serving: ${need} is missing; build first`);
  }
  return {
    // The defaults the Dockerfile's `landing` stage sets.
    env: {
      GITHUB_TOKEN: "",
      NGINX_ENTRYPOINT_LOCAL_RESOLVERS: "1",
      TELEMETRY: "true",
      THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT: ENDPOINT,
      THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE: "1.0",
    },
    before: [
      "-v", `${TEMPLATE}:/etc/nginx/templates/default.conf.template:ro`,
      "-v", `${GITHUB_AUTH}:/docker-entrypoint.d/40-github-auth.sh:ro`,
      // A bind cannot be made inside a read-only bind, so both trees go under
      // /srv and the web root links to them, as the image's two COPYs lay out.
      "-v", `${DIST}:/srv/landing:ro`,
      "-v", `${DEMO}:/srv/demo:ro`,
      "--entrypoint", "sh",
    ],
    image: "nginx:stable-alpine",
    after: [
      "-c",
      "rm -rf /usr/share/nginx/html/* && ln -s /srv/landing/* /usr/share/nginx/html/ " +
        "&& ln -s /srv/demo /usr/share/nginx/html/demo " +
        '&& exec /docker-entrypoint.sh nginx -g "daemon off;"',
    ],
  };
};
const target = flags.image ? { env: {}, before: [], image: flags.image, after: [] } : stockNginx();

const docker = (...args) =>
  execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();

/** One raw request: no decoding and no path clean-up, so it sees the wire. */
const ask = (port, path, { method = "GET", ...headers } = {}) =>
  new Promise((done, fail) => {
    const req = request({ host: "127.0.0.1", port, path, method, headers, agent: false }, (res) => {
      const chunks = [];
      res.on("data", (c) => chunks.push(c));
      res.on("error", fail);
      res.on("end", () =>
        done({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }),
      );
    });
    req.on("error", fail);
    req.end();
  });

const containers = [];
const start = async (env) => {
  const name = `tf-check-serving-${process.pid}-${containers.length}`;
  containers.push(name);
  const settings = Object.entries({ ...target.env, ...env }).flatMap(([k, v]) => ["-e", `${k}=${v}`]);
  docker("run", "-d", "--name", name, "-p", "127.0.0.1::8080", ...settings, ...target.before, target.image, ...target.after);
  const port = Number(docker("port", name, "8080/tcp").split("\n")[0].split(":").pop());
  for (let i = 0; i < 100; i++) {
    const up = await ask(port, "/healthz").then((r) => r.status === 200, () => false);
    if (up) return { name, port };
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`check-serving: ${target.image} did not come up\n${docker("logs", name)}`);
};

let isNginx = false;
const problems = [];
const exceptions = new Map();

/** nginx's own answer, and the row of R3 or R4 that accepts it. */
class Nginx {
  constructor(value, why) {
    Object.assign(this, { value, why });
  }
}
const nginx = (value, why) => new Nginx(value, why);

const matches = (actual, wanted) =>
  wanted instanceof RegExp ? wanted.test(String(actual ?? "")) : actual === wanted;

/** `wanted` is the contract; `other`, if given, is what nginx says instead. */
const expect = (what, actual, wanted, other) => {
  const accepted = isNginx && other instanceof Nginx;
  const value = accepted ? other.value : wanted;
  const ok = matches(actual, value);
  if (accepted && ok) exceptions.set(other.why, [...(exceptions.get(other.why) ?? []), what]);
  if (!ok) problems.push(what);
  console.log(`${ok ? "ok  " : "FAIL"} ${what}: ${actual}${ok ? "" : ` (wanted ${value})`}`);
};

const HEADERS = "R4: nginx leaves some of the security headers off some answers";
const PAGE = "R3: nginx says nothing about caching the demo's page";
const FOLDER = "R4: nginx refuses a folder's address with 403";
const COPIES = "R4: nginx sends brotli copies of hashed files only";
const METHOD = "R4: nginx answers a served config, a redirect and a health check to any method";

const homepagePolicy = (origin) =>
  "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; " +
  "img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self'; " +
  `connect-src 'self'${origin}; frame-ancestors 'none'; base-uri 'self'; form-action 'none'`;
const demoPolicy = (origin) => `connect-src 'self' data: blob:${origin}`;
/** nginx writes an empty origin as a space; a policy does not care. */
const policy = (answer) =>
  answer.headers["content-security-policy"]?.replace(/ +/g, " ").replace(/ ;/g, ";").trim();

/** Status, caching, type and the three security headers of one answer. */
const expectAnswer = (what, answer, wanted, other = {}) => {
  const demo = wanted.demo ?? false;
  expect(`${what}: status`, answer.status, wanted.status, other.status);
  if ("cache" in wanted) expect(`${what}: Cache-Control`, answer.headers["cache-control"], wanted.cache, other.cache);
  if ("type" in wanted) expect(`${what}: Content-Type`, answer.headers["content-type"], wanted.type);
  expect(`${what}: nosniff`, answer.headers["x-content-type-options"], "nosniff", other.nosniff);
  expect(
    `${what}: Referrer-Policy`,
    answer.headers["referrer-policy"],
    "strict-origin-when-cross-origin",
    other.referrer,
  );
  const origin = ` ${ENDPOINT}`;
  expect(`${what}: policy`, policy(answer), demo ? demoPolicy(origin) : homepagePolicy(origin), other.policy);
};

const none = nginx(undefined, HEADERS);
const bare = { referrer: none, policy: none };

const checkAddresses = async (get, engine, landingJs) => {
  const wasm = `/demo/${engine.wasm}`;
  const page = { status: 200, type: /^text\/html/, cache: "no-cache" };
  const json = { status: 200, type: "application/json", cache: "no-store" };
  const miss = { status: 404 };

  expectAnswer("/", await get("/"), page);
  expectAnswer("/room/ (a folder)", await get("/room/"), miss, { status: nginx(403, FOLDER) });
  expectAnswer("an address with no file", await get("/nothing-here"), miss);
  expectAnswer("a landing script", await get(landingJs), { status: 200, type: /^(text|application)\/javascript/, cache: KEPT }, bare);
  expectAnswer("a missing asset", await get("/assets/nothing-here.js"), { ...miss, cache: undefined }, bare);
  expectAnswer("/telemetry.json", await get("/telemetry.json"), json, bare);

  const demo = { ...page, demo: true };
  expectAnswer("/demo/", await get("/demo/"), demo, { cache: nginx(undefined, PAGE) });
  expectAnswer("a page of the demo", await get("/demo/world/demo/play"), demo, { cache: nginx(undefined, PAGE) });
  expectAnswer("the engine", await get(wasm), { status: 200, type: "application/wasm", cache: KEPT, demo: true }, bare);
  expectAnswer("a missing demo asset", await get("/demo/assets/nothing-here.js"), { ...miss, cache: undefined, demo: true }, bare);
  expectAnswer("engine.json", await get("/demo/engine.json"), { status: 200, type: "application/json", cache: "no-cache", demo: true }, bare);
  expectAnswer("/demo/telemetry.json", await get("/demo/telemetry.json"), { ...json, demo: true }, bare);

  const redirect = await get("/demo");
  expectAnswer("/demo", redirect, { status: 301, demo: true }, { nosniff: none, referrer: none });
  expect("/demo: Location", redirect.headers.location, "/demo/");

  const health = await get("/healthz");
  expect("/healthz: body", health.body.toString(), "ok\n");
};

const checkEncodings = async (get, engine, landingJs) => {
  for (const [what, path, type, size] of [
    ["engine wasm", `/demo/${engine.wasm}`, "application/wasm", engine.bytes],
    ["engine js", `/demo/${engine.js}`, /^(text|application)\/javascript/],
    ["landing js", landingJs, /^(text|application)\/javascript/],
  ]) {
    const plain = await get(path);
    expect(`${what}, plain: Content-Encoding`, plain.headers["content-encoding"], undefined);
    expect(`${what}, plain: Accept-Ranges`, plain.headers["accept-ranges"], "bytes");
    const br = await get(path, { "accept-encoding": "gzip, deflate, br, zstd" });
    const gz = await get(path, { "accept-encoding": "gzip" });
    for (const [encoding, answer, decode] of [["br", br, brotliDecompressSync], ["gzip", gz, gunzipSync]]) {
      expect(`${what}, ${encoding}: status`, answer.status, 200);
      expect(`${what}, ${encoding}: Content-Encoding`, answer.headers["content-encoding"], encoding);
      expect(`${what}, ${encoding}: Content-Type`, answer.headers["content-type"], type);
      expect(`${what}, ${encoding}: Cache-Control`, answer.headers["cache-control"], KEPT);
      expect(`${what}, ${encoding}: Vary`, answer.headers.vary, /accept-encoding/i);
      expect(`${what}, ${encoding}: decodes to the plain file`, decode(answer.body).equals(plain.body), true);
    }
    expect(`${what}, gzip: weak ETag`, gz.headers.etag, /^W\//);
    if (size) {
      expect(`${what}, br: bytes`, br.body.length, size.br);
      expect(`${what}, plain: bytes`, plain.body.length, size.raw);
    }
  }
  const page = await get("/", { "accept-encoding": "gzip, br" });
  expect("the page, gzip or br: Content-Encoding", page.headers["content-encoding"], "br", nginx("gzip", COPIES));
  const picky = await get("/", { "accept-encoding": "identity;q=0" });
  expect("the page, every encoding refused: status", picky.status, 200);
};

const checkMethodsAndCopies = async (get, engine, landingJs) => {
  const wasm = `/demo/${engine.wasm}`;
  for (const path of ["/", landingJs, wasm]) {
    const full = await get(path);
    const head = await get(path, { method: "HEAD" });
    expect(`HEAD ${path}: status`, head.status, 200);
    expect(`HEAD ${path}: no body`, head.body.length, 0);
    expect(`HEAD ${path}: Content-Length`, head.headers["content-length"], String(full.body.length));

    const again = await get(path, { "if-none-match": full.headers.etag });
    expect(`${path}, a current copy: status`, again.status, 304);
    expect(`${path}, a current copy: Cache-Control`, again.headers["cache-control"], path === "/" ? "no-cache" : KEPT);
  }
  for (const path of ["/", "/demo/", wasm]) {
    expect(`POST ${path}: status`, (await get(path, { method: "POST" })).status, 405);
  }
  for (const [path, answer] of [["/telemetry.json", 200], ["/healthz", 200], ["/demo", 301]]) {
    expect(`POST ${path}: status`, (await get(path, { method: "POST" })).status, 405, nginx(answer, METHOD));
  }

  const whole = (await get(wasm)).body;
  const part = await get(wasm, { range: "bytes=4-11" });
  expect("a part of the engine: status", part.status, 206);
  expect("a part of the engine: Content-Range", part.headers["content-range"], `bytes 4-11/${whole.length}`);
  expect("a part of the engine: Cache-Control", part.headers["cache-control"], KEPT);
  expect("a part of the engine: its bytes", part.body.equals(whole.subarray(4, 12)), true);
  expect("a part past the end: status", (await get(wasm, { range: `bytes=${whole.length}-` })).status, 416);
  const stale = await get(wasm, { range: "bytes=4-11", "if-range": '"another"' });
  expect("a part of an older copy: the whole file", stale.status, 200);
};

const checkEscapes = async (get) => {
  for (const path of [
    "/../../../etc/passwd",
    "/%2e%2e/%2e%2e/%2e%2e/etc/passwd",
    "/..%2f..%2f..%2fetc%2fpasswd",
    "/%252e%252e/%252e%252e/etc/passwd",
    "/assets/../../../../etc/passwd",
    "/assets/..%2f..%2f..%2f..%2fetc%2fpasswd",
    "/demo/assets/..%2f..%2f..%2f..%2f..%2fetc%2fpasswd",
  ]) {
    const answer = await get(path);
    expect(`${path}: refused`, String(answer.status), /^40[04]$/);
    expect(`${path}: not the file`, answer.body.includes("root:"), false);
  }
};

const checkTelemetry = async (what, port, origin, wanted) => {
  for (const path of ["/telemetry.json", "/demo/telemetry.json"]) {
    const answer = await ask(port, path);
    expect(`${what} ${path}: Cache-Control`, answer.headers["cache-control"], "no-store");
    const { enabled, endpoint, tier, sampleRate, environment, instanceId } = JSON.parse(answer.body.toString());
    expect(
      `${what} ${path}`,
      JSON.stringify({ enabled, endpoint, tier, sampleRate, environment, instanceId }),
      JSON.stringify(wanted),
    );
  }
  expect(`${what} /: policy`, policy(await ask(port, "/")), homepagePolicy(origin));
  expect(`${what} /demo/: policy`, policy(await ask(port, "/demo/")), demoPolicy(origin));
};

try {
  const [on, off, redirected] = await Promise.all([
    start({}),
    start({ TELEMETRY: "false" }),
    start({ THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT: "https://otel.example.org/otlp" }),
  ]);
  const get = (path, headers) => ask(on.port, path, headers);

  const home = await get("/");
  isNginx = /^nginx/.test(home.headers.server ?? "");
  console.log(`check-serving: ${target.image}, ${isNginx ? "nginx" : "our own server"}`);

  // Without the demo's files, every address under /demo/ would still answer.
  const manifest = await get("/demo/engine.json");
  if (manifest.status !== 200 || !/json/.test(manifest.headers["content-type"])) {
    throw new Error("check-serving: the demo's files are missing (no /demo/engine.json)");
  }
  const engine = JSON.parse(manifest.body.toString());
  if (!engine.bytes.br) throw new Error("check-serving: engine.json has no bytes.br; run compress.mjs");
  const landingJs = home.body.toString().match(/\/assets\/index-[^"']+\.js/)?.[0];
  if (!landingJs) throw new Error("check-serving: the homepage loads no /assets/index-*.js");

  await checkAddresses(get, engine, landingJs);
  await checkEncodings(get, engine, landingJs);
  await checkMethodsAndCopies(get, engine, landingJs);
  await checkEscapes(get);

  const sends = (endpoint, tier) => ({ enabled: true, endpoint, tier, sampleRate: 1, environment: "production" });
  await checkTelemetry("telemetry on", on.port, ` ${ENDPOINT}`, sends(ENDPOINT, "anonymous"));
  await checkTelemetry("telemetry off", off.port, "", { enabled: false });
  await checkTelemetry(
    "telemetry redirected",
    redirected.port,
    " https://otel.example.org",
    sends("https://otel.example.org/otlp", "operator"),
  );

  if (isNginx) {
    // With no App and no token, github-auth.sh still writes the include, empty.
    expect(
      "nginx only, github auth with no App and no token",
      docker("exec", on.name, "cat", "/etc/nginx/github-auth.conf"),
      'map "" $github_auth {\n  default "";\n}',
    );
  }
} finally {
  for (const name of containers) {
    try {
      docker("rm", "-f", name);
    } catch {
      // It never started.
    }
  }
}

for (const [why, where] of exceptions) {
  console.log(`accepted difference, ${why}\n    ${where.join("\n    ")}`);
}
if (problems.length) {
  console.error(`check-serving: ${problems.length} failed\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log(`check-serving: ${target.image} serves the site as the contract says`);
