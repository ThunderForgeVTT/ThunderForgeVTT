# Research: Server Resilience (spec 127)

All findings are from `main` at 709eac75 and the dependency sources that
`Cargo.lock` pins, read in `~/.cargo/registry/src/index.crates.io-*/`.
Nothing here was reproduced by running a crash; where a finding says
"recurses without bound" it is a reading of the code, and the regression
tests in tasks.md are what turn each into a proof.

**Pinned versions**: async-graphql, async-graphql-parser and
async-graphql-axum 7.2.1; pest 2.9.0; image 0.25.10; lopdf 0.34.0
(`nom_parser` feature); comrak 0.54.0; ammonia 4.1.4; axum 0.8.9;
axum-core 0.5.6; hyper 1.11.0; hyper-util 0.1.20; serde_json 1.0.151;
tower 0.5.3; tower-http 0.7.0; rustc 1.100.1.

## Status of the audit's items

| # | Audit item | Status after planning |
|---|------------|-----------------------|
| 1 | release `panic='abort'` | **Verified** (`Cargo.toml:121`; `Dockerfile:48,319,408`; `Makefile:240`). Note: `make image` outside CI builds `BUILD_PROFILE=dev`, which unwinds, so vtt-dev images built by `make push` locally already unwind; CI and `BUILD_PROFILE=release` images abort. The companion is always release (`Dockerfile:408`). |
| 2 | no panic catcher or hook | **Verified** (`main.rs:822-876`, no `CatchPanic`, no `set_hook`). |
| 3 | 33 auth `expect`s | **Verified**: 32 DB acquire/query `expect`s plus `oauth_store.rs:110` (hashing). Lines listed in spec Context item 3. `provider_wiring.rs:123,129,170` are test helpers, `sessions.rs:468` is a comment. A sweep of the rest of the server crate's non-test code for an `expect`/`unwrap` right after an `.await` found only `discord/fixtures.rs` (a `#[cfg(test)]` module) and `combat/save.rs:400` (an invariant checked by the query, not I/O), so FR-006 needs fixes only in `auth/`. |
| 4 | GraphQL limits and bodies | **Verified, worse** (R1, R2). |
| 5 | image default limits, sync decode | **Verified** (R6). |
| 6 | lopdf recursion | **Verified**, plus two unbounded walks of our own, one of which loops forever on a reference cycle (R3). |
| 7 | comrak nesting | **Refuted for the stack, confirmed for CPU** (R4). |
| 8 | no timeout / concurrency / shedding | **Verified**; tower-http's `timeout`, `limit` and `catch-panic` features and tower's `limit`/`load-shed` are not enabled in either Cargo.toml. |
| 9 | no DB session timeouts | **Verified** (`db/mod.rs:22-28` sets max 32, min 4, acquire 10 s only; defaults in `thunderforge-pg/src/pool.rs:21-26`). |
| 10 | poison `expect`s | **Verified** for `play_field.rs` (5) and `peer_signaling/registry.rs` (7, incl. `:209`). Every other lock in the server already recovers (`mcp/rate.rs`, `share_rate_limit.rs`, `feedback/rate_limit.rs`, `mutations_reconcile.rs`, `play_pause/*`). |
| 11 | unsupervised loops | **Verified**: `spawn_periodic` (8 schedules: session, lore_sync, feedback, standing, image_generation sweep, dndbeyond sweep, mcp ending, mail), presence sweep (`main.rs:500`), Discord adjudicator (`discord/requests.rs:336`), D&D Beyond worker (`dndbeyond/worker.rs:38`), content-hash backfill (`storage/backfill.rs:174`), telemetry gate (`telemetry/gate.rs:45`), delivery (`network/listener.rs:278`; contained per pass already). |
| 12 | Argon2 on async workers | **Verified**: `hash_password` (`sessions.rs:421`) callers in `account_creation.rs:36`, `password_change.rs:179`, `admin_setup.rs:487`, `admin_bootstrap.rs:111,489`, `oauth_store.rs:109`; verification at `sessions.rs:472` and `admin_bootstrap.rs:338`. Recovery codes already run off the workers (`two_factor/recovery.rs:229`). |
| 13 | shallow probes | **Verified** (`main.rs:146-157`). |
| 14 | delivery errors not logged | **Verified** (`thunderforge-pg/src/delivery.rs:219-221` drops `_message`). |
| 15 | shutdown, sockets not drained | **Verified** (R5). |
| 16 | startup exits on DB down | **Verified** (`migrate.rs:24-29`; `main.rs:623-643` `expect`s). |
| 17 | WebSocket defaults | **Verified** (`graphql/websocket.rs:30-66`, no message size, no subscription cap). |
| 18 | companion | **Verified** (`apps/thunderforge-discord/src/main.rs:174-189` exits `SUCCESS` after the relay ends; `crates/thunderforge-discord/src/relay.rs:699-702` spawns per interaction). |

