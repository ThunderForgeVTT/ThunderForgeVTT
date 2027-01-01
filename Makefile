.PHONY: gc-cache ci gc base-maps image push landing-image push-landing homepage-image push-homepage telemetry-gateway-image push-telemetry-gateway discord-image push-discord clean-builds test-db-reset dev dev-tunnel seed services-up services-down services-down-clean migrate build clean format help lint lint-host lint-wasm check-file-length sqlx-prepare sqlx-dev-db check-sqlx test-rust e2e-stacks e2e-stacks-rm test-mail bench-blob-store test-torture-session test-torture-session-5 test-torture-session-10 test-torture-session-25 test-torture-session-50 test-torture-session-100 test-torture-clean container container-up container-down container-down-clean observability observability-check

# Loads DATABASE_URL (and anything else) from the repo-root .env for targets
# that shell out to tools which don't read it themselves.
ifneq (,$(wildcard .env))
include .env
export
endif

help:
	@echo "Targets:"
	@echo "  make dev              Start postgres+rustfs (if needed), run pending migrations, then start the app (frontend+backend)"
	@echo "  make dev-tunnel       Same as 'make dev', plus a cloudflared tunnel exposing the frontend publicly."
	@echo "                          Set TUNNEL_TOKEN + TUNNEL_HOSTNAME in .env for a stable hostname;"
	@echo "                          without them you get an ephemeral https://*.trycloudflare.com URL"
	@echo "  make services-up      Start postgres+rustfs only (docker compose), detached"
	@echo "  make services-down    Stop postgres+rustfs, keep their data volumes"
	@echo "  make test-rust        cargo test (ARGS=...) against the test database, thunderforge_test"
	@echo "  make test-db-reset    Drop and rebuild the test database (migrated, empty)"
	@echo "  make test-mail        SMTP tests against a real Mailpit (starts it first)"
	@echo "  make bench-blob-store OPFS throughput, both paths, in a real browser (needs pnpm dev)"
	@echo "  make services-down-clean  Stop postgres+rustfs and DELETE their data volumes"
	@echo "  make migrate          Run pending migrations against DATABASE_URL"
	@echo "  make seed             Seed local demo logins (admin/admin, user1/user1, user2/user2) + a ready-to-play world"
	@echo "  make build            Production build (engine WASM + backend + frontend); runs make gc first"
	@echo "  make gc               Delete build output unused for GC_DAYS (cargo-sweep) and trim Docker's build cache to GC_DOCKER_KEEP"
	@echo "  make clean            Remove build output (dist/)"
	@echo "  make container        Build the app image from source (docker compose build; no host toolchain needed)"
	@echo "  make container-up     Start the whole app (app+postgres+rustfs+mailpit) detached on http://localhost:42080"
	@echo "  make container-down   Stop it, keep the instance's data"
	@echo "  make container-down-clean  Stop it and DELETE the instance (database, uploads, worlds)"
	@echo "  make image            Build the dev image (IMAGE) from the tree"
	@echo "  make push             Build, push the dev image (IMAGE) and restart its deployment (KUBE_CONTEXT/KUBE_NAMESPACE/DEPLOY)"
	@echo "  make push-landing     Build and push the thunderforge.dev image (LANDING_IMAGE, a release build) and restart deploy/$(LANDING_DEPLOY)"
	@echo "  make homepage-image           Build thunderforge.dev on our own server (HOMEPAGE_IMAGE, spec 130)"
	@echo "  make push-homepage    Build and push it, and restart deploy/$(LANDING_DEPLOY) once its manifest is switched"
	@echo "  make telemetry-gateway-image  Build the public telemetry gateway image (TELEMETRY_GATEWAY_IMAGE)"
	@echo "  make push-telemetry-gateway   Build and push it; Flux's Deployment pulls Always, so restart it to roll out"
	@echo "  make discord-image            Build the Discord companion image (DISCORD_IMAGE)"
	@echo "  make push-discord             Build and push it"
	@echo "  make clean-builds     Show what old cargo output and finished worktrees can go (ARGS=--apply deletes it)"
	@echo "  make format           Run prettier + cargo fmt"
	@echo "  make ci               The CI pipeline (verify, lint, web typecheck + unit tests) in a container, via paws"
	@echo "  make lint             Run cargo clippy (-D warnings) plus the file-length check"
	@echo "  make lint-host        Clippy the workspace for the host target (everything but the wasm-only engine)"
	@echo "  make lint-wasm        Clippy the browser crates for wasm32-unknown-unknown, the target they ship to"
	@echo "  make check-file-length  Fail if any tracked .rs/.ts/.tsx file exceeds 1000 lines (see scripts/check-file-length.sh)"
	@echo ""
	@echo "Load/torture tiers (standalone — no other target ever runs these):"
	@echo "  make test-torture-session  Run the cheap 5-session tier (alias for test-torture-session-5)"
	@echo "  make test-torture-session-N  Run the N-session tier, N one of 5, 10, 25, 50, 100 (scripts/torture.mjs)"
	@echo "                          25/50/100 ask for confirmation: y/N prompt on a TTY, otherwise CONFIRM=1 is required"
	@echo "  make test-torture-clean  Remove orphaned tf-torture-* compose projects and apps/web/torture-results/"

