/**
 * A stand-in for D&D Beyond's sheet download (spec 118).
 *
 * No test ever reaches dndbeyond.com. A debug server build reads
 * `THUNDERFORGE_DNDBEYOND_TEST_ORIGIN` (loopback only; a release build
 * ignores it) and downloads sheets from here, through the same guarded fetch
 * it uses in production.
 *
 * It serves `/sheet-pdfs/<user>_<id>.pdf`, the path D&D Beyond uses, from a
 * small table of characters backed by the committed 5e sheet fixtures. An
 * unknown character answers 403 with XML, as the real site does.
 *
 * Controls, for the e2e specs (POST, JSON body):
 * - `/_control/character` `{ id, fixture, private? }`: add or replace one.
 * - `/_control/session` `{ value }`: the only `CobaltSession` that opens a
 *   private character; `{ value: null }` makes every session refused.
 * - `/_control/mode` `{ mode }`: `normal`, `html` (a web page instead of a
 *   PDF), `stall` (never answers) or `redirect-off-host`.
 * - `/_control/reset`: back to the starting table.
 * - `GET /_control/calls`: what arrived, with the cookie reduced to whether
 *   one was sent.
 */

import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const FIXTURES = join(ROOT, "packs/systems/dnd5e/sheet/tests/fixtures");

/** The starting table: id → which fixture, and whether it needs a sign-in. */
const STARTING = {
  170000001: { fixture: "fighter-5.pdf", private: false },
  170000002: { fixture: "cleric-7.pdf", private: false },
  170000003: { fixture: "fighter3-wizard2.pdf", private: true },
  170000009: { fixture: "not-a-ddb-sheet.pdf", private: false },
};

export function startDndBeyondStub(port) {
  let characters = structuredClone(STARTING);
  let session = "stub-cobalt-session-value-0001";
  let mode = "normal";
  const calls = [];

  const server = createServer((req, res) => {
    const url = new URL(req.url ?? "/", `http://127.0.0.1:${port}`);
    const path = url.pathname;
    const method = req.method ?? "GET";
    const cookie = /(?:^|;\s*)CobaltSession=([^;]+)/.exec(
      req.headers.cookie ?? "",
    )?.[1];

    let raw = "";
    req.on("data", (chunk) => {
      raw += chunk;
    });
    req.on("end", () => {
      const json = (status, payload) => {
        const text = JSON.stringify(payload);
        res.writeHead(status, { "Content-Type": "application/json" });
        res.end(text);
      };

      if (path.startsWith("/_control/")) {
        const body = raw ? JSON.parse(raw) : {};
        if (path === "/_control/calls") return json(200, calls);
        if (path === "/_control/reset") {
          characters = structuredClone(STARTING);
          session = "stub-cobalt-session-value-0001";
          mode = "normal";
          calls.length = 0;
          return json(200, { ok: true });
        }
        if (path === "/_control/character") {
          characters[body.id] = {
            fixture: body.fixture,
            private: body.private === true,
          };
          return json(200, { ok: true });
        }
        if (path === "/_control/session") {
          session = body.value ?? null;
          return json(200, { ok: true });
        }
        if (path === "/_control/mode") {
          mode = body.mode;
          return json(200, { ok: true });
        }
        return json(404, { error: "unknown control" });
      }

      calls.push({ method, path, withSession: cookie !== undefined });
      const match = /^\/sheet-pdfs\/([A-Za-z0-9_.-]+)_(\d+)\.pdf$/.exec(path);
      if (method !== "GET" || !match) {
        res.writeHead(404, { "Content-Type": "text/plain" });
        return res.end("not found");
      }

      if (mode === "stall") return; // never answers: the server times out
      if (mode === "redirect-off-host") {
        res.writeHead(302, { Location: "http://169.254.169.254/latest" });
        return res.end();
      }
      if (mode === "html") {
        res.writeHead(200, { "Content-Type": "text/html" });
        return res.end("<!doctype html><title>Sign in</title>");
      }

      const character = characters[match[2]];
      const denied = () => {
        res.writeHead(403, { "Content-Type": "application/xml" });
        res.end(
          '<?xml version="1.0"?><Error><Code>AccessDenied</Code></Error>',
        );
      };
      if (!character) return denied();
      if (character.private) {
        if (cookie === undefined) return denied();
        if (session === null || cookie !== session) {
          res.writeHead(401, { "Content-Type": "text/plain" });
          return res.end("unauthorized");
        }
      }
      const bytes = readFileSync(join(FIXTURES, character.fixture));
      res.writeHead(200, {
        "Content-Type": "application/pdf",
        "Content-Length": bytes.length,
      });
      res.end(bytes);
    });
  });

  return new Promise((resolve) => {
    server.listen(port, "127.0.0.1", () => {
      resolve({
        url: `http://127.0.0.1:${port}`,
        stop: () => new Promise((done) => server.close(() => done())),
      });
    });
  });
}

// Run directly: `node scripts/dndbeyond-stub.mjs 31600`.
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const port = Number(process.argv[2]);
  if (!Number.isInteger(port) || port <= 0) {
    process.stderr.write("usage: node scripts/dndbeyond-stub.mjs <port>\n");
    process.exit(1);
  }
  startDndBeyondStub(port).then((stub) => {
    process.stdout.write(`dndbeyond stub listening on ${stub.url}\n`);
  });
}
