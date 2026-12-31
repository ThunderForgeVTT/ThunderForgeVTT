# syntax=docker/dockerfile:1.7
#
# The whole of ThunderForge, built from source, in one image.
#
#   docker compose up -d --build
#
# is the entire install. The stages below compile everything the repository
# contains — the Bevy engine and the PDF reader to WebAssembly (`wasm`), the
# demo and the React client to static bundles (`demo-build`, `client-build`),
# and the Axum server to a release binary (`server-build`) — and the runtime
# stage packages only what runs: the binary (which carries its migrations and
# applies them at start), the game-system and interface packs it reads at boot,
# and the client bundle as a directory beside them.
#
# # The client is a directory, not part of the binary
#
# The server serves the bundle from `STATIC_DIR`, a path read at runtime, so
# the same binary runs with any client build and a rebuilt client does not
# mean a recompiled server. It sits outside the data directory on purpose:
# that directory is where an instance's volumes mount, and a volume over
# `data/` would hide a client stored inside it.
#
# There used to be a second, nginx image in front, because the server could
# not serve its own client: `/assets` was the upload directory alone, so the
# bundle's scripts were 404s, and an unknown path was a JSON 404 rather than
# the client. Both are fixed in `static_files`, and one process is the app.
#
# # Build time
#
# A cold build is long — tens of minutes on a laptop — because the workspace's
# release profile is `lto = true, codegen-units = 1`, which does not scale
# with cores. cargo-chef compiles every dependency before any source arrives
# (the `cook` stages), and everything cargo writes lives in BuildKit cache
# mounts that outlive the build, so a rebuild after a source change compiles
# only the workspace crates that edit touched. Two chains run side by side:
#
#   cook -> wasm -> web-deps -> demo-build, client-build, landing-build
#   base-maps-cook -> base-maps -> server-build
#
# meeting only where the demo takes the imported maps. An edit to the web apps
# never recompiles the server, one to the server crate never rebuilds the
# client, and the homepage image (`--target landing`) never builds the server
# binary.
# BUILD_PROFILE=dev (what `make push` uses) skips LTO and wasm-opt altogether.

ARG RUST_VERSION=1.100
ARG NODE_VERSION=26
ARG PNPM_VERSION=10.33.2
ARG WASM_PACK_VERSION=0.15.2
ARG CARGO_CHEF_VERSION=0.1.78
# `release` for anything a visitor downloads; `dev` for the dev cluster, where
# the wait matters more than the size: an unoptimised engine (no wasm-opt) and
# a debug server, minutes instead of tens of minutes. `make push` passes `dev`
# unless CI=true.
ARG BUILD_PROFILE=release

# --- the toolchain -----------------------------------------------------------
#
# Node comes from the official image rather than a distro package so the
# version is the one `.nvmrc`-style tooling expects; pnpm is pinned to the
# `packageManager` field in package.json, which is what the lockfile was made
# with.
FROM node:${NODE_VERSION}-bookworm-slim AS node

FROM rust:${RUST_VERSION}-bookworm AS toolchain
ARG PNPM_VERSION
ARG WASM_PACK_VERSION
ARG CARGO_CHEF_VERSION

