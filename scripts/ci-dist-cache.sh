#!/usr/bin/env bash
# Keep the wasm packages in dist/ between `make ci` runs. The container starts
# from a fresh tree, so without this every run links and wasm-opts all of them
# again, whatever changed.
#
#   scripts/ci-dist-cache.sh load   before scripts/build.mjs
#   scripts/ci-dist-cache.sh save   after it
#
# Loading never decides that a package is current: build.mjs does, by the
# pkg.sum over everything the package is built from. The lock is for two runs
# sharing the cache volume. Each package is swapped in whole, so a run that is
# killed can't leave a half-copied one behind a valid sum.
set -euo pipefail
cache=${CI_DIST_CACHE:-/cache/dist}
mkdir -p "$cache" dist
exec 9>"$cache/.lock"
flock 9
case "${1:-}" in
  load)
    for sum in "$cache"/*/pkg.sum; do
      [ -e "$sum" ] || continue
      cp -a "$(dirname "$sum")" dist/
    done
    ;;
  save)
    for sum in dist/*/pkg.sum; do
      [ -e "$sum" ] || continue
      name=$(basename "$(dirname "$sum")")
      rm -rf "$cache/.new"
      cp -a "dist/$name" "$cache/.new"
      rm -rf "${cache:?}/$name"
      mv "$cache/.new" "$cache/$name"
    done
    ;;
  *)
    echo "usage: $0 load|save" >&2
    exit 2
    ;;
esac
exit 0