## R1. async-graphql: what limits apply by default

- **Decision**: set `limit_depth`, `limit_complexity` on the schema (one
  schema, budgets chosen per request, see below), and add our own
  `Budgets` extension that, in `parse_query`, (a) refuses the raw query
  text if its bracket nesting (`[`, `{`, `(` outside strings and comments)
  exceeds a cap **before** calling the parser, and (b) after parsing,
  counts fields and aliases with fragments expanded and refuses past the
  caps. Per-endpoint budgets: the handler inserts a `Budget` value into
  the request data (`/graphql` signed-in, `/graphql/public` anonymous, MCP
  as signed-in), and the extension reads it; depth and complexity are
  checked by the same extension from the parsed document so they too can
  differ per endpoint (async-graphql's `limit_depth`/`limit_complexity` are
  schema-wide, so they are set to the signed-in values as a backstop).
- **Findings**:
  - Defaults: `recursive_depth: 32`, `complexity`, `depth` and
    `max_directives` all `None` (`async-graphql-7.2.1/src/schema.rs:387-393`).
    The 32 is checked after parsing by `check_recursive_depth`
    (`schema.rs:739-795`) over selections and followed fragments; error
    "The recursion depth of the query cannot be greater than `32`".
  - The parser caps selection-set nesting at `MAX_RECURSION_DEPTH = 64`
    (`async-graphql-parser-7.2.1/src/parse/executable.rs:3-11`).
  - **Argument value literals have no bound**: `parse_value` recurses into
    lists and objects with no counter (`parse/mod.rs:113-147`), and pest's
    call limit defaults to unlimited (`pest-2.9.0/src/parser_state.rs:91,104`).
    A literal like `[[[[...]]]]` thousands deep recurses in pest and in
    `parse_value` before any check runs, on an 8 MiB worker stack
    (`main.rs:303,308`). JSON-scalar arguments are the likely carriers
    (`systems.rs`, `map_import/mod.rs`, `interface_packs.rs`,
    `types_scene.rs`, `lore_assistant.rs`), but any argument accepts a
    literal syntactically.
  - No alias or field-count limit exists in the crate; `limit_directives`
    does (`schema.rs:120`), as do `limit_complexity`, `limit_depth`,
    `limit_recursive_depth` (`:96,:103,:113`).
  - Our schema (`main.rs:604-621`) and the two MCP builders
    (`apps/thunderforge/src/mcp_mount.rs:61,76`) set no limits.
- **Rationale**: a pre-parse text scan is the only place the literal
  recursion can be stopped without patching the parser; it is linear and
  string-aware. Counting fields after fragment expansion matches
  async-graphql's complexity (each field 1 by default, no list
  multiplier), so one walk yields depth, complexity, fields and aliases.
- **Budget values** (starting, measured by T037 against every shipped
  operation, see contracts/budgets.md): signed-in depth 16, complexity
  1 000, aliases 50, fields 1 500, literal nesting 32; anonymous depth 8,
  complexity 200, aliases 10, fields 300, literal nesting 16. Introspection
  (depth ~13 with `TypeRef` nesting) fits signed-in; anonymous makes no
  promise.
- **Alternatives**: async-graphql's `limit_depth`/`limit_complexity` alone
  (schema-wide, no per-endpoint budgets, no alias/literal protection);
  two schemas (doubles registration cost at start and splits the
  extensions list; rejected); a parser fork (rejected).

