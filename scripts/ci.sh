#!/usr/bin/env bash
#
# The CI pipeline, run through paws (github.com/mbround18/paws) so a laptop
# and GitHub Actions run the same thing: `make ci` here, `.github/workflows/
# ci.yaml` there.
#
# What it runs is what needs no cluster and no database: every check in
# `scripts/verify.mjs` (the pre-push hook's twenty-one) but its two clippy
# ones, which `make lint-host lint-wasm` covers with more targets and
# -D warnings; the `.sqlx/` check; the web typecheck; the web unit tests; the
# homepage's production build (with its bundle check); and `cargo test` for
# the homepage server and the crate it shares with the game server (spec 130).
#
# Not `make lint`: it trims target/ to the newest few builds of each crate,
# and one CI run builds a dependency in about a dozen configurations, so the
# trim deleted what this run and the next still needed. The last step trims
# by age and total size instead.
#
# Not here, and why:
#
# - every other `cargo test`: the server crate's tests need Postgres and RustFS, and
#   `paws run` has no service containers. They stay `make test-rust`.
# - e2e: proved per change with `pnpm e2e:<slice>`, locally. The exception is
#   the layout suite's quick tier (spec 104 FR-017a): it needs no stack, so
#   it runs here whenever the change touches what a screen is drawn from.
#
# The image mirrors the Dockerfile's `toolchain` stage (same Rust, Node, pnpm
# and wasm-pack versions), so a red check here is red in the image build too.
# Keep the versions below in step with the Dockerfile's ARGs.
#
# CI_NATIVE=1 runs the same steps directly, with no paws and no container:
# the self-hosted runner pod (the Dockerfile's `ci-runner` stage) already is
# that image, and has no Docker to start Dagger in. The pod's environment
# points cargo, pnpm, wasm-pack and Playwright at its cache volume.
set -euo pipefail

RUST_VERSION=1.100
NODE_VERSION=26.13.0
PNPM_VERSION=10.33.2
WASM_PACK_VERSION=0.15.2

native=${CI_NATIVE:-0}
if [ "$native" != 1 ] && ! command -v paws >/dev/null 2>&1; then
  echo "paws is not installed: curl -fsSL https://raw.githubusercontent.com/mbround18/paws/main/scripts/install.sh | sh" >&2
  exit 127
fi

cd "$(dirname "$0")/.."

# Spec 104 FR-017a: the layout quick tier gates a change to the UI. Decided
# here on the host, since the container has no history to diff. A diff that
# cannot be taken (a shallow clone with no origin/main) counts as touched;
# LAYOUT_CI=1 forces the tier, LAYOUT_CI=0 skips it.
ui_paths='^(apps/web/(src|e2e-layout)/|apps/web/(index\.html|vite\.config\.mts|package\.json)$|apps/demo/(src|scripts)/|packages/(ui|layout-fit)/|packs/interface/)'
layout_steps=()
layout_web=()
layout_rust=()
if [ "${LAYOUT_CI:-}" = 1 ]; then
  ui_touched=1
elif [ "${LAYOUT_CI:-}" = 0 ]; then
  ui_touched=0
elif changed=$(git diff --name-only origin/main...HEAD 2>/dev/null); then
  changed=$(printf '%s\n%s\n%s\n' "$changed" "$(git diff --name-only HEAD)" "$(git ls-files --others --exclude-standard)")
  if grep -Eq "$ui_paths" <<<"$changed"; then ui_touched=1; else ui_touched=0; fi
else
  ui_touched=1
fi
if [ "$ui_touched" = 1 ]; then
  echo "ci: the change touches the UI; the layout quick tier runs"
  # Natively the system libraries are in the image already, and installing
  # them would need root: only the browser is fetched (into the cache).
  if [ "$native" = 1 ]; then deps=; else deps=' --with-deps'; fi
  layout_web=("pnpm -F @thunderforge/web exec playwright install${deps} chromium")
  # The world pages run on the demo, and the demo will not start without its
  # map catalog, which is generated and gitignored. Dev profile, as
  # `make base-maps` builds it: the image codecs are optimised in dev.
  layout_rust=('cargo run -q -p thunderforge --bin thunderforge-demo-maps --features demo-maps -- examples/maps apps/demo/public/maps')
  layout_steps=('pnpm e2e:layout')
else
  echo "ci: no UI path changed; the layout quick tier is skipped"
fi

