import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import zlib from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { createHtmlPlugin } from "vite-plugin-html";
import { viteStaticCopy } from "vite-plugin-static-copy";
import tailwindcss from "@tailwindcss/vite";

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// One stack per shard, so the ports and the proxy target cannot be constants.
//
// `scripts/e2e-parallel.mjs` runs several complete stacks side by side — each
// its own database, bucket, backend and frontend — so that the e2e suite can
// be split without the shards sharing mutable state. Every value below keeps
// its previous literal as the default, so a plain `pnpm dev` is unchanged and
// this is invisible to anyone not sharding.
const devPort = Number(process.env.THUNDERFORGE_WEB_PORT ?? 5173);
const backendOrigin =
  process.env.THUNDERFORGE_BACKEND_ORIGIN ?? "http://127.0.0.1:30000";

const brotli = promisify(zlib.brotliCompress);
const gzip = promisify(zlib.gzip);

// Spec 080 R4: a `.br` and a `.gz` beside every compressible built file, so
// the server sends a precompressed copy (which keeps `Accept-Ranges`) instead
// of compressing on the fly (which drops it). Only the hashed folders: their
// files never change at a given name, so the copies cannot go stale.
function precompress(outDir: string): Plugin {
  const compressible = /\.(js|css|wasm|json|svg|map)$/;
  return {
    name: "thunderforge-precompress",
    apply: "build",
    async closeBundle() {
      const files: string[] = [];
      for (const folder of ["entry", "chunks", "static"]) {
        const dir = path.join(outDir, "assets", folder);
        const names = await readdir(dir).catch(() => [] as string[]);
        for (const name of names) {
          if (compressible.test(name)) files.push(path.join(dir, name));
        }
      }
      await Promise.all(
        files.map(async (file) => {
          const bytes = await readFile(file);
          const [br, gz] = await Promise.all([
            brotli(bytes, {
              params: {
                // Quality 11 runs near 1 MB/s. A release engine is ~25 MB;
                // a dev-profile one is ~270 MB and would hold the build for
                // minutes, so anything that large settles for quality 9.
                [zlib.constants.BROTLI_PARAM_QUALITY]:
                  bytes.length > 64 * 1024 * 1024 ? 9 : 11,
                [zlib.constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
              },
            }),
            gzip(bytes, { level: 9 }),
          ]);
          await Promise.all([
            writeFile(`${file}.br`, br),
            writeFile(`${file}.gz`, gz),
          ]);
        }),
      );
    },
  };
}

// Spec 080: the dev file server answers a byte range but only says so on the
// 206 itself, so the downloader, which needs to be told before it asks, sees
// a plain file. The built server says it on every answer; this makes the
// engine's wasm say it in dev too, so dev and e2e fetch the engine in parts
// exactly as production does.
function advertiseRanges(): Plugin {
  return {
    name: "thunderforge-advertise-ranges",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        if (/\.wasm(\?|$)/.test(req.url ?? "")) {
          res.setHeader("Accept-Ranges", "bytes");
        }
        next();
      });
    },
  };
}

const outDir = path.resolve(__dirname, "../../data/client");

