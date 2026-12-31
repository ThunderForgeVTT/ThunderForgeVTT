// The homepage's window onto GitHub (/gh/*), checked over HTTP against a
// running image and a stand-in GitHub on loopback
// (specs/130-homepage-server/contracts/github-window.md).
//
//   node scripts/check-homepage-window.mjs --image <tag>
//
// Takes nginx's `landing` image or our own server's `homepage`. One table of
// expectations for both: where nginx is known to answer otherwise the row says
// so with `nginx(...)` and the reason, a row of research R4 of spec 130.
//
// Containers use the host's network, so the stand-in stays on loopback and
// nginx's ports 8080 and 8081 must be free. Nothing contacts GitHub, and every
// credential is made up here. An answer going stale takes ten minutes, so that
// is left to the server's own tests, which move the clock.
import { execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync, randomBytes, verify } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, request } from "node:http";
import { connect, createServer as createListener } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

const { values: flags } = parseArgs({ options: { image: { type: "string" } } });
if (!flags.image) {
  console.error("usage: node scripts/check-homepage-window.mjs --image <tag>");
  process.exit(2);
}
const TEMPLATE = resolve(import.meta.dirname, "../apps/landing/nginx.conf.template");
const REPO = "/repos/ThunderForgeVTT/ThunderForgeVTT";
/** Longer than our server waits for GitHub (10 s), shorter than nginx (60 s). */
const PATIENCE = 13_000;

const docker = (...args) =>
  execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

const isNginx = docker("image", "inspect", "-f", "{{json .Config.Env}}", flags.image).includes("NGINX_VERSION=");

// ---- the stand-in GitHub ----------------------------------------------------

const seen = [];
/** What a page of stargazers does instead of answering well. */
const trouble = new Map([
  [41, 401],
  [43, 403],
  [44, 404],
  [49, 429],
  [50, 500],
  [30, "redirects"],
  [51, "breaks off"],
  [52, "stalls"],
]);
const SLOW_PAGE = 20;
const GITHUB_SAID = "words only GitHub would use";
const minted = `ghs_${randomBytes(18).toString("hex")}`;

const github = createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", async () => {
    seen.push({
      method: req.method,
      url: req.url,
      headers: req.headers,
      body: Buffer.concat(chunks).toString(),
    });
    const json = (status, value) => {
      res.writeHead(status, {
        "Content-Type": "application/json; charset=utf-8",
        "Cache-Control": "private, max-age=60",
        ETag: '"from-github"',
        Link: '<https://api.github.com/next>; rel="next"',
        "Set-Cookie": "from=github",
        "X-GitHub-Request-Id": "from-github",
        "X-RateLimit-Remaining": "4999",
      });
      res.end(JSON.stringify(value));
    };
    if (req.url === `${REPO}/installation`) return json(200, { id: 77 });
    if (req.url === "/app/installations/77/access_tokens") {
      const expires = new Date(Date.now() + 3_600_000).toISOString().replace(/\.\d+/, "");
      return json(201, { token: minted, expires_at: expires });
    }
    const page = Number(new URL(req.url, "http://github").searchParams.get("page"));
    const wrong = trouble.get(page);
    if (wrong === "stalls") return undefined;
    if (wrong === "breaks off") return req.socket.destroy();
    if (wrong === "redirects") {
      res.writeHead(302, { Location: "https://elsewhere.example/" });
      return res.end();
    }
    if (wrong) return json(wrong, { message: GITHUB_SAID });
    if (page === SLOW_PAGE) await sleep(400);
    return json(200, { asked: req.url });
  });
});
await new Promise((done) => github.listen(0, "127.0.0.1", done));
const GITHUB = `127.0.0.1:${github.address().port}`;
const asked = (url) => seen.filter((r) => r.url === url);
const stars = (page) => `${REPO}/stargazers?per_page=100&page=${page}`;

// ---- the image under test ---------------------------------------------------

const scratch = mkdtempSync(join(tmpdir(), "tf-check-window-"));
const containers = [];

/** The template with GitHub's address changed, and nothing else. */
const nginxTemplate = () => {
  let text = readFileSync(TEMPLATE, "utf8");
  const change = (from, to, times) => {
    const found = text.split(from).length - 1;
    if (found !== times) {
      throw new Error(`check-homepage-window: "${from}" is in the template ${found} times, not ${times}`);
    }
    text = text.replaceAll(from, to);
  };
  change("server api.github.com:443 resolve;", `server ${GITHUB} resolve;`, 1);
  change("proxy_pass https://github_api$gh;", "proxy_pass http://github_api$gh;", 3);
  const path = join(scratch, "default.conf.template");
  writeFileSync(path, text, { mode: 0o644 });
  return path;
};

