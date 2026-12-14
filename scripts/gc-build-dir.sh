#!/usr/bin/env bash
# Prune cargo 1.100's build-dir layout, target/<profile>/build/<crate>/<hash>/,
# which cargo-sweep 0.8 does not understand. Since that layout, compiled
# artifacts and their split debug info (.dwo) live here too, so a crate like
# thunderforge-server leaves one multi-GB directory per flag combination that
# ever built it, and they are never reused once a newer build replaces them.
#
# Per crate, a hash dir goes when its newest file is older than GC_DAYS, or
# when it is past the newest GC_BUILD_KEEP of that crate. A pruned dir that
# was still wanted costs one rebuild, never a wrong build: cargo fingerprints
# every unit and rebuilds whatever is missing.
#
# Each profile is pruned under cargo's own locks, so a running build is
# skipped, never disturbed. Hygiene: always exits 0.
#   scripts/gc-build-dir.sh [--dry-run]
set -u
days=${GC_DAYS:-14}
keep=${GC_BUILD_KEEP:-6}
dry=${1:-}
target=${CARGO_TARGET_DIR:-target}

prune() { # $1 = <profile>/build; runs while holding the profile's locks
  local build=$1 freed=0 kb d
  # One walk of every fingerprint file: "<crate>/<hash> <mtime>". cargo
  # rewrites a unit's fingerprint whenever it builds it, so the newest one is
  # when the dir was last built. awk keeps each dir's newest mtime, ranks the
  # dirs of a crate newest first and prints the ones to drop.
  while IFS= read -r d; do
    kb=$(du -sk "$d" | cut -f1); freed=$((freed + kb))
    [[ $dry == --dry-run ]] || rm -rf -- "$d"
  done < <(find "$build" -mindepth 4 -maxdepth 4 -path '*/fingerprint/*' -type f -printf '%h %T@\n' |
    awk -v keep="$keep" -v cutoff="$(( $(date +%s) - days * 86400 ))" '
      { dir = $1; sub(/\/fingerprint$/, "", dir); if ($2 > newest[dir]) newest[dir] = $2 }
      END {
        for (dir in newest) print newest[dir], dir
      }' | sort -k1,1nr |
    awk -v keep="$keep" -v cutoff="$(( $(date +%s) - days * 86400 ))" '
      { crate = $2; sub(/\/[^\/]+$/, "", crate); n[crate]++
        if (n[crate] > keep || $1 < cutoff) print $2 }')
  (( freed >= 1024 )) && echo "gc: $([[ $dry == --dry-run ]] && echo would free || echo freed) $((freed / 1024)) MiB in $build"
  return 0
}
export -f prune; export days keep dry

[[ -d $target ]] || exit 0
command -v flock >/dev/null || { echo "gc: flock not found; build dirs not pruned"; exit 0; }
for build in "$target"/*/build "$target"/*/*/build; do
  [[ -d $build ]] || continue
  # Only the new layout: build/<crate>/<hash>/. The old one keeps build-script
  # output as build/<crate>-<hash>/, which cargo-sweep already handles.
  compgen -G "$build/*/*/fingerprint" >/dev/null || continue
  cmd=(bash -c 'prune "$1"' _ "$build")
  for lock in "${build%/build}"/.cargo-{lock,build-lock,artifact-lock}; do
    [[ -e $lock ]] && cmd=(flock -n "$lock" "${cmd[@]}")
  done
  [[ ${cmd[0]} == flock ]] || continue   # no cargo lock: not a cargo build dir
  "${cmd[@]}" || echo "gc: ${build%/build} is building; build dirs not pruned"
done
exit 0