# The wasm packages are kept between runs in a cache volume of their own, one
# per wasm-pack version, which their pkg.sum leaves out.
# build.mjs still checks each one against everything it is built from, and
# rebuilds what changed. Natively dist/ belongs to the checkout: nothing to do.
wasm='ENGINE_PROFILE=dev node scripts/build.mjs --only-wasm'
if [ "$native" != 1 ]; then
  wasm="scripts/ci-dist-cache.sh load && $wasm && scripts/ci-dist-cache.sh save"
fi

# Everything between the install and the layout suite is one step of two lanes
# that run side by side: Rust, whose commands share target/ and so take turns,
# and web, which only reads the tree and finishes while Rust still compiles.
# verify.mjs is run by both, each naming what it leaves to the other, so a
# check added there runs in the web lane until someone says otherwise.
rust_lane=(
  'make lint-host lint-wasm'
  # Lint has just compiled every checked query offline; this is the rest of
  # `make check-sqlx`, the files no query uses any more.
  'node scripts/check-sqlx-offline.mjs --stale-only'
  'node scripts/verify.mjs --only=sdk,graphql-schema'
  'cargo test -p thunderforge-site -p thunderforge-landing-server'
  "${layout_rust[@]}"
)
web_lane=(
  'node scripts/verify.mjs --skip=rust-lint,engine-lint,sdk,graphql-schema'
  'pnpm -F @thunderforge/web run typecheck'
  'pnpm -F @thunderforge/web run test'
  'pnpm -F @thunderforge/landing run typecheck'
  'pnpm -F @thunderforge/landing run test'
  'pnpm -F @thunderforge/landing run build'
  "${layout_web[@]}"
)

steps=(
  "$wasm"
  'pnpm install --frozen-lockfile'
  "$(printf '%q ' node scripts/side-by-side.mjs --lane rust "${rust_lane[@]}" --lane web "${web_lane[@]}")"
  "${layout_steps[@]}"
  'GC_BUILD_KEEP=1000 GC_INCREMENTAL_KEEP=1000 make gc-target'
)

if [ "$native" = 1 ]; then
  export CARGO_TERM_COLOR=always
  for step in "${steps[@]}"; do
    echo "ci: $step"
    bash -euo pipefail -c "$step"
  done
  exit 0
fi

# Every checkout shares the cached target/, and cargo can take another
# checkout's build for this one's. Each step that uses it first corrects the
# file times (scripts/ci-file-times.mjs says how), and keeps other runs out of
# target/ until it is done. That can't be a step of its own: Dagger may reuse
# its result from an earlier run, and another run could come in between.
paws_steps=()
for step in "${steps[@]}"; do
  if [ "$step" != 'pnpm install --frozen-lockfile' ]; then
    step="flock --close target/.ci-lock sh -c $(printf '%q' "node scripts/ci-file-times.mjs && $step")"
  fi
  paws_steps+=(--step "$step")
done

# `paws run` leaves `.git` out of the upload. Several checks read
# `git ls-files`, so the first step indexes what was sent: the tree filtered
# by `.gitignore`, which is what a fresh checkout holds.
# `--toolchain rust` next to `--image` keeps the image and turns on paws's
# sccache when SCCACHE_BUCKET and the SCCACHE_AWS_* keys are set (CI sets
# them; locally it stays off). RUSTC_WRAPPER is set inside the container only.
# The `-2` caches are for runs that correct the file times. Rename them if that
# ever changes: a run without it must not share a target/ with one that has it.
exec paws run \
  --toolchain rust \
  --image "rust:${RUST_VERSION}-bookworm" \
  --apt ca-certificates,clang,curl,git,pkg-config,xz-utils,make \
  --setup 'arch=$(dpkg --print-architecture | sed s/amd64/x64/) && curl -fsSL "https://nodejs.org/dist/v'"${NODE_VERSION}"'/node-v'"${NODE_VERSION}"'-linux-${arch}.tar.xz" | tar -xJ -C /usr/local --strip-components=1' \
  --setup "npm install --global pnpm@${PNPM_VERSION}" \
  --setup "rustup target add wasm32-unknown-unknown && rustup component add clippy rustfmt" \
  --setup "cargo install wasm-pack --version ${WASM_PACK_VERSION} --locked" \
  --env CARGO_BUILD_JOBS \
  --env LAYOUT_WORKERS \
  --env CARGO_TERM_COLOR=always \
  --cache tf-ci-target-2=target \
  --cache tf-ci-cargo-registry=/usr/local/cargo/registry \
  --cache tf-ci-pnpm-store=/root/.local/share/pnpm/store \
  --cache tf-ci-wasm-pack=/root/.cache \
  --cache "tf-ci-dist-2-${WASM_PACK_VERSION}=/cache/dist" \
  --step 'git init -q && git add -A' \
  "${paws_steps[@]}"
