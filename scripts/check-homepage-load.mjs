// Speed, memory and size of our own homepage server beside nginx's
// (specs/130-homepage-server/quickstart.md step 4, SC-007 and SC-008).
//
//   node scripts/check-homepage-load.mjs --nginx <tag> --image <tag>
//
// Both images run at once on the same pinned cores and take turns, so whatever
// else the machine is doing falls on both. Both are asked the same number of
// times a second, far more than the site gets, and a time is from the request
// to the answer's last byte. An image passes a row when the median of its
// rounds is no higher than nginx's by more than nginx's own rounds differ.
//
// "Flat out" is how many answers a second each gives when every connection
// asks again at once. It is there to be read, and decides nothing: the two
// are then under different loads.
//
// Host network, as check-homepage-window.mjs: the stand-in GitHub stays on
// loopback, and nginx's ports 8080 and 8081 must be free.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { Worker, isMainThread, parentPort } from "node:worker_threads";

// ---- the load, in worker threads --------------------------------------------

/** Asks for `path` until `until`, and puts the times in `times`. */
const visitor = async (what) => {
  while (performance.now() < what.until) await connection(what);
};

/** One connection's requests. nginx closes one after a thousand answers, and
 * says so; the next starts afresh, and connecting is in nobody's times. */
const connection = ({ port, path, encoding, have, every, until, times }) =>
  new Promise((done, fail) => {
    const ask = `GET ${path} HTTP/1.1\r\nHost: thunderforge.dev\r\n${encoding ? `Accept-Encoding: ${encoding}\r\n` : ""}${have ? `If-None-Match: ${have}\r\n` : ""}\r\n`;
    const socket = connect({ port, host: "127.0.0.1", noDelay: true });
    let late = false;
    let sent, head, left, chunked, last, tail;
    let due = performance.now() + Math.random() * every;
    const next = () => {
      const early = due - performance.now();
      if (every && early > 0) return setTimeout(next, early);
      head = Buffer.alloc(0);
      left = null;
      tail = "";
      // A late timer is not the server's doing; a late answer before this is.
      sent = every && late ? due : performance.now();
      due += every;
      socket.write(ask);
    };
    const finished = () => {
      const now = performance.now();
      times.push(now - sent);
      late = now > due;
      if (now < until && !last) next();
      else done(socket.destroy());
    };
    socket.on("connect", next);
    socket.on("error", fail);
    socket.on("close", () =>
      fail(new Error(`${path}: the server closed the connection`)),
    );
    socket.on("data", (data) => {
      if (left === null) {
        head = Buffer.concat([head, data]);
        const end = head.indexOf("\r\n\r\n");
        if (end < 0) return;
        const text = head.subarray(0, end).toString();
        if (!text.startsWith(`HTTP/1.1 ${have ? 304 : 200}`))
          return fail(new Error(`${path}: ${text.split("\r\n")[0]}`));
        chunked = /^transfer-encoding: *chunked/im.test(text);
        last = /^connection: *close/im.test(text);
        left = have
          ? 0
          : chunked
            ? Infinity
            : Number(/^content-length: *(\d+)/im.exec(text)[1]);
        data = head.subarray(end + 4);
      }
      if (chunked) {
        tail = (tail + data.subarray(-8).toString("latin1")).slice(-8);
        if (tail.endsWith("0\r\n\r\n")) finished();
      } else {
        left -= data.length;
        if (left === 0) finished();
      }
    });
  });