RUN apt-get update \
  && apt-get install --no-install-recommends --yes \
  ca-certificates \
  clang \
  curl \
  git \
  pkg-config \
  && rm -rf /var/lib/apt/lists/*

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
  && npm install --global "pnpm@${PNPM_VERSION}" \
  && node --version && pnpm --version

# The engine and the PDF reader ship as wasm; the server crate needs the host
# target the image already has.
RUN rustup target add wasm32-unknown-unknown

# wasm-pack drives the engine build and fetches a matching wasm-bindgen and
# binaryen on first use. cargo-chef splits the Rust build so dependencies are a layer of their own;
# see the `cook` stage.
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=thunderforge-cargo-registry \
  cargo install wasm-pack --version "${WASM_PACK_VERSION}" --locked \
  && cargo install cargo-chef --version "${CARGO_CHEF_VERSION}" --locked

# --- the CI runner (self-hosted GitHub Actions) ------------------------------
#
#   docker build --target ci-runner -t ghcr.io/thunderforgevtt/ci-runner .
#
# The runner pod the roanoke cluster starts for `ci.yaml` on main (fluxified,
# docs/guides/self-hosted-runners.md). It is the toolchain above plus GitHub's
# runner, so `scripts/ci.sh` with CI_NATIVE=1 runs its steps here directly
# with the same Rust, Node, pnpm and wasm-pack as the image build: no Dagger,
# no Docker, nothing privileged. Built and pushed by
# `.github/workflows/ci-runner-image.yml`.
#
# The pod runs it as uid 1001 with every capability dropped, so anything that
# needs root happens here: the runner's .NET libraries, clippy and rustfmt,
# cargo-sweep for `make gc-cache`, and the system libraries Chromium needs.
# Chromium itself is not baked in: its version follows the lockfile's
# Playwright, so `ci.sh` installs it into the cache volume on first use and a
# Playwright bump never needs a new image. Everything that grows (cargo's
# registry and target/, the pnpm store, wasm-pack's binaries, Chromium) goes
# to /cache by the pod's environment.
#
# Match the runner version to what ARC expects; pinned by digest.
FROM ghcr.io/actions/actions-runner:2.339.0@sha256:10b27a808cadac719f97ba54e0aad3f97de2809fae33a9d7c0e7173147952359 AS actions-runner

FROM toolchain AS ci-runner
ARG CARGO_SWEEP_VERSION=0.8.0
ARG PLAYWRIGHT_VERSION=1.62.1

# The runner is .NET: libicu, Kerberos, LTTng, OpenSSL, zlib (its
# bin/installdependencies.sh, for Debian 12). flock is for the gc scripts.
RUN apt-get update \
  && apt-get install --no-install-recommends --yes \
  libicu72 \
  libkrb5-3 \
  liblttng-ust1 \
  libssl3 \
  make \
  util-linux \
  xz-utils \
  zlib1g \
  && rm -rf /var/lib/apt/lists/*

RUN rustup component add clippy rustfmt \
  && rustup target list --installed | grep -qx wasm32-unknown-unknown

RUN --mount=type=cache,target=/usr/local/cargo/registry,id=thunderforge-cargo-registry \
  cargo install cargo-sweep --version "${CARGO_SWEEP_VERSION}" --locked

# Chromium's system libraries, at the version the lockfile pins. A later
# Playwright needs no rebuild unless it adds a library; `playwright install`
# then names it.
RUN npm exec --yes --package="playwright@${PLAYWRIGHT_VERSION}" -- playwright install-deps chromium \
  && rm -rf /root/.npm /var/lib/apt/lists/*

RUN groupadd --gid 1001 runner \
  && useradd --uid 1001 --gid 1001 --home-dir /home/runner --shell /bin/bash runner
COPY --from=actions-runner --chown=1001:1001 /home/runner /home/runner

ENV RUNNER_MANUALLY_TRAP_SIG=1 \
  ACTIONS_RUNNER_PRINT_LOG_TO_STDOUT=1 \
  CI_NATIVE=1 \
  CARGO_HOME=/cache/cargo \
  CARGO_TARGET_DIR=/cache/target \
  npm_config_store_dir=/cache/pnpm-store \
  WASM_PACK_CACHE=/cache/wasm-pack \
  PLAYWRIGHT_BROWSERS_PATH=/cache/ms-playwright
USER 1001:1001
WORKDIR /home/runner
CMD ["/home/runner/run.sh"]

# --- the dependencies (cargo-chef) -------------------------------------------
#
# `planner` reduces the workspace to its manifests and lockfile (recipe.json);
# `cook` compiles every dependency from that recipe alone, so a source edit
# never recompiles a dependency.
#
# Everything cargo writes goes to a BuildKit cache mount, `target/`, one per
# chain of stages: two cargos writing one mount at once race on each other's
# artifacts ("failed to remove file ... .rmeta"). A mount outlives the build,
# so the second build of a tree compiles only the crates whose sources
# changed: the workspace's own 39 crates, which a layer could never keep (the
# `COPY` that brings the sources in makes a new layer, and a new layer starts
# from the cooked `target/` alone). The mounts are per machine and `make gc`
# can trim them; when one is cold or gone cargo simply builds what is missing,
# the cook included, and the result is the same.
#
# Each cook below has to build its crate exactly as the build stage will —
# same target, profile and features — or cargo sees different dependencies and
# compiles them again. The engine follows BUILD_PROFILE (with `debug-names` on
# dev, as `scripts/shared.mjs` builds it); dice, pdf and combat are always
# release with `wasm`. The server's dependencies are not here: the homepage
# image comes through this stage and has no use for them.
FROM toolchain AS planner
WORKDIR /build
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM toolchain AS cook
ARG BUILD_PROFILE
WORKDIR /build
# The engine follows BUILD_PROFILE: `release` is what a release is; `dev` is
# a fast, unoptimised bundle for the dev cluster.
# SQLX_OFFLINE: sqlx's checked queries read the committed `.sqlx/`, never a
# database (spec 109); `.cargo/config.toml` says the same, this makes sure.
ENV ENGINE_PROFILE=${BUILD_PROFILE} \
  CARGO_TERM_COLOR=never \
  CI=true \
  SQLX_OFFLINE=true
# `[env]` in the cargo config is part of what a build sees.
COPY .cargo .cargo
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/build/target,id=thunderforge-target \
  if [ "$BUILD_PROFILE" = dev ]; then flag=""; engine="--features debug-names"; else flag=--release; engine=""; fi \
  && cargo chef cook $flag --recipe-path recipe.json --target wasm32-unknown-unknown \
  -p thunderforge-engine $engine \
  && for crate in thunderforge-dice thunderforge-pdf thunderforge-combat thunderforge-system-dnd5e-sheet; do \
  cargo chef cook --release --recipe-path recipe.json --target wasm32-unknown-unknown \
  -p "$crate" --features wasm || exit 1; \
  done

# --- the Rust sources ---------------------------------------------------------
#
# Only what cargo reads: the workspace needs every member's manifest and
# sources to resolve, so all of them come in, with the files the server
# crate `include_str!`s from outside its own tree (config, legal, the map
# credit) — but nothing of the web apps, packages or docs. An edit to the
# homepage or the demo leaves the stages built on these untouched. A stage of
# files alone, so `wasm` and `base-maps` read one list.
FROM scratch AS rust-src
COPY Cargo.toml Cargo.lock ./
COPY .sqlx .sqlx
COPY crates crates
COPY packs packs
COPY config config
COPY legal legal
COPY examples/maps examples/maps
COPY apps/thunderforge apps/thunderforge
COPY apps/thunderforge-crucible-server apps/thunderforge-crucible-server
COPY apps/thunderforge-mapforge-server apps/thunderforge-mapforge-server
COPY apps/telemetry-gateway apps/telemetry-gateway
# Built elsewhere, but cargo-chef leaves their manifests at version 0.0.1, and
# cargo then rewrites `Cargo.lock` to match. The checksums in `dist/` cover the
# lockfile, so the web stages would find every package out of date.
COPY apps/landing-server/Cargo.toml apps/landing-server/
COPY apps/thunderforge-discord/Cargo.toml apps/thunderforge-discord/
COPY apps/thunderforge-local-ai/Cargo.toml apps/thunderforge-local-ai/

# --- the wasm ------------------------------------------------------------------
#
# `dist/engine`, `dist/pdf`, `dist/dice`, `dist/combat` and `dist/sheet-*`:
# pnpm workspace packages that wasm-pack writes, which `apps/web`, `apps/demo`
# and `apps/landing` depend on, so they exist before any `pnpm install`.
# The release engine is minutes to compile, which is why this is a stage of its
# own that only a Rust edit re-runs.
#
# And why the outputs are kept between builds: every package in `dist/` carries
# a `pkg.sum` over its sources, both manifests, the lockfile, the profile and
# the build env, and `build.mjs` skips a package whose sum still matches. In an
# image build that check never fired, because `dist/` is in `.dockerignore` and
# each run started from an empty tree — so a server-crate edit, or the same
# commit built from another checkout, paid the engine's wasm-opt again. The
# previous `dist/` is copied in from a cache mount before the build and copied
# back out only after it succeeds, so a failed run never leaves a half-written
# package behind a valid sum. The toolchain is not in the sum, so the mount is
# keyed on the wasm-pack version: a bump starts from nothing.
FROM cook AS wasm
ARG WASM_PACK_VERSION
COPY --from=rust-src / ./
COPY scripts/build.mjs scripts/shared.mjs scripts/
RUN --mount=type=cache,target=/build/target,id=thunderforge-target \
  --mount=type=cache,target=/root/.cache,id=thunderforge-wasm-pack-cache \
  --mount=type=cache,target=/cache/dist,id=thunderforge-dist-wasm-pack-${WASM_PACK_VERSION} \
  mkdir -p dist && cp -a /cache/dist/. dist/ \
  && node scripts/build.mjs --only-wasm \
  && rm -rf /cache/dist/* && cp -a dist/. /cache/dist/

# --- the base maps -------------------------------------------------------------
#
# The example maps imported (spec 088): what a new world can open on, and
# what the demo's scenes are made of. The importer is a second binary of the
# server crate, built here in the dev profile — a map import does not need an
# optimised binary, and the release server with fat LTO is the longest step of
# the whole build.
FROM toolchain AS base-maps-cook
WORKDIR /build
ENV CARGO_TERM_COLOR=never \
  SQLX_OFFLINE=true
COPY .cargo .cargo
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-base-maps \
  cargo chef cook --recipe-path recipe.json -p thunderforge

FROM base-maps-cook AS base-maps
COPY --from=rust-src / ./
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-base-maps \
  cargo run -q -p thunderforge --bin thunderforge-demo-maps \
  --features demo-maps -- examples/maps /out/base-maps \
  && test -f /out/base-maps/NOTICE.txt

# --- the server binary --------------------------------------------------------
#
# After the importer, in its target cache, rather than beside it. A dev image
# then compiles the server crate once: the importer has just built the same
# library with the same features, and only the binary is left to link. And in
# either profile there is never more than one rustc on that crate, which takes
# over 6 GB. In BUILD_PROFILE, stripped: a debug binary carries about 1.4GB of
# symbols and nothing in a container needs them. A release build finds its
# dependencies in the mount, or compiles them here.
FROM base-maps AS server-build
ARG BUILD_PROFILE
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-base-maps \
  if [ "$BUILD_PROFILE" = dev ]; then flag=""; dir=debug; else flag=--release; dir=release; fi \
  && cargo build $flag -p thunderforge \
  && install -D -m 755 target/$dir/thunderforge /out/thunderforge \
  && strip /out/thunderforge

# --- the web workspace --------------------------------------------------------
#
# What the demo and the client are built from, and nothing else: an edit
# outside this list rebuilds neither. It starts from the toolchain and takes
# only `dist/` from `wasm`, so a server edit that leaves the wasm as it was
# leaves these layers too. A file missing here fails the build by name.
FROM toolchain AS web-deps
WORKDIR /build
ENV CI=true
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.json ./
# `install-hooks.mjs` is the root package's `prepare`.
COPY scripts/shared.mjs scripts/install-hooks.mjs scripts/
# The demo's build checks that the dice and combat packages are current, by a
# checksum over these; if they are not it stops here, with no workspace to
# build them in.
COPY .cargo .cargo
COPY Cargo.toml Cargo.lock ./
COPY crates/thunderforge-canvas-core crates/thunderforge-canvas-core
COPY crates/thunderforge-combat crates/thunderforge-combat
COPY crates/thunderforge-dice crates/thunderforge-dice
COPY crates/thunderforge-rules crates/thunderforge-rules
COPY assets assets
COPY config config
COPY legal legal
COPY packs packs
COPY packages packages
COPY examples/maps/credit.json examples/maps/
COPY apps/thunderforge/schema.graphql apps/thunderforge/
# The lockfile names every workspace package, so each manifest is here even
# where its sources are not.
COPY apps/engine-sandbox/package.json apps/engine-sandbox/
COPY apps/hero-builder/package.json apps/hero-builder/
COPY apps/demo/package.json apps/demo/
COPY apps/landing/package.json apps/landing/
COPY apps/web apps/web
COPY --from=wasm /build/dist dist
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,id=thunderforge-pnpm-store \
  pnpm install --frozen-lockfile

# The client bundle, written to data/client, beside the demo and not after it.
FROM web-deps AS client-build
RUN pnpm -F @thunderforge/web run build

# The demo (spec 074), written to data/demo: static files and nothing else.
# Its scenes are the example maps the base-maps stage imported.
FROM web-deps AS demo-build
COPY apps/demo apps/demo
COPY --from=base-maps /out/base-maps apps/demo/public/maps
RUN pnpm -F @thunderforge/demo run build

# --- the homepage ------------------------------------------------------------
#
# thunderforge.dev: apps/landing at / and the demo at /demo/, served by nginx.
# Build it with `--target landing`; the server stays the default (last) stage.
# The homepage needs the demo and the wasm, never the server binary or the
# client bundle.
FROM demo-build AS landing-build
COPY apps/landing apps/landing
# Then a .br beside every asset of both, and the engine's sizes in the demo's
# engine.json (spec 090 US4): nginx has no brotli module, so it sends these.
RUN pnpm -F @thunderforge/landing run build \
  && node apps/landing/scripts/compress.mjs

FROM nginx:stable-alpine AS landing
# github-auth.sh signs the GitHub App's JWT with openssl. With no App and an
# empty token the star chart shows contributors only. `apk upgrade` takes the
# alpine fixes released after the base image was cut (brotli, libxml2, expat).
RUN apk upgrade --no-cache \
  && apk add --no-cache openssl
# The nameservers of /etc/resolv.conf, for the template's `resolver`.
ENV GITHUB_TOKEN="" \
  NGINX_ENTRYPOINT_LOCAL_RESOLVERS=1
COPY --chmod=755 apps/landing/github-auth.sh /docker-entrypoint.d/40-github-auth.sh
# Spec 086: browser telemetry to the project's endpoint, on by default.
# `TELEMETRY=false` serves `{"enabled":false}` and the pages load nothing for it.
ENV TELEMETRY=true \
  THUNDERFORGE_BROWSER_TELEMETRY_ENDPOINT=https://telemetry.thunderforge.dev \
  THUNDERFORGE_BROWSER_TELEMETRY_SAMPLE_RATE=1.0
COPY apps/landing/nginx.conf.template /etc/nginx/templates/default.conf.template
COPY --from=landing-build /build/apps/landing/dist /usr/share/nginx/html
COPY --from=landing-build /build/data/demo /usr/share/nginx/html/demo
EXPOSE 8080

# --- the homepage on our own server (spec 130) --------------------------------
#
# The same site as `landing`, from the same stage, served by
# apps/landing-server instead of nginx. Build it with `make homepage-image`.
# `landing` stays until the owner has accepted this one in production. It cooks
# only its own dependencies, into a cache of its own, as the gateway does.
FROM toolchain AS homepage-cook
WORKDIR /build
ENV CARGO_TERM_COLOR=never \
  SQLX_OFFLINE=true
COPY .cargo .cargo
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-homepage \
  cargo chef cook --release --recipe-path recipe.json -p thunderforge-landing-server

FROM homepage-cook AS homepage-build
COPY . .
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-homepage \
  cargo build --release -p thunderforge-landing-server \
  && install -D target/release/thunderforge-landing-server /out/thunderforge-landing-server \
  && strip /out/thunderforge-landing-server

# Distroless for the reasons `telemetry-gateway` gives below. Every setting has
# its default in the program (specs/130-homepage-server/contracts/settings.md).
FROM gcr.io/distroless/cc-debian13:nonroot AS homepage
COPY --from=homepage-build /out/thunderforge-landing-server /usr/local/bin/
COPY --from=landing-build /build/apps/landing/dist /srv/site
COPY --from=landing-build /build/data/demo /srv/site/demo
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/thunderforge-landing-server"]

# --- the public telemetry gateway (spec 086) ---------------------------------
#
# Its own image: the OTLP intake in front of the collector, published by
# `make push-telemetry-gateway`. Before `server`, so `server` stays the stage a
# plain `docker build` ends on. It cooks only its own dependencies, so a
# gateway image does not wait on the wasm crates.
FROM toolchain AS gateway-cook
WORKDIR /build
ENV CARGO_TERM_COLOR=never \
  SQLX_OFFLINE=true
COPY .cargo .cargo
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-gateway \
  cargo chef cook --release --recipe-path recipe.json -p thunderforge-telemetry-gateway

FROM gateway-cook AS gateway-build
COPY . .
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-gateway \
  cargo build --release -p thunderforge-telemetry-gateway \
  && install -D target/release/thunderforge-telemetry-gateway /out/thunderforge-telemetry-gateway \
  && strip /out/thunderforge-telemetry-gateway

# Distroless Debian 13, not the bookworm the toolchain links on: the binary
# needs only glibc, libgcc and CA certificates (glibc 2.41 runs what 2.36
# linked), bookworm's zlib1g CVE-2023-45853 has no fix, and a full trixie-slim
# carries unfixed HIGHs in packages the gateway never runs. `nonroot` is 65532.
FROM gcr.io/distroless/cc-debian13:nonroot AS telemetry-gateway
COPY --from=gateway-build /out/thunderforge-telemetry-gateway /usr/local/bin/
USER 65532:65532
EXPOSE 4318
ENTRYPOINT ["/usr/local/bin/thunderforge-telemetry-gateway"]

# --- the Discord companion (spec 123) -----------------------------------------
#
#   docker build --target thunderforge-discord -t thunderforge-discord .
#
# Its own image, published by `make push-discord`, and like the gateway's
# before `server`, so a plain `docker build` still ends on the server. It
# cooks only its own dependencies (no wasm, no server crate: the companion
# reaches the server only through Postgres). Its queries are checked against
# the committed `.sqlx/`, never a database. Release always: it is small.
FROM toolchain AS discord-cook
WORKDIR /build
ENV CARGO_TERM_COLOR=never \
  SQLX_OFFLINE=true
COPY .cargo .cargo
COPY --from=planner /build/recipe.json recipe.json
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-discord \
  cargo chef cook --release --recipe-path recipe.json -p thunderforge-discord-companion

FROM discord-cook AS discord-build
COPY . .
RUN --mount=type=cache,target=/build/target,id=thunderforge-target-discord \
  cargo build --release -p thunderforge-discord-companion \
  && install -D target/release/thunderforge-discord /out/thunderforge-discord \
  && strip /out/thunderforge-discord

# Distroless and nonroot, for the gateway's reasons above. It listens on
# nothing: it connects out to Discord and to the instance's Postgres. The
# bot token and the database URL come from the environment
# (docs/guides/discord-companion.md).
FROM gcr.io/distroless/cc-debian13:nonroot AS thunderforge-discord
COPY --from=discord-build /out/thunderforge-discord /usr/local/bin/
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/thunderforge-discord"]

# --- the server ---------------------------------------------------------------
#
# The same Debian release the binary was linked on, so glibc matches.
FROM debian:bookworm-slim AS server

RUN apt-get update \
  && apt-get install --no-install-recommends --yes \
  ca-certificates \
  curl \
  git \
  && rm -rf /var/lib/apt/lists/*

COPY --from=server-build /out/thunderforge /usr/local/bin/thunderforge
# No migrations directory: they are embedded in the binary, which applies them
# (baselining a database Diesel migrated) before it serves (spec 109).

# The game-system and interface packs the server lists at boot — `packs/` in
# the repository is what `scripts/dev.mjs` symlinks into `data/packs/` on a
# developer machine. Their writable siblings — assets, worlds, databases,
# config, modules — are volumes in compose.yml, so an image rebuild does not
# discard an instance's state.
COPY packs /srv/thunderforge/data/packs

# The built client. See the note at the top of this file on why it is here
# and not under the data directory.
COPY --from=client-build /build/data/client /srv/thunderforge/client

# The built demo (spec 074 FR-016). Served at `/demo` only while the instance
# setting `feature.demo` is on; off by default.
COPY --from=demo-build /build/data/demo /srv/thunderforge/demo

# The maps a new world can open on (spec 088): the same import the demo's
# scenes come from, with its credit and NOTICE.txt. Not under the data
# directory, for the client's reason: an image rebuild replaces them.
COPY --from=base-maps /out/base-maps /srv/base-maps

COPY scripts/container-entrypoint.sh /usr/local/bin/thunderforge-entrypoint
# Belt and braces: COPY carries the host's mode, and a script that arrives
# without the execute bit fails at `docker run`, not at `docker build`.
RUN chmod 0755 /usr/local/bin/thunderforge-entrypoint

ENV THUNDERFORGE_DATA_PATH=/srv/thunderforge/data \
  STATIC_DIR=/srv/thunderforge/client \
  DEMO_DIR=/srv/thunderforge/demo \
  THUNDERFORGE_BASE_MAPS_DIR=/srv/base-maps
# Spec 086: the binary's default, written down so `docker inspect` shows it.
ENV TELEMETRY=true
EXPOSE 30000

ENTRYPOINT ["/usr/local/bin/thunderforge-entrypoint"]