## R2. Request bodies: the 50 MB limit is not applied

- **Decision**: a `RequestBodyLimitLayer` (tower-http `limit` feature) on
  every route, applied per route class and never nested (an outer 1 MB
  `Limited` would cap an inner 50 MB route at 1 MB): about 1 MB on
  ordinary routes, 50 MB only on routes that take uploads (`/graphql` multipart, map import, the asset upload routes, sheet
  files, upload tickets, worker routes that receive images). `/graphql`
  reads its body through a handler that picks the cap by content type
  (1 MB for JSON, 50 MB for multipart) and passes
  `MultipartOptions { max_file_size: 50 MB, max_num_files: 8 }` to
  `async_graphql::http::receive_body`.
- **Findings**: `GraphQLRequest` reads `req.into_body().into_data_stream()`
  (`async-graphql-axum-7.2.1/src/extract.rs:116-128`) to the end
  (`async-graphql-7.2.1/src/http/mod.rs:141-144`). axum's
  `DefaultBodyLimit` applies only to extractors that opt in
  (`axum-core-0.5.6/src/extract/default_body_limit.rs:19-21`), so the
  `DefaultBodyLimit::max(50 MB)` at `main.rs:736` limits nothing and
  `/graphql/public` is unbounded too. `MultipartOptions::default()` has no
  file-size limit (`async-graphql-7.2.1/src/http/multipart.rs:15-21`). The
  only `RequestBodyLimitLayer` in the tree is in `apps/telemetry-gateway`.
- **Rationale**: a layer wraps the body in `Limited`, so the cap holds
  whichever extractor reads it; a declared `Content-Length` over the cap is
  refused with 413 before the handler runs.
- **Alternatives**: `DefaultBodyLimit` (does not reach the GraphQL
  extractor); one 50 MB cap everywhere (keeps the anonymous 50 MB hole).

## R3. lopdf and our PDF walks

- **Decision**: (a) before `load_mem`, a linear pre-scan of the PDF bytes
  refuses files whose `[`/`<<` nesting exceeds 64 outside strings and
  streams' declared lengths (conservative: a refusal of a real sheet is
  reported, never a crash); (b) the blocking thread that parses runs with
  an explicit stack (a dedicated `std::thread::Builder::stack_size(8 MiB)`
  inside the blocking task) so the remaining recursion has the same
  headroom as the workers; (c) `form.rs:163` `text_of` and
  `content.rs:40` `operand_of` take a depth argument (cap 32) and
  `text_of` keeps a visited set of object ids.
- **Findings**: in `lopdf-0.34.0/src/nom_parser.rs`, `array` →
  `_direct_object` → `array`/`dictionary` recurse with no depth
  (`:257-273`, `:311-328`); the only nesting constant is `MAX_BRACKET =
  100` for literal strings (`reader.rs:215`, `nom_parser.rs:191-209`);
  `dereference` caps reference chains (`document.rs:130-144`). Our
  `from_bytes_bounded` checks 10 MB and 20 pages
  (`crates/thunderforge-pdf/src/lib.rs:103-110,158-171`) only after
  `load_mem` has parsed everything. Parsing runs in `spawn_blocking`
  (`sheet_import/apply.rs:212-216`, `dndbeyond/worker.rs:206`), whose
  threads have tokio's default 2 MiB stack, not the workers' 8 MiB.
  `form.rs:163-176` `text_of` recurses into arrays and resolves
  references with no bound and no visited set: `5 0 obj [5 0 R]` loops
  forever. `content.rs:40-47` `operand_of` recurses into arrays without a
  bound. `page.rs:152` `walk` (20 000 visits, level ≤ 8) and `form.rs:90`
  `field_of` (`MAX_DEPTH`) are bounded.
- **Alternatives**: upstream depth limit in lopdf (proposed as a follow-up
  issue, not blocking); switching PDF libraries (out of scope).