dev: services-up migrate seed
	@node scripts/clean-builds.mjs --hint || true
	pnpm dev

dev-tunnel: services-up migrate seed
	@node scripts/clean-builds.mjs --hint || true
	@command -v cloudflared >/dev/null 2>&1 || { \
		echo "cloudflared not found. Install it: https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/"; \
		exit 1; \
	}
	pnpm dev --tunnel

services-up:
	@if [ ! -f .env ]; then \
		echo "No .env found at repo root — copy .env.example to .env first (see .env.example)."; \
		exit 1; \
	fi
	docker compose -f compose.dev.yml up -d
	@echo "Waiting for postgres to accept connections..."
	@until docker compose -f compose.dev.yml exec -T postgres pg_isready -U postgres >/dev/null 2>&1; do sleep 1; done
	@echo "postgres is ready."
	@# rustfs holds every uploaded map and token image. The backend starts
	@# without it and then fails per-request, which reads as "the asset is
	@# broken" rather than "the object store is not up yet" — so it is waited
	@# for here, beside postgres, rather than discovered later. Any HTTP
	@# answer means it is listening; a 403 from an unauthenticated probe is a
	@# perfectly good sign of life.
	@echo "Waiting for rustfs to accept connections..."
	@i=0; until curl -s -o /dev/null --max-time 2 http://127.0.0.1:9000 || [ $$i -ge 60 ]; do 		i=$$((i+1)); sleep 1; 	done; 	if [ $$i -ge 60 ]; then 		echo "rustfs did not answer on :9000 after 60s — uploads and map imports will fail."; 		exit 1; 	fi
	@echo "rustfs is ready."
	@# mailpit catches everything this instance sends in development. Unlike
	@# postgres and rustfs the backend does not need it to start — mail simply
	@# resolves as unconfigured and messages are held — so this waits but does
	@# not fail the target. A developer who has not started it should get a
	@# working stack and a note, not a refusal to come up.
	@echo "Waiting for mailpit to accept connections..."
	@i=0; until curl -s -o /dev/null --max-time 2 http://127.0.0.1:8025 || [ $$i -ge 20 ]; do \
		i=$$((i+1)); sleep 1; \
	done; \
	if [ $$i -ge 20 ]; then \
		echo "mailpit did not answer on :8025 — mail will resolve as unconfigured (see make test-mail)."; \
	else \
		echo "mailpit is ready."; \
	fi

services-down:
	docker compose -f compose.dev.yml stop

services-down-clean:
	docker compose -f compose.dev.yml down -v

# Spec 109: the server binary migrates (baselining a database Diesel
# migrated); no separate CLI to install.
migrate:
	cargo run -q -p thunderforge -- migrate