const freePort = () =>
  new Promise((done, fail) => {
    const probe = createListener();
    probe.on("error", fail);
    probe.listen(0, "127.0.0.1", () => {
      const { port } = probe.address();
      probe.close(() => done(port));
    });
  });
const inUse = (port) =>
  new Promise((done) => {
    const socket = connect(port, "127.0.0.1");
    socket.on("connect", () => done(true) || socket.destroy());
    socket.on("error", () => done(false));
  });

const ask = (port, path, { method = "GET", ...headers } = {}) =>
  new Promise((done, fail) => {
    const req = request({ host: "127.0.0.1", port, path, method, headers, agent: false }, (res) => {
      const chunks = [];
      res.on("data", (c) => chunks.push(c));
      res.on("error", fail);
      res.on("end", () => {
        clearTimeout(limit);
        done({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks).toString() });
      });
    });
    const limit = setTimeout(() => {
      done({ status: "no answer", headers: {}, body: "" });
      req.destroy();
    }, PATIENCE);
    req.on("error", (error) => {
      clearTimeout(limit);
      fail(error);
    });
    req.end();
  });

/** Runs `checks` against a fresh container; returns everything it logged. */
const withServer = async (env, checks) => {
  const name = `tf-check-window-${process.pid}-${containers.length}`;
  let port = 8080;
  let settings = env;
  let mount = [];
  if (isNginx) {
    for (const needed of [8080, 8081]) {
      if (await inUse(needed)) {
        throw new Error(`check-homepage-window: port ${needed} is in use, and nginx's template needs it`);
      }
    }
    mount = ["-v", `${nginxTemplate()}:/etc/nginx/templates/default.conf.template:ro`];
  } else {
    port = await freePort();
    settings = {
      ...env,
      LANDING_LISTEN: `127.0.0.1:${port}`,
      LANDING_METRICS_LISTEN: `127.0.0.1:${await freePort()}`,
      LANDING_GITHUB_API: `http://${GITHUB}`,
    };
  }
  containers.push(name);
  const given = Object.entries(settings).flatMap(([k, v]) => ["-e", `${k}=${v}`]);
  docker("run", "-d", "--name", name, "--network", "host", ...given, ...mount, flags.image);
  // Both streams: nginx and our server do not agree on which one to log to.
  const log = () => execFileSync("sh", ["-c", `docker logs ${name} 2>&1`], { encoding: "utf8" });
  let up = false;
  for (let i = 0; i < 100 && !up; i++) {
    up = await ask(port, "/healthz").then((r) => r.status === 200, () => false);
    if (!up) await sleep(100);
  }
  if (!up) throw new Error(`check-homepage-window: ${flags.image} did not come up\n${log()}`);
  await checks((path, options) => ask(port, path, options));
  const said = log();
  docker("rm", "-f", name);
  return said;
};

// ---- expectations -----------------------------------------------------------

const problems = [];
const exceptions = new Map();
class Nginx {
  constructor(value, why) {
    Object.assign(this, { value, why });
  }
}
const nginx = (value, why) => new Nginx(value, why);
/** `wanted` is the contract; `other`, if given, is what nginx says instead. */
const expect = (what, actual, wanted, other) => {
  const accepted = isNginx && other instanceof Nginx;
  const value = accepted ? other.value : wanted;
  const ok = actual === value;
  if (accepted && ok) exceptions.set(other.why, [...(exceptions.get(other.why) ?? []), what]);
  if (!ok) problems.push(what);
  console.log(`${ok ? "ok  " : "FAIL"} ${what}: ${actual}${ok ? "" : ` (wanted ${value})`}`);
};

const ERRORS = "R4: nginx passes GitHub's failure on, or its own page, instead of the fixed body";
const HEADERS = "R4: nginx passes on GitHub's headers it was not told to hide";
const VISITOR = "R4: nginx sends GitHub the visitor's own headers it was not told to replace";
const PAGE = "R4: nginx's own 400 page may be kept by a browser for five minutes";
const SLOW = "R4: nginx waits 60 seconds for GitHub, not 10";

const FIXED = '{"error":"github_unavailable"}';
const KEPT = "public, max-age=300";
/** nginx adds its header to GitHub's own; Node joins the two with a comma. */
const BOTH = `private, max-age=60, ${KEPT}`;