- **Follow-up, gap closed (owner-approved 2026-12-23)**: the pre-scan read
  only the raw bytes, front to back, so three paths still reached lopdf's
  recursion unscanned: (1) compressed object streams (`/Type /ObjStm`,
  inflated and parsed by lopdf at load); (2) the repair path, whose header
  search (`repair::find_objects`) finds `N G obj` at any line start,
  inside a stream body the scan skipped by `/Length` included; (3) a
  cross-reference entry pointing at such a header. All three overflowed
  the 8 MiB read stack (`hf-pdf-red.log`). Now `from_bytes_bounded` also
  walks one object from after every `obj` and `trailer` keyword wherever
  it occurs (`nesting::file_verdict`, within a work budget of 4x the
  buffer), and `object_streams::check` loads the file once with object
  streams held back, inflates each with `flate2` and scans the payload
  whole, from every index offset and from every keyword. Bounds: the
  inflated total is the caller's `max_bytes` (10 MiB by default, ceiling
  64 MiB), refused as `TooLarge`; at most 256 object streams, refused as
  `Unreadable`; depth 64 as before (`TooDeeplyNested`). An object stream
  lopdf would decode some other way (LZW, ASCII85, a PNG predictor) is
  refused as `Unreadable` rather than decoded by a second implementation.
  `repair::absorb_object_streams` cannot reach an unscanned payload: by the
  time it runs, lopdf has decompressed each object stream in place and
  removed its `/Filter`, so `decompressed_content` fails for every one.
  Still unbounded, outside this follow-up: `Document::from_bytes` (no
  scan) is used only by the browser's book reader (`wasm.rs`) and the
  examples; a Flate bomb in a page's content stream or an XRef stream is
  inflated by lopdf without a bound (memory, not the stack).

## R4. comrak and markdown

- **Decision**: no stack fix needed. Cap markdown input at 256 KB where it
  enters (chat, notes, lore bodies already have field limits: confirm and
  apply the cap where one is missing) and cap block-quote nesting by a
  linear pre-scan (lines starting with more than 32 `>` markers are
  refused as content, or flattened for display), so the quadratic
  container walk stays bounded.
- **Findings**: comrak 0.54.0 caps list nesting (`MAX_LIST_DEPTH = 100`,
  `parser/mod.rs:40,1694`); block quotes are opened in a `while` loop
  (`open_new_blocks`, `:742-760`), iterative but quadratic; inline limits
  are constants (`inlines.rs:29-32`) with delimiter stacks, no unbounded
  recursion; HTML rendering is iterative (`html.rs:281-330`). Our
  `markdown/mod.rs:29-46` does not recurse; ammonia's `clean_dom` and its
  rcdom `Drop` are iterative (`ammonia-4.1.4/src/lib.rs:1806-1862`,
  `rcdom.rs:125-140`); `graphql/lore_assistant_text.rs:130-160` iterates
  `descendants()`.
- **Rationale**: the regression test (FR-018) still feeds 50 000 nested
  quotes, lists and brackets and asserts bounded time, to keep this true
  across comrak upgrades.

## R5. Graceful shutdown does not see WebSockets

- **Decision**: a process-wide shutdown token. `serve_upgraded` writes
  through a forwarder (GraphQLWebSocket's sink is an mpsc sender; a small
  task forwards to the real sink) so that on shutdown the forwarder sends
  `Close(1012, "server restarting")` and ends. `main` waits for the open
  socket count (`OpenSocket`, already a guard in `graphql/websocket.rs`)
  to reach zero or the deadline. The whole shutdown sequence runs under a
  20 s `timeout`, after which `main` returns (and the runtime drops what
  is left).
- **Findings**: axum serves each connection with
  `serve_connection_with_upgrades` and graceful shutdown waits for those
  connection tasks (`axum-0.8.9/src/serve/mod.rs:296-303,388-414`). On an
  HTTP/1 upgrade hyper completes the connection (`hyper-1.11.0/src/server/
  conn/http1.rs:555-563`) and the socket runs in a separate, untracked
  `tokio::spawn` (`axum-0.8.9/src/extract/ws.rs:359`). So graceful
  shutdown neither waits for nor closes sockets; they die when the runtime
  drops after `main.rs:870-874`. `serve_upgraded` has only the idle
  keepalive (`graphql/websocket.rs:67`).
- **Web client**: graphql-ws's client retries on close codes outside its
  fatal 4400-range by default; T067 confirms 1012 reconnects and catches
  up in the e2e slice (neighbour `live-sync.spec.ts`).