export default defineConfig({
  root: __dirname,
  base: "/",
  // Spec 104: the layout suite answers `/api` in the browser and has no
  // backend, so its preview proxies nothing (`preview.proxy` otherwise
  // inherits `server.proxy`, which sends `/assets` to the backend too).
  ...(process.env.THUNDERFORGE_WEB_PREVIEW_NO_PROXY === "1"
    ? { preview: { proxy: {} } }
    : {}),
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
      // The surface a bundled pack may import from this app. Its own header
      // says what may go in it and why the list is short.
      "@thunderforge/host": path.resolve(__dirname, "./src/host/index.ts"),
      // packs/systems/genie/web has never actually been built as a
      // library (no vite lib config, tsconfig has noEmit: true) — aliased
      // straight to its TS source rather than fixing that unrelated,
      // pre-existing build gap just to consume it here.
      "@thunderforge/genie": path.resolve(
        __dirname,
        "../../packs/systems/genie/web/src/index.ts",
      ),
      // genie/web has its own node_modules with React 18.3.1 (this app is
      // on React 19); without forcing it to resolve here, its aliased
      // source pulls in a second React copy → "Invalid hook call".
      react: path.resolve(__dirname, "node_modules/react"),
      "react-dom": path.resolve(__dirname, "node_modules/react-dom"),
      "react/jsx-runtime": path.resolve(
        __dirname,
        "node_modules/react/jsx-runtime",
      ),
    },
  },
  plugins: [
    tailwindcss(),
    react(),
    createHtmlPlugin({
      minify: true,
      inject: {
        data: {
          pageTitle: "ThunderForge VTT",
          pageDescription:
            "ThunderForge VTT blends real-time world building, secure instance setup, and collaborative tabletop play.",
        },
      },
    }),
    viteStaticCopy({
      targets: [
        {
          src: path.resolve(__dirname, "../../assets/**/*"),
          dest: "../assets",
        },
      ],
    }),
    precompress(outDir),
    advertiseRanges(),
  ],
  build: {
    outDir,
    emptyOutDir: true,
    sourcemap: true,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (
            id.includes("react-helmet-async") ||
            id.includes("react-router-dom") ||
            id.includes("/react/") ||
            id.includes("/react-dom/")
          ) {
            return "react";
          }

          // Spec 086: the lazy telemetry chunk keeps its name, so a test can
          // tell that a session with telemetry off never fetched it.
          if (id.includes("/apps/web/src/telemetry/")) {
            return "telemetry";
          }

          return undefined;
        },
        entryFileNames: "assets/entry/[name]-[hash].js",
        chunkFileNames: "assets/chunks/[name]-[hash].js",
        assetFileNames: "assets/static/[name]-[hash][extname]",
      },
    },
  },
  css: {
    preprocessorOptions: {
      scss: {
        loadPaths: [path.resolve(__dirname, "./src")],
      },
    },
  },
  server: {
    host: "127.0.0.1",
    port: devPort,
    // Fail rather than drift. Vite's default is to take the next free port
    // when 5173 is busy, which is convenient alone and wrong here: the
    // backend proxy, the e2e baseURL and a tunnel's ingress all name 5173,
    // so a silent move to 5174 leaves the tunnel forwarding to nothing and
    // surfaces later as an unrelated-looking error from whichever process
    // notices first. Observed exactly that: a stale dev server held 5173,
    // Vite moved, and the failure that reached the console was the backend
    // panicking on its own port being in use.
    // Still strict, and now more so rather than less: a shard whose frontend
    // silently moved would proxy to another shard's backend and produce
    // cross-shard failures that look like product bugs.
    strictPort: true,
    // Vite's DNS-rebinding protection rejects any request whose Host
    // header it doesn't recognize — including one forwarded through a
    // `cloudflared tunnel --url http://localhost:5173` quick tunnel
    // (scripts/dev.mjs's `--tunnel` flag), where the browser's Host
    // header is the tunnel's own random *.trycloudflare.com subdomain,
    // not localhost. Allowing that suffix (not disabling the check
    // entirely) keeps the protection for every other unrecognized host.
    // `.trycloudflare.com` covers a quick tunnel, whose hostname is random
    // every run. A named tunnel has a stable hostname that this cannot
    // predict, so it is named explicitly — without it Vite answers 403 to a
    // tunnel that is working perfectly, which looks exactly like the tunnel
    // being broken.
    allowedHosts: [
      ".trycloudflare.com",
      ...(process.env.TUNNEL_HOSTNAME ? [process.env.TUNNEL_HOSTNAME] : []),
    ],
    // Test and recording output written under this directory while a dev
    // server is running. Vite already ignores Playwright's `test-results`,
    // but not these, and a trace resource (`*.html`) landing in one of them
    // makes Vite reload every page it serves. Observed while `pnpm journeys`
    // ran beside the sharded e2e runner: pages in the middle of a test were
    // reloaded, and `play-pause.spec.ts` failed on a navigation type of
    // "reload" that no product code had caused.
    //
    // The specs themselves too: the browser never loads a file under `e2e/`,
    // yet an edit to one reloaded a journey's playfield mid-test (spec 051
    // T070, 2026-09-13: a reload at the very millisecond another agent saved
    // `every-way-back-in.journey.spec.ts`).
    watch: {
      ignored: [
        "**/e2e/**",
        "**/journeys-results/**",
        "**/playtest-results/**",
        "**/playtest-report/**",
        "**/torture-results/**",
        "**/playwright-report/**",
      ],
    },
    proxy: {
      "/api": {
        target: backendOrigin,
        changeOrigin: true,
        ws: true,
      },
      // Backend-served imported assets (e.g. map-import background images
      // at scenes.background_image_path), mounted at /assets by
      // crates/thunderforge-server/src/serve/mod.rs's `ServeDir::new(&directories.asset_directory)`.
      // Bevy's default `AssetPlugin` root is the literal string "assets",
      // resolved against the page origin on wasm32, so this proxy is what
      // makes `AssetServer::load("map-imports/.../uuid.png")` resolve in dev.
      "/assets": {
        target: backendOrigin,
        changeOrigin: true,
      },
      // Spec 086: the backend says whether telemetry is on, as it does in
      // production, so dev and e2e read the same answer.
      "/telemetry.json": {
        target: backendOrigin,
        changeOrigin: true,
      },
      // Spec 074: the demo is a second client the server mounts at `/demo`,
      // and answers "not found" while the instance does not offer it. Proxied
      // so that dev and e2e take the same door production does, rather than
      // the history fallback drawing this client's "no such page". A plain
      // prefix, not a pattern: vite-plugin-html's history fallback only spares
      // a path from the index rewrite when it starts with a proxy key.
      "/demo": {
        target: backendOrigin,
        changeOrigin: true,
      },
      // Spec 107: assistants connect to the instance's origin, which in
      // production is the server itself. Dev and e2e take the same doors:
      // the MCP endpoint, its OAuth metadata, and the OAuth endpoints.
      "/mcp": {
        target: backendOrigin,
        changeOrigin: true,
      },
      "/.well-known/oauth-protected-resource": {
        target: backendOrigin,
        changeOrigin: true,
      },
      "/.well-known/oauth-authorization-server": {
        target: backendOrigin,
        changeOrigin: true,
      },
      // The server's own OAuth endpoints (mcp/oauth/http.rs), but not the
      // client's sign-in page, /oauth/callback/:providerKey: proxied, that
      // reached the server's 404. Returning a path serves it from Vite.
      "/oauth": {
        target: backendOrigin,
        changeOrigin: true,
        bypass: (req) =>
          req.url?.startsWith("/oauth/callback/") ? "/index.html" : undefined,
      },
    },
  },
});