if (!isMainThread) {
  parentPort.on("message", async ({ connections, ms, ...what }) => {
    const times = [];
    const until = performance.now() + ms;
    try {
      await Promise.all(
        Array.from({ length: connections }, () =>
          visitor({ ...what, until, times }),
        ),
      );
      parentPort.postMessage({ times });
    } catch (error) {
      parentPort.postMessage({ error: error.message });
    }
  });
} else {
  // ---- the two images -------------------------------------------------------

  const { values: flags } = parseArgs({
    options: {
      image: { type: "string" },
      nginx: { type: "string" },
      rounds: { type: "string", default: "6" },
      // To see how much of a difference is nginx's sendfile, which gives the
      // kernel a file's pages where a program of ours copies them.
      "no-sendfile": { type: "boolean", default: false },
    },
  });
  if (!flags.image || !flags.nginx) {
    console.error(
      "usage: node scripts/check-homepage-load.mjs --nginx <tag> --image <tag> [--rounds 6] [--no-sendfile]",
    );
    process.exit(2);
  }
  const ROUNDS = Number(flags.rounds);
  const ROUND_MS = 600;
  const WORKERS = 4;
  const CORES = "0-3";
  const MEMORY_LIMIT_MB = 64;
  const TEMPLATE = resolve(
    import.meta.dirname,
    "../apps/landing/nginx.conf.template",
  );

  const docker = (...args) =>
    execFileSync("docker", args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    }).trim();
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  const mb = (bytes) => bytes / 1024 / 1024;
  const median = (list) => at(list, 0.5);
  const at = (list, share) =>
    [...list].sort((a, b) => a - b)[
      Math.min(list.length - 1, Math.floor(list.length * share))
    ];

  const github = createServer((req, res) => {
    res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
    res.end(
      JSON.stringify({
        stargazers_count: 1234,
        asked: req.url,
        padding: "x".repeat(6000),
      }),
    );
  });
  await new Promise((done) => github.listen(0, "127.0.0.1", done));
  const GITHUB = `127.0.0.1:${github.address().port}`;
  const freePort = () =>
    new Promise((done) => {
      const probe = createServer().listen(0, "127.0.0.1", () => {
        const { port } = probe.address();
        probe.close(() => done(port));
      });
    });

  const scratch = mkdtempSync(join(tmpdir(), "tf-check-load-"));
  const names = [];
  const workers = [];
  const start = async (image, port, ...given) => {
    const name = `tf-check-load-${process.pid}-${names.length}`;
    names.push(name);
    docker(
      "run",
      "-d",
      "--name",
      name,
      "--network",
      "host",
      "--cpuset-cpus",
      CORES,
      ...given,
      image,
    );
    for (let i = 0; ; i++) {
      const up = await fetch(`http://127.0.0.1:${port}/healthz`).then(
        (r) => r.ok,
        () => false,
      );
      if (up) break;
      if (i === 100)
        throw new Error(`${image} did not come up\n${docker("logs", name)}`);
      await sleep(100);
    }
    const pid = docker("inspect", "-f", "{{.State.Pid}}", name);
    const group = `/sys/fs/cgroup${readFileSync(`/proc/${pid}/cgroup`, "utf8").trim().split("::")[1]}`;
    /** What the cluster counts against the limit: all but the idle file cache. */
    const memory = () => {
      const idle = Number(
        /^inactive_file (\d+)/m.exec(
          readFileSync(`${group}/memory.stat`, "utf8"),
        )[1],
      );
      const own = Number(
        /^anon (\d+)/m.exec(readFileSync(`${group}/memory.stat`, "utf8"))[1],
      );
      return {
        counted: mb(
          Number(readFileSync(`${group}/memory.current`, "utf8")) - idle,
        ),
        own: mb(own),
      };
    };
    const server = { image, port, memory, idle: memory(), counted: 0, own: 0 };
    server.sample = () => {
      const now = memory();
      server.counted = Math.max(server.counted, now.counted);
      server.own = Math.max(server.own, now.own);
    };
    return server;
  };

  const load = async (
    port,
    { path, encoding, connections, rate },
    have,
    ms,
  ) => {
    const each = connections / WORKERS;
    const all = await Promise.all(
      workers.map(
        (w) =>
          new Promise((done) => {
            w.once("message", done);
            w.postMessage({
              port,
              path,
              encoding,
              have,
              connections: each,
              every: rate ? (connections * 1000) / rate : 0,
              ms,
            });
          }),
      ),
    );
    const broken = all.find((a) => a.error);
    if (broken) throw new Error(broken.error);
    const times = all.flatMap((a) => a.times);
    return {
      p50: at(times, 0.5),
      p95: at(times, 0.95),
      rate: (times.length * 1000) / ms,
    };
  };

  try {
    let template = readFileSync(TEMPLATE, "utf8");
    for (const [from, to] of [
      ["server api.github.com:443 resolve;", `server ${GITHUB} resolve;`],
      ["proxy_pass https://github_api$gh;", "proxy_pass http://github_api$gh;"],
    ]) {
      if (!template.includes(from))
        throw new Error(`"${from}" is not in nginx's template`);
      template = template.replaceAll(from, to);
    }
    if (flags["no-sendfile"])
      template = template.replaceAll(
        /^server \{$/gm,
        "server {\n  sendfile off;",
      );
    const file = join(scratch, "default.conf.template");
    writeFileSync(file, template, { mode: 0o644 });

    const port = await freePort();
    const nginx = await start(
      flags.nginx,
      8080,
      "-v",
      `${file}:/etc/nginx/templates/default.conf.template:ro`,
    );
    const ours = await start(
      flags.image,
      port,
      "-e",
      `LANDING_LISTEN=127.0.0.1:${port}`,
      "-e",
      `LANDING_METRICS_LISTEN=127.0.0.1:${await freePort()}`,
      "-e",
      `LANDING_GITHUB_API=http://${GITHUB}`,
    );
    const servers = [nginx, ours];
    for (let i = 0; i < WORKERS; i++)
      workers.push(new Worker(new URL(import.meta.url)));

    const page = async (path) =>
      (await fetch(`http://127.0.0.1:${port}${path}`)).text();
    const script = /assets\/[^"]+\.js/.exec(await page("/"))[0];
    const engine = await (async () => {
      const main = /assets\/[^"]+\.js/.exec(await page("/demo/"))[0];
      const queue = [main],
        read = new Set();
      while (queue.length) {
        const name = queue.shift();
        if (read.has(name)) continue;
        read.add(name);
        const text = await page(`/demo/${name}`);
        const wasm = /engine_bg-[\w-]+\.wasm/.exec(text);
        if (wasm) return `/demo/assets/${wasm[0]}`;
        for (const [found] of text.matchAll(/[\w-]+\.js/g))
          queue.push(`assets/${found}`);
      }
      throw new Error("no engine in the demo's scripts");
    })();
    const cases = [
      {
        what: "homepage",
        path: "/",
        encoding: "gzip, br",
        connections: 32,
        rate: 6000,
      },
      {
        what: "homepage, not changed",
        path: "/",
        encoding: "gzip, br",
        connections: 32,
        rate: 6000,
        again: true,
      },
      {
        what: "script, brotli",
        path: `/${script}`,
        encoding: "gzip, br",
        connections: 32,
        rate: 4000,
      },
      {
        what: "script, plain",
        path: `/${script}`,
        connections: 32,
        rate: 2000,
      },
      {
        what: "engine, brotli",
        path: engine,
        encoding: "gzip, br",
        connections: 4,
        rate: 80,
      },
      { what: "map", path: "/maps/demo.webp", connections: 8, rate: 200 },
      {
        what: "/gh/repo",
        path: "/gh/repo",
        encoding: "gzip, br",
        connections: 32,
        rate: 6000,
      },
    ];

    const problems = [];
    const flatOut = [];
    console.log(
      `cores ${CORES}, ${ROUNDS} rounds of ${ROUND_MS} ms each, times in ms\n`,
    );
    console.log(
      "| Request | Size | Asked a second | | nginx | ours | nginx's rounds | ours' rounds | |\n|---|---|---|---|---|---|---|---|---|",
    );
    for (const what of cases) {
      const sizes = [];
      const tags = [];
      for (const s of servers) {
        const headers = { "Accept-Encoding": what.encoding ?? "identity" };
        const { request } = await import("node:http");
        sizes.push(
          await new Promise((done, fail) =>
            request(
              { host: "127.0.0.1", port: s.port, path: what.path, headers },
              (res) => {
                let size = 0;
                tags.push(what.again && res.headers.etag);
                res.on("data", (c) => (size += c.length));
                res.on("end", () =>
                  done(
                    `${res.headers["content-encoding"] ?? "plain"} ${(size / 1024).toFixed(0)} KB`,
                  ),
                );
              },
            )
              .on("error", fail)
              .end(),
          ),
        );
        await load(s.port, what, tags.at(-1), 300); // the first round is not anybody's first visit
      }
      const rounds = [[], []];
      for (let r = 0; r < ROUNDS; r++) {
        for (const i of r % 2 ? [1, 0] : [0, 1]) {
          const watch = setInterval(servers[i].sample, 50);
          rounds[i].push(await load(servers[i].port, what, tags[i], ROUND_MS));
          clearInterval(watch);
        }
      }
      const size = sizes[0] === sizes[1] ? sizes[0] : sizes.join(" / ");
      for (const key of ["p50", "p95"]) {
        const [theirs, mine] = rounds.map((list) => list.map((r) => r[key]));
        const spread = Math.max(...theirs) - Math.min(...theirs);
        const ok = median(mine) <= median(theirs) + spread;
        if (!ok) problems.push(`${what.what} ${key}`);
        const range = (l) =>
          `${Math.min(...l).toFixed(2)} to ${Math.max(...l).toFixed(2)}`;
        console.log(
          `| ${what.what} | ${size} | ${what.rate} | ${key} | ${median(theirs).toFixed(2)} | ${median(mine).toFixed(2)} | ${range(theirs)} | ${range(mine)} | ${ok ? "ok" : "SLOWER"} |`,
        );
      }
      const most = [[], []];
      for (let r = 0; r < 2; r++)
        for (const i of [0, 1]) {
          const watch = setInterval(servers[i].sample, 50);
          most[i].push(
            (await load(servers[i].port, { ...what, rate: 0 }, tags[i], 400))
              .rate,
          );
          clearInterval(watch);
        }
      flatOut.push(
        `| ${what.what} | ${most.map((l) => Math.max(...l).toFixed(0)).join(" | ")} |`,
      );
    }

    console.log(
      `\n| Flat out, answers a second | nginx | ours |\n|---|---|---|\n${flatOut.join("\n")}`,
    );
    console.log("\n| | nginx | ours | |\n|---|---|---|---|");
    const row = (what, key, unit, limit) => {
      const [a, b] = [key(nginx), key(ours)];
      const ok = b <= (limit ?? a);
      if (!ok) problems.push(what);
      console.log(
        `| ${what} | ${a.toFixed(1)} ${unit} | ${b.toFixed(1)} ${unit} | ${ok ? "ok" : "TOO MUCH"} |`,
      );
    };
    const imageSize = (s) =>
      Number(docker("image", "inspect", "-f", "{{.Size}}", s.image)) / 1e6;
    row("image size", imageSize, "MB");
    row("memory at start", (s) => s.idle.counted, "MB", MEMORY_LIMIT_MB);
    row(
      `peak memory under load (limit ${MEMORY_LIMIT_MB})`,
      (s) => s.counted,
      "MB",
      MEMORY_LIMIT_MB,
    );
    row("of which the program's own", (s) => s.own, "MB", MEMORY_LIMIT_MB);
    console.log(
      problems.length
        ? `\ncheck-homepage-load: over the limit: ${problems.join(", ")}`
        : "\ncheck-homepage-load: within every limit",
    );
    process.exitCode = problems.length ? 1 : 0;
  } finally {
    for (const w of workers) w.terminate();
    github.close();
    github.closeAllConnections();
    for (const name of names) docker("rm", "-f", name);
    rmSync(scratch, { recursive: true, force: true });
  }
}