## R6. Image decoding

- **Decision**: decode through `ImageReader` with explicit `Limits`
  (`max_image_width`/`height` 16 384, `max_alloc` 256 MiB, env-overridable)
  inside `spawn_blocking`, behind a process-wide semaphore of 2 permits.
- **Findings**: `Limits::default()` is width/height `None`, `max_alloc`
  512 MiB (`image-0.25.10/src/io/limits.rs:49-56`), applied by `decode()`
  (`image_reader_type.rs:311-322`). Our decodes at `transcode.rs:42-50,
  134,334` run synchronously on async workers from
  `mutations_assets.rs:151`, `mutations_lore_images.rs:111`,
  `mutations_actor_images.rs:156`, `mutations_world_images.rs:250`,
  `map_import/image.rs:96,139`, `feedback/graphql.rs:543` (via `:443`).
  Only `image_generation/candidate.rs:127` is offloaded. The largest
  shipped example map is 6144 x 3456 (`examples/maps/little-fish-academy.
  dd2vtt`, 85 MB RGBA decoded), well inside 256 MiB.
- **Rationale**: two concurrent 256 MiB decodes plus the resize copy stay
  under half the 2 GiB pod; 16 384 x 16 384 is the dimension any GPU the
  engine supports could even hold, and larger images are resized to
  `MAX_CANVAS_TEXTURE_DIMENSION` anyway.

## R7. Other recursion on caller input

- **Dice**: `thunderforge-dice/src/parser.rs:254` `parse_unary` and
  `eval.rs:142` `eval_expr` recurse with no bound. Branch
  `fix-dice-limits` exists but had no commits beyond main (both at
  709eac75) when this plan was written; US4 references it and T042
  re-checks it before US4's proof.
- **GraphQL literals**: R1.
- **Bounded already**: `sheet_import/preview.rs:33` (`MAX_DEPTH` 16,
  50 000 nodes); `graphql/mcp_surface_tables.rs:753` (visiting set);
  `thunderforge-rules/src/manifest.rs:525` (done set); JSON walks bounded
  by serde_json's default depth 128 (`serde_json-1.0.151/src/de.rs:63`,
  `unbounded_depth` off): `mcp/reach.rs:362`,
  `thunderforge-sheet-import/src/hash.rs:20`, `character.rs:373`,
  `plan.rs:628`. Caveat: a JSON scalar given as a GraphQL literal skips
  serde_json, which R1's literal cap closes.
- **Trusted input** (not capped by this spec): `thunderforge-content/src/
  phrases.rs:260,282,303`, `imagegen/workflow.rs:159,168`,
  `pack-system-spec/layout.rs:231`.
- **Limit of the scan**: it found functions that call themselves directly;
  mutually recursive pairs outside the crates above may exist. T047 adds
  a recursion-on-input review to the US4 checklist.

### R7 review (T047, 2026-12-22)

Scan: every non-test `.rs` under `crates/` and `packs/`, each function's
body searched for a bare, `self.` or `Self::` call to a function of the
same file (direct recursion) and for two- and three-function cycles
within a file (mutual recursion); then each hit read by hand. 190 hits;
most were a resolver calling the free function it shares a name with,
or a test helper. Out of the review's scope: `thunderforge-dice` (branch
`fix-dice-limits`), `thunderforge-pdf` and `sheet_import` (T043, T044),
and the browser-only crates (`engine`, `cache-browser`, `canvas-core`,
`opfs`), which no server caller reaches.

**Unbounded, reachable from caller input** (not fixed here; each wants a
test-first task):

- `thunderforge-server/src/telemetry/graphql_extension.rs:121`
  `root_fields` follows fragment spreads (`:126-129`) with no visited
  set, and runs in `parse_query` (`:292`), *before* validation rejects
  fragment cycles. `query { ...A } fragment A on Query { ...A }` recurses
  until the worker's stack overflows, and the process aborts; any
  caller, signed in or not, can send it. Without a cycle, a fragment that
  spreads the next one twice, forty deep, is 2^40 calls. The parser's own
  limit (`async-graphql-parser-7.2.1/src/parse/executable.rs:3`,
  `MAX_RECURSION_DEPTH` 64) bounds inline fragments only. Fix: a visited
  set of fragment names (each fragment walked once).