const checkGood = async (get, authorization) => {
  const visitor = {
    Cookie: "who=visitor",
    Authorization: "Bearer the-visitors",
    "User-Agent": "visitors-browser",
    Accept: "text/html",
    "X-Forwarded-For": "203.0.113.9",
    Referer: "https://somewhere.example/",
  };
  const rows = [
    ["/gh/repo", REPO],
    ["/gh/contributors", `${REPO}/contributors?per_page=100`],
    ["/gh/stargazers?page=1", stars(1)],
    ["/gh/stargazers?page=99", stars(99)],
    ["/gh/stargazers?per_page=5&page=2&page=3&x=y", stars(2)],
  ];
  for (const [path, upstream] of rows) {
    const first = await get(path, visitor);
    expect(`${path} status`, first.status, 200);
    expect(`${path} body`, first.body, JSON.stringify({ asked: upstream }));
    expect(`${path} type`, first.headers["content-type"], "application/json; charset=utf-8");
    expect(`${path} caching`, first.headers["cache-control"], KEPT, nginx(BOTH, HEADERS));
    expect(`${path} nosniff`, first.headers["x-content-type-options"], "nosniff");
    expect(`${path} first X-Cache`, first.headers["x-cache"], "MISS");
    const leaked = ["etag", "link", "set-cookie", "x-github-request-id", "x-ratelimit-remaining"];
    expect(
      `${path} GitHub's headers passed on`,
      leaked.filter((name) => first.headers[name]).join(" "),
      "",
      nginx("etag x-github-request-id", HEADERS),
    );
    expect(`${path} second X-Cache`, (await get(path)).headers["x-cache"], "HIT");
    expect(`${path} times GitHub was asked`, asked(upstream).length, 1);
  }
  const sent = asked(REPO)[0].headers;
  expect("sent to GitHub, accept", sent.accept, "application/vnd.github+json");
  expect("sent to GitHub, user-agent", sent["user-agent"], "thunderforge.dev");
  expect("sent to GitHub, authorization", sent.authorization, authorization);
  const ours = ["accept", "authorization", "connection", "host", "user-agent"];
  expect(
    "sent to GitHub, anything else",
    Object.keys(sent).filter((name) => !ours.includes(name)).sort().join(" "),
    "",
    nginx("referer x-forwarded-for", VISITOR),
  );
  const head = await get("/gh/repo", { method: "HEAD" });
  expect("HEAD /gh/repo", `${head.status} ${head.body.length}`, "200 0");
};

const checkRefused = async (get) => {
  const before = seen.length;
  for (const query of ["", "?page=", "?page=0", "?page=01", "?page=100", "?page=-1", "?page=1x", "?page=%31", "?Xpage=1"]) {
    const path = `/gh/stargazers${query}`;
    const answer = await get(path);
    expect(`${path} status`, answer.status, 400);
    expect(`${path} caching`, answer.headers["cache-control"], "no-store", nginx(KEPT, PAGE));
  }
  for (const path of ["/gh/", "/gh/other", "/gh/repo/", "/gh/stargazers/1", "/gh/repo%2f..%2fuser"]) {
    expect(`${path} status`, (await get(path)).status, 404);
  }
  expect("GitHub asked for any of those", seen.length - before, 0);
};

const checkMethods = async (get) => {
  for (const path of ["/gh/repo", "/gh/contributors", "/gh/stargazers?page=1"]) {
    for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
      const before = seen.length;
      expect(`${method} ${path} status`, (await get(path, { method })).status, 405);
      expect(`${method} ${path} reaches GitHub as`, seen.slice(before).map((r) => r.method).join(" "), "");
    }
  }
};

const checkCrowd = async (get) => {
  const path = `/gh/stargazers?page=${SLOW_PAGE}`;
  const answers = await Promise.all(Array.from({ length: 40 }, () => get(path)));
  expect("40 at once, answered 200", answers.filter((a) => a.status === 200).length, 40);
  expect("40 at once, times GitHub was asked", asked(stars(SLOW_PAGE)).length, 1);
};