# Local demo logins and a world that is ready to play, so a fresh clone can
# be tested by a person instead of only by the e2e suite.
#
# The passwords are deliberately weaker than the application's own 12
# character minimum, which is exactly why this is guarded. The seed writes
# real Argon2id hashes straight into `users`, bypassing the registration
# validation that would refuse "admin" outright — so it must never reach a
# database anyone else can log into.
#
# Idempotent: every insert is keyed on a fixed UUID with ON CONFLICT DO
# NOTHING, so `make dev` re-running it costs one no-op query per row.
seed:
	@command -v psql >/dev/null 2>&1 || { 		echo "psql not found — skipping the demo seed. Install postgresql-client to get local logins."; 		exit 0; 	}
	@case "$(DATABASE_URL)" in 		*@localhost*|*@127.0.0.1*|*@postgres*|*@db*) ;; 		*) echo "Refusing to seed demo accounts into a non-local DATABASE_URL."; 		   echo "These passwords are below the app's own minimum and exist for local testing only."; 		   exit 1 ;; 	esac
	@# A DATABASE_URL with no port does not mean the same thing to every tool.
	@# the server falls back to 5432; a psql from a multi-cluster
	@# install can default to 5433 and then report "connection refused" for a
	@# database that is running perfectly well. Naming the port when the URL
	@# omits one makes this agree with the application rather than with
	@# whatever the local libpq was compiled to prefer.
	@url="$(DATABASE_URL)"; 	case "$$url" in 		*@*:[0-9]*/*) ;; 		*) url=$$(printf '%s' "$$url" | sed -E 's#@([^:/@]+)/#@\1:5432/#') ;; 	esac; 	psql "$$url" -q -v ON_ERROR_STOP=1 -f crates/thunderforge-server/seeds/demo_accounts.sql
	@echo "Seeded: admin/admin (site admin), user1/user1 (GM), user2/user2 (player), with a world ready to play."

build: gc
	pnpm build

# Keep Rust's build output from eating the disk. cargo-sweep deletes whatever in
# target/ no build has used for GC_DAYS: incremental caches for feature and
# profile combinations nothing builds any more, and dependencies an older
# Cargo.lock compiled. cargo-sweep 0.8 misses two kinds of growth, which held
# 112 GB of a 128 GB target/ on 2026-12-14: incremental session dirs (capped by
# scripts/gc-incremental.sh) and cargo 1.100's build/<crate>/<hash>/ dirs,
# where compiled artifacts and their debug info now live (pruned by
# scripts/gc-build-dir.sh). Both skip a profile cargo is building. Docker's build cache is capped at GC_DOCKER_KEEP, least
# recently used first; the `target/` cache mount every Rust stage of the
# Dockerfile shares grows by several GB with each Cargo.lock change, and the
# cap is what trims it. Neither tool is required: a missing one is skipped
# with a note, never a failed build.
GC_DAYS ?= 14
GC_DOCKER_KEEP ?= 40GB
gc:
	@if command -v cargo-sweep >/dev/null 2>&1; then \
		cargo sweep --time $(GC_DAYS); \
	else \
		echo "gc: cargo-sweep not installed, target/ left as is (cargo install cargo-sweep --locked)"; \
	fi
	@$(MAKE) --no-print-directory gc-target
	@if docker info >/dev/null 2>&1; then \
		docker builder prune -f --max-used-space $(GC_DOCKER_KEEP) | tail -1; \
	else \
		echo "gc: docker not running, its build cache left as is"; \
	fi
	@node scripts/e2e/stack.mjs gone-note || true

# The two fast passes alone (under a second warm), so test-rust and lint can
# run them every time without waiting on cargo-sweep or Docker.
gc-target:
	@GC_DAYS=$(GC_DAYS) scripts/gc-incremental.sh
	@GC_DAYS=$(GC_DAYS) scripts/gc-build-dir.sh

# The self-hosted CI runner's cache volume, after every job (ci.yaml): the
# same passes as `gc` on the target/ the pod's CARGO_TARGET_DIR names. No
# Docker there. Never fails the job: the cache is only a cache, and a trim
# that errors costs disk, not correctness.
#
# Age only, no per-crate caps: one CI run builds a dependency in a dozen
# configurations (host and wasm, build and clippy, each feature set, and the
# proc-macros and build scripts for each), so keeping the newest few, as a
# laptop wants, deletes what the next job needs (serde had 11 after one run).
# The cluster's cache-volume alert covers size.
#
# Not `pnpm store prune`: the checkout and the store are on different
# filesystems in the pod, so pnpm copies rather than hard-links, every
# package looks unreferenced, and a prune empties the store after each job.
gc-cache:
	-cargo sweep --time $(GC_DAYS)
	-@GC_DAYS=$(GC_DAYS) GC_INCREMENTAL_KEEP=1000 GC_INCREMENTAL_MAX_MB=1000000 scripts/gc-incremental.sh
	-@GC_DAYS=$(GC_DAYS) GC_BUILD_KEEP=1000 scripts/gc-build-dir.sh

# The maps a new world can open on (spec 088), written where .env.example's
# THUNDERFORGE_BASE_MAPS_DIR points: each example map as the server serves it,
# with maps.json, the credit and NOTICE.txt beside them. The image builds the
# same thing into /srv/base-maps.
base-maps:
	cargo run -q -p thunderforge --bin thunderforge-demo-maps --features demo-maps -- examples/maps target/base-maps
	@test -f target/base-maps/NOTICE.txt || { echo "base-maps: no NOTICE.txt was written"; exit 1; }

clean:
	pnpm clean

# The whole app in containers, built from source, on a port block that
# collides with nothing: http://localhost:42080. compose.yml is the install,
# and publishes only the app (compose.ports.yml adds the rest on 127.0.0.1);
# compose.dev.yml is the dependency stack a host-run `make dev` uses.
#
# Nothing here needs a host toolchain: the Dockerfile's stages compile
# the engine, the client and the server itself. A cold build is long (see the
# note in the Dockerfile); BuildKit cache mounts make the next one short.
container:
	docker compose build

container-up:
	docker compose up -d
	@echo "ThunderForge is coming up at http://localhost:42080"
	@echo "It starts unconfigured, so the first-run wizard greets you; its setup"
	@echo "link is in the app log:"
	@echo "  docker compose logs app | grep /setup/"

container-down:
	docker compose down

# Stops it and deletes the instance: database, uploads, worlds, the lot.
container-down-clean:
	docker compose down -v

# Build the image from the tree as it is, ship it, and roll the dev deployment
# onto it. `push` builds first because `make build` is the host build and never
# touched the image: pushing alone shipped whatever image was last built. The
# image is a dev build (unoptimised engine, debug server) unless CI=true;
# BUILD_PROFILE=release forces the other.
#
# thunderforge-dev is Flux's (fluxified overlays/applications/thunderforge).
# Every image carries its commit (sha-<short>, plus -dirty-<time> for a tree
# with uncommitted changes) beside the moving IMAGE tag, and the deploy is
# scripts/flux-deploy.sh pointing fluxified at that tag. Rolling back is
# reverting that commit in fluxified.
IMAGE_REPO ?= mbround18/thunderforgevtt
IMAGE ?= $(IMAGE_REPO):develop
KUBE_CONTEXT ?= default
KUBE_NAMESPACE ?= thunderforge-dev
DEPLOY ?= thunderforge
BUILD_PROFILE ?= $(if $(filter true,$(CI)),release,dev)
GIT_SHORT := $(shell git rev-parse --short=8 HEAD 2>/dev/null)
GIT_DIRTY := $(shell git status --porcelain 2>/dev/null | head -c1)
BUILD_STAMP := $(shell date -u +%Y%m%d%H%M%S)
IMAGE_VERSION ?= sha-$(GIT_SHORT)$(if $(GIT_DIRTY),-dirty-$(BUILD_STAMP))
image:
	docker build --target server --build-arg BUILD_PROFILE=$(BUILD_PROFILE) \
	  -t $(IMAGE) -t $(IMAGE_REPO):$(IMAGE_VERSION) .

push: image
	docker push $(IMAGE)
	docker push $(IMAGE_REPO):$(IMAGE_VERSION)
	KUBE_CONTEXT=$(KUBE_CONTEXT) KUBE_NAMESPACE=$(KUBE_NAMESPACE) scripts/flux-deploy.sh \
	  app-deployment.yaml $(IMAGE_REPO) $(IMAGE_REPO):$(IMAGE_VERSION) $(DEPLOY)

# thunderforge.dev: the homepage and the demo, served by nginx (the Dockerfile's
# `landing` stage). Always a release build: it is the public site.
LANDING_IMAGE ?= $(IMAGE_REPO):landing
LANDING_DEPLOY ?= thunderforge-landing
landing-image:
	docker build --target landing --build-arg BUILD_PROFILE=release \
	  -t $(LANDING_IMAGE) -t $(IMAGE_REPO):landing-$(IMAGE_VERSION) .

push-landing: landing-image
	docker push $(LANDING_IMAGE)
	docker push $(IMAGE_REPO):landing-$(IMAGE_VERSION)
	KUBE_CONTEXT=$(KUBE_CONTEXT) KUBE_NAMESPACE=$(KUBE_NAMESPACE) scripts/flux-deploy.sh \
	  landing.yaml $(IMAGE_REPO) $(IMAGE_REPO):landing-$(IMAGE_VERSION) $(LANDING_DEPLOY) nginx

# Spec 130: the same site on our own server (the Dockerfile's `homepage` stage).
# `push-homepage` deploys it only once fluxified's landing.yaml is written for
# it; until then it pushes the image and stops (docs/CONTRIBUTING.md,
# "Deploying thunderforge.dev").
HOMEPAGE_IMAGE ?= $(IMAGE_REPO):homepage
homepage-image:
	docker build --target homepage --build-arg BUILD_PROFILE=release \
	  -t $(HOMEPAGE_IMAGE) -t $(IMAGE_REPO):homepage-$(IMAGE_VERSION) .

push-homepage: homepage-image
	docker push $(HOMEPAGE_IMAGE)
	docker push $(IMAGE_REPO):homepage-$(IMAGE_VERSION)
	KUBE_CONTEXT=$(KUBE_CONTEXT) KUBE_NAMESPACE=$(KUBE_NAMESPACE) scripts/flux-deploy.sh \
	  landing.yaml $(IMAGE_REPO) $(IMAGE_REPO):homepage-$(IMAGE_VERSION) $(LANDING_DEPLOY) landing

# Spec 086 (contracts/telemetry-gateway.md): the public OTLP intake in front of
# the collector. The Deployment is Flux's, so this only builds and pushes.
TELEMETRY_GATEWAY_IMAGE ?= mbround18/thunderforgevtt:telemetry-gateway
telemetry-gateway-image:
	docker build --target telemetry-gateway -t $(TELEMETRY_GATEWAY_IMAGE) .

push-telemetry-gateway: telemetry-gateway-image
	docker push $(TELEMETRY_GATEWAY_IMAGE)

# Spec 123: the Discord companion, a program of its own beside the server
# (docs/guides/discord-companion.md). Its Deployment is the operator's, so
# this only builds and pushes. Locally: compose.discord.yml.
DISCORD_IMAGE ?= mbround18/thunderforgevtt:discord
discord-image:
	docker build --target thunderforge-discord -t $(DISCORD_IMAGE) .

push-discord: discord-image
	docker push $(DISCORD_IMAGE)

# Spec 086 (contracts/observability-apply.md): dashboards and alert rules.
# The landing's exporter sidecar and the server's OTLP endpoint are in the
# Deployments themselves now, in fluxified; this applies what is left, and is
# idempotent.
OBS_DIR ?= deploy/k8s/observability
observability: observability-check
	kubectl --context $(KUBE_CONTEXT) apply -k $(OBS_DIR)

# Offline: the kustomization builds, every dashboard parses, every name a
# panel or alert reads is one something sends (SC-008), and promtool agrees
# with the rules (it reads a rule file, so it is given the PrometheusRule's spec).
observability-check:
	kubectl kustomize $(OBS_DIR) > /dev/null
	OBS_DIR=$(OBS_DIR) node scripts/check-observability.mjs
	@if command -v promtool >/dev/null 2>&1; then \
	  rules=$$(mktemp); \
	  sed -n '/^spec:/,$$p' $(OBS_DIR)/prometheus-rules.yaml | tail -n +2 | sed 's/^  //' > $$rules; \
	  promtool check rules $$rules; status=$$?; rm -f $$rules; exit $$status; \
	else \
	  echo "observability-check: promtool not installed, rule syntax not checked (https://prometheus.io/download/)"; \
	fi

# Trim cargo's build output without throwing away the warm cache: incremental
# sessions no crate reads, cargo units unused for a week, and agent worktrees
# that are clean, merged and not in use. A dry run unless ARGS has --apply;
# see scripts/clean-builds.mjs for what it keeps and why.
#   make clean-builds
#   make clean-builds ARGS="--apply"
clean-builds:
	@node scripts/clean-builds.mjs $(ARGS)

format:
	pnpm format

# Two passes, because the workspace has two compilation targets and neither
# one covers the other.
#
# `thunderforge_engine` ships only as wasm (`wasm-pack --target web`, see
# scripts/shared.mjs). Almost everything in it — `start`, the plugin wiring,
# the whole external-command enum — sits behind `cfg(target_arch = "wasm32")`,
# so a host-target clippy reports fifty-odd items as dead code that are in
# fact the entire product. Linting it for the host was worse than not linting
# it: the noise is what made `make lint` unrunnable, and an unrunnable lint
# gate catches nothing. It is linted for the target it actually ships to.
#
# Conversely the wasm pass cannot replace the host pass: `thunderforge-server`
# and everything it pulls in does not build for wasm at all.
lint: gc-target lint-host lint-wasm check-file-length

# What GitHub Actions runs (.github/workflows/ci.yaml), in the same container,
# through paws. Needs paws and dagger; scripts/ci.sh says how to install paws.
ci:
	@./scripts/ci.sh

lint-host:
	cargo clippy --workspace --exclude thunderforge-engine --all-targets -- -D warnings

lint-wasm:
	cargo clippy -p thunderforge-engine -p thunderforge-cache-browser -p thunderforge-opfs \
		--target wasm32-unknown-unknown --all-targets -- -D warnings
	cargo clippy -p thunderforge-combat --features wasm \
		--target wasm32-unknown-unknown --all-targets -- -D warnings
	# Spec 126: the rules conditions, saves and statuses run by, for the browser.
	cargo clippy -p thunderforge-rules --features wasm \
		--target wasm32-unknown-unknown --all-targets -- -D warnings
	# The demo's dice (spec 074): the same crate, with its browser façade.
	cargo clippy -p thunderforge-dice --features thunderforge-dice/wasm \
		--target wasm32-unknown-unknown --all-targets -- -D warnings
	# The sheet importer's PDF reader: a lopdf upgrade once built for the host
	# and not for the browser.
	cargo clippy -p thunderforge-pdf --features thunderforge-pdf/wasm \
		--target wasm32-unknown-unknown --all-targets -- -D warnings

check-file-length:
	@./scripts/check-file-length.sh

# Spec 109 (contracts §3): write `.sqlx/`, the metadata checked queries build
# against offline. Needs the checkout's stack (`make e2e-stacks`). Run it after
# adding or changing a query, and commit `.sqlx/` with the change.
sqlx-prepare:
	@node scripts/sqlx-prepare.mjs

# Spec 109: a migrated database the query macros check against while you
# iterate; `eval "$(node scripts/sqlx-dev-db.mjs)"` sets the environment.
sqlx-dev-db:
	@node scripts/sqlx-dev-db.mjs

# Spec 109: `.sqlx/` builds offline and holds nothing stale. No database.
check-sqlx:
	@node scripts/check-sqlx-offline.mjs

# `cargo test`, with the stack the server crate needs.
#
# Tests use their own database, `thunderforge_test` (TEST_DATABASE_URL names
# another), created and migrated on demand by crates/thunderforge-server/src/test_support.rs,
# which refuses the development database and the e2e shards'. That is what
# makes this safe beside an e2e run: they used to share the development
# database's global settings rows, and a `cargo test` turned a green run red.
# It no longer refuses while one is live; it still competes for CPU.
#   make test-rust ARGS="-p thunderforge-server --lib settings"
#
# STACK=checkout runs them against this checkout's own e2e stack instead of
# the development one (spec 089): its postgres, and its RustFS with the
# canvas bucket made. The stack is started if it is not up.
#   make test-rust STACK=checkout
test-rust: gc-target
ifeq ($(STACK),checkout)
	@eval "$$(node scripts/e2e/stack.mjs env)" && \
		export TEST_DATABASE_URL RUSTFS_ENDPOINT && \
		RUST_MIN_STACK=16777216 cargo test $(ARGS)
else
	RUST_MIN_STACK=16777216 cargo test $(ARGS)
endif

# Every checkout's e2e stack (spec 089): status, the checkout it belongs to
# (or that it is gone), and what its volumes hold.
e2e-stacks:
	@node scripts/e2e/stack.mjs list

# Remove one, with its volumes, after a y/N:
#   make e2e-stacks-rm STACK=tf-keen-oak-44oe-c82e03
e2e-stacks-rm:
	@test -n "$(STACK)" || { echo "e2e-stacks-rm: name one, STACK=<project> (make e2e-stacks lists them)"; exit 2; }
	@node scripts/e2e/stack.mjs rm $(STACK)

# Drop the test database and rebuild it, migrated and empty. Tests recreate it
# on demand anyway; this is for starting clean. A running `cargo test` loses
# its connections.
test-db-reset:
	@node scripts/test-db.mjs reset

# The mail tests that talk to a real SMTP server.
#
# They are `#[ignore]`d because they need Mailpit, which a plain `cargo test`
# cannot start — and an ignored test that says how to run it is honest, while
# one that silently passes when its server is absent is worse than nothing.
# The consequence was that they were written, correct, and never run. This
# target is the way they get run: it starts the service first, so "I forgot to
# start Mailpit" is not a reason a mail regression ships.
# OPFS throughput, both ways, in a real browser.
#
# Spec 043's gate. It needs a secure context (OPFS refuses otherwise) and a
# dedicated worker, so it drives a real browser against the dev server rather
# than measuring anything in Node — a figure taken anywhere else would be a
# figure about something else.
#
# Run `pnpm dev` first; 127.0.0.1 counts as a secure context.
bench-blob-store:
	node scripts/bench-blob-store.mjs --browser=chromium
	node scripts/bench-blob-store.mjs --browser=firefox

test-mail:
	docker compose -f compose.dev.yml up -d mailpit
	cargo test -p thunderforge-server --lib mail::smtp_integration -- --ignored --test-threads=1

# Load/torture tiers. Deliberately standalone: nothing depends on these and
# they are wired into no aggregate target, because each one stands up its own
# throwaway stack (compose.torture.yml) and takes minutes. They run only
# because somebody typed the name.
#
# 5 and 10 are cheap enough to run on request. 25, 50 and 100 additionally
# require confirmation — an interactive y/N prompt when stdin is a TTY, and
# CONFIRM=1 when it is not, so CI fails fast instead of hanging on a read.
torture-confirm = \
	if [ "$(CONFIRM)" = "1" ]; then \
		:; \
	elif [ -t 0 ]; then \
		printf "This starts a %s-session torture storm (throwaway containers, several minutes). Continue? [y/N] " "$(1)"; \
		read reply; \
		case "$$reply" in \
			[yY]|[yY][eE][sS]) ;; \
			*) echo "Aborted."; exit 1;; \
		esac; \
	else \
		echo "Refusing to start the $(1)-session torture tier without confirmation."; \
		echo "Run it from a terminal, or set CONFIRM=1:  make test-torture-session-$(1) CONFIRM=1"; \
		exit 1; \
	fi

test-torture-session: test-torture-session-5

test-torture-session-5:
	pnpm torture:5

test-torture-session-10:
	pnpm torture:10

test-torture-session-25:
	@$(call torture-confirm,25)
	pnpm torture:25

test-torture-session-50:
	@$(call torture-confirm,50)
	pnpm torture:50

test-torture-session-100:
	@$(call torture-confirm,100)
	pnpm torture:100

# For the Ctrl-C case only — the runner tears its own stack down on both
# success and failure.
test-torture-clean:
	@projects=$$(docker compose ls --all -q 2>/dev/null | grep '^tf-torture-' || true); \
	if [ -n "$$projects" ]; then \
		for project in $$projects; do \
			echo "Removing torture project $$project"; \
			docker compose -f compose.torture.yml -p "$$project" down -v --remove-orphans; \
		done; \
	else \
		echo "No leftover tf-torture-* compose projects."; \
	fi
	rm -rf apps/web/torture-results