- `thunderforge-server/src/storage/svg.rs:51` `rasterise_svg`, reached
  from every image upload through `transcode.rs:43`: `usvg` 0.47 converts
  and `resvg` renders the element tree recursively, and neither has a
  nesting limit that the review found (`roxmltree` 0.21 caps entity
  depth at 10 and node count, not element depth). An SVG of 100 000
  nested `<g>` is a few hundred KB. Unverified: a test should measure it
  on an 8 MiB stack before deciding on a pre-scan (element depth cap).

**Fixed by this spec**: Markdown block-quote and list nesting (T045,
`markdown/bounds.rs`); image decode limits (T046).

**Bounded, newly reviewed**:

- `thunderforge-discord/src/twilight.rs:123,135` `option_value` <->
  `options_of`: Discord nests options at most three deep (subcommand
  group, subcommand, option), and the payload comes through serde_json's
  128-depth limit.
- `thunderforge-mcp/src/json_schema.rs:66,107` `object_schema` <->
  `type_schema`: walks our own schema's types, with a `visiting` set.
- `thunderforge-mcp/src/surface.rs:271` `base_name`: list wrappers of a
  type in our own schema.
- `thunderforge-server/src/settings/features.rs:132` `is_on` and
  `settings/feature_cards.rs:219` `visit`: walk the compiled-in feature
  needs, with a path set.

**False positives** (name collisions, not recursion): `admin.rs:102`,
`assistants.rs:559`, `lore_sync.rs:541,551`, `mutations_roll_check.rs:465`,
`image_generation/provenance.rs:192,209`, `readiness/deployment.rs:84`,
`markdown/links.rs:168`, `mail/outbox.rs:131`, `settings/resolver.rs:80`,
the `*_impl` resolvers, the metrics `bounded` helpers, and the packs'
`validate_*_data` wrappers.

## R8. Panics: unwind, contain, log, count