const checkTrouble = async (get) => {
  const rows = [
    [41, 401, 401],
    [43, 403, 403],
    [44, 404, 404],
    [49, 429, 429],
    [50, 502, 500],
    [30, 502, 302],
    [51, 502, 502],
    [52, 504, "no answer"],
  ];
  // Side by side: one of them takes ten seconds.
  await Promise.all(
    rows.map(async ([page, wanted, nginxSays]) => {
      const what = `GitHub ${trouble.get(page)}`;
      const answered = Number.isInteger(trouble.get(page));
      const path = `/gh/stargazers?page=${page}`;
      const first = await get(path);
      const why = page === 52 ? SLOW : ERRORS;
      const other = wanted === nginxSays ? undefined : nginx(nginxSays, why);
      expect(`${what}, status`, first.status, wanted, other);
      if (isNginx && page === 52) return;
      expect(`${what}, first X-Cache`, first.headers["x-cache"], "MISS");
      expect(`${what}, fixed body`, first.body === FIXED, true, nginx(false, ERRORS));
      expect(`${what}, caching`, first.headers["cache-control"], "no-store", nginx(answered ? BOTH : KEPT, ERRORS));
      expect(`${what}, nosniff`, first.headers["x-content-type-options"], "nosniff");
      const again = await get(path);
      expect(`${what}, again`, again.status, wanted, other);
      expect(`${what}, second X-Cache`, again.headers["x-cache"], "HIT");
      expect(`${what}, times GitHub was asked`, asked(stars(page)).length, 1);
    }),
  );
};

const checkApp = async () => {
  const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const pem = privateKey.export({ type: "pkcs1", format: "pem" });
  const env = {
    LANDING_GITHUB_APP_CLIENT_ID: "Iv1.check",
    LANDING_GITHUB_APP_PRIVATE_KEY_BASE64: Buffer.from(pem).toString("base64"),
  };
  seen.length = 0;
  const log = await withServer(env, async (get) => {
    expect("App, /gh/repo status", (await get("/gh/repo")).status, 200);
  });
  const [installation] = asked(`${REPO}/installation`);
  const [exchange] = asked("/app/installations/77/access_tokens");
  const assertion = installation?.headers.authorization?.replace("Bearer ", "") ?? "";
  const [head, claims, signature] = assertion.split(".");
  const signed = verify("RSA-SHA256", Buffer.from(`${head}.${claims}`), publicKey, Buffer.from(signature ?? "", "base64url"));
  expect("App, the assertion is signed with its key", signed, true);
  expect("App, token asked for with", exchange?.method, "POST");
  expect(
    "App, the token's scope",
    JSON.stringify(JSON.parse(exchange?.body || "{}")),
    '{"repositories":["ThunderForgeVTT"],"permissions":{"metadata":"read","contents":"write"}}',
  );
  expect("App, GitHub was asked with that token", asked(REPO)[0]?.headers.authorization === `Bearer ${minted}`, true);
  const body = pem.split("\n")[2];
  const secrets = [minted, assertion, body, env.LANDING_GITHUB_APP_PRIVATE_KEY_BASE64];
  expect("App, secrets in the log", secrets.filter((s) => log.includes(s)).length, 0);
};

console.log(`${flags.image} is ${isNginx ? "nginx" : "our own server"}; the stand-in GitHub is ${GITHUB}`);
if (isNginx) {
  const digest = createHash("sha256").update(readFileSync(TEMPLATE)).digest("hex").slice(0, 12);
  console.log(`nginx runs this checkout's template (${digest}) with only GitHub's address changed to the stand-in's`);
}

try {
  const token = `github_pat_${randomBytes(18).toString("hex")}`;
  const log = await withServer({ GITHUB_TOKEN: token }, async (get) => {
    await checkGood(get, `Bearer ${token}`);
    await checkRefused(get);
    await checkMethods(get);
    await checkCrowd(get);
    await checkTrouble(get);
  });
  expect("the token in the log", log.includes(token), false);

  seen.length = 0;
  await withServer({}, async (get) => {
    expect("no credential, /gh/repo status", (await get("/gh/repo")).status, 200);
    expect("no credential, authorization sent", asked(REPO)[0]?.headers.authorization, undefined);
  });

  if (isNginx) console.log("not checked: nginx's App sign-in, whose script names GitHub's address itself");
  else await checkApp();
} finally {
  for (const name of containers) {
    try {
      docker("rm", "-f", name);
    } catch {
      // It never started.
    }
  }
  rmSync(scratch, { recursive: true, force: true });
  github.closeAllConnections();
  github.close();
}

for (const [why, where] of exceptions) {
  console.log(`accepted difference, ${why}\n    ${where.join("\n    ")}`);
}
if (problems.length) {
  console.error(`check-homepage-window: ${problems.length} failed\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log(`check-homepage-window: ${flags.image} shows GitHub as the contract says`);