- **Decision**: `[profile.release] panic = "unwind"`. The browser engine
  stays abort by its target's default: `rustc --print cfg --target
  wasm32-unknown-unknown` prints `panic="abort"`, and cargo passes `-C
  panic=` only for a non-unwind profile, so the engine build is unchanged
  (a task confirms with `cargo build -v` on the engine). A `scripts/
  check-panic-profile.mjs`, run by `scripts/verify.mjs`, fails if
  `[profile.release]` is abort. A `release-probe` profile (`inherits =
  "release"`, `lto = false`, `codegen-units = 16`) builds the release
  panic strategy quickly for the release-profile test.
- **Containment**: a `resilience::panic` module with a `Surface` enum
  (`http`, `graphql`, `websocket`, `mcp`, `background`, `blocking`,
  `other`), a thread-local current surface set around each poll by a
  `Contained` future/layer, and a panic hook that logs one `tracing::error!`
  (location, surface, message through `telemetry::redact`) and increments
  `thunderforge.panics{surface}`. Layers: `graphql` on both GraphQL routes,
  `mcp` on the MCP router, `http` outermost; `websocket` around
  `serve_upgraded`; `background` in the supervisor; `blocking` in the
  blocking helpers. The HTTP catcher answers a JSON 500 `{"error":
  "internal_error"}`.
- **Why our own layer, not tower-http's `CatchPanicLayer` alone**: one log
  line and one count per panic with its surface needs the surface known
  inside the hook; tower-http's layer (feature `catch-panic`) is used
  underneath for the HTTP response, our layer only sets the surface.
- **Test-only route**: feature `panic-probe` on `thunderforge-server` and
  `apps/thunderforge` adds `GET /api/__probe/panic`, a `_probePanic`
  query and a `probePanic` subscription. `scripts/check-panic-profile.mjs`
  also fails if `Dockerfile`, `Makefile` or `scripts/ci.sh` names the
  feature. The SDL check runs on the default build, so the committed
  `schema.graphql` is unchanged.

## R9. Database session budgets

- **Decision**: set startup parameters on the request pool's connect
  options: `statement_timeout=30s`, `idle_in_transaction_session_timeout=
  60s`, `lock_timeout=10s` (env `THUNDERFORGE_DB_STATEMENT_TIMEOUT` etc.).
  Long jobs raise theirs with `SET LOCAL` inside their transaction:
  account deletion (deletes the worlds it created), world deletion, user
  export, the content-hash backfill. Migrations use their own connection
  (`db::baseline::migrate_url`) and are unaffected; the LISTEN wake pool
  never runs a statement long enough to matter.
- **Rationale**: startup parameters cost no round trip, unlike an
  `after_connect` `SET`. A task runs the server crate's test suite with the
  budgets on to surface any legitimate query over 30 s.
- **As built (T027)**: `db::session_budgets::long_job` raises the
  statement budget to 300 s inside account deletion
  (`users/deletion_pg.rs`) and world deletion (now one transaction,
  `graphql/mutations_worlds.rs`). The user export and the content-hash
  backfill do not take it: neither runs inside a transaction (`SET LOCAL`
  would not outlive its statement), and each is a series of short
  statements, one per row or asset, each well inside 30 s; the export's
  long part is assembling the archive in memory, not a query.

## R10. Supervision and probes

- **Decision**: `resilience::supervisor` owns a registry of named loops
  (fixed list, `LoopName` enum) each with `period` and `stall_after`
  (default `max(3 x period, 120 s)`), runs each pass inside `Contained`
  (surface background), restarts an ended task with backoff 1 s doubling
  to 60 s, logs "loop X stopped" once and "loop X recovered" once, and
  stamps a heartbeat after each pass (loops woken by notifications stamp
  on every wake or idle timeout). `spawn_periodic` becomes a thin call
  into it, so the 8 schedules move with one change; the presence sweep,
  adjudicator, D&D Beyond worker, backfill (finite: ends `Done`, not
  restarted), telemetry gate and delivery register explicitly.
- `/api/healthz` (liveness) returns 503 listing loop names when a loop is
  past `stall_after` or has been dead longer than `stall_after`; else 200.
  It never touches the database. `/api/readyz` stays `SELECT 1`. Both are
  outside the load-shedding and timeout layers.

## R11. Load: timeouts, concurrency, blocking work

- **Decision**: route classes. Probes: no limits. Ordinary: 30 s timeout
  (503 `timeout`), inside a global `ConcurrencyLimit` of 256 in-flight
  requests with `LoadShed` (503 `busy`, `Retry-After: 1`). Uploads and
  imports (map import, asset uploads, sheet files, `/graphql` multipart,
  exports and resumable downloads): 300 s. Long-lived: `/api/ws` and
  `/mcp` streams are exempt from the timeout (their upgrade or first
  response returns quickly; the idle timeout already governs sockets).
  Argon2 hashing and verification go through `auth::hashing_off_thread`
  (spawn_blocking, semaphore of `available_parallelism` permits).
- **Rationale**: 256 in flight is 8x the pool's 32 connections, so
  shedding begins only when requests are queueing for the pool anyway;
  the value is env-overridable and measured by the US5 load test.

## R12. Discord companion

- **Decision**: `relay::run` returns why it ended (`Stopped` or
  `GatewayClosed`); `main` exits `FAILURE` on the latter. Interactions run
  behind a semaphore of 32; a full semaphore waits up to 2 s, then answers
  the interaction with a short "busy, try again" reply so none is dropped
  silently. A tiny health listener (`--health-port`, default 8081) answers
  200 when the gateway is connected and the database answers.

## R13. Telemetry

- New instruments in `thunderforge_telemetry_policy::INSTRUMENTS`
  (`lists.rs`): `thunderforge.panics` (`{panic}`, label `surface`),
  `thunderforge.refusals` (`{refusal}`, label `reason` from the fixed list
  in contracts/refusals.md), `thunderforge.loop.restarts` (`{restart}`,
  label `loop` from `LoopName`). Labels `surface` and `loop` join
  `SERVER_METRIC_ATTRIBUTES`. `docs/guides/telemetry.md` "Counts" gains
  them. No migration: nothing here is persisted.
