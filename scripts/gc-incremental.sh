#!/usr/bin/env bash
# Cap target/**/incremental without emptying it: per profile, keep the newest
# GC_INCREMENTAL_KEEP builds of each crate, then drop the least recently used
# until the profile's incremental dir is under GC_INCREMENTAL_MAX_MB.
# Each profile is pruned under cargo's own build locks, so a running build is
# skipped, never disturbed. Hygiene: always exits 0.
#   scripts/gc-incremental.sh [--dry-run]
set -u
keep=${GC_INCREMENTAL_KEEP:-2}
max_mb=${GC_INCREMENTAL_MAX_MB:-20480}
dry=${1:-}
target=${CARGO_TARGET_DIR:-target}

prune() { # $1 = incremental dir; runs while holding the profile lock
  local incr=$1 freed=0 d kb name total
  declare -A seen=()
  # Newest first; keep the first $keep per crate name (dir is <name>-<hash>).
  while IFS= read -r d; do
    name=${d##*/}; name=${name%-*}
    seen[$name]=$(( ${seen[$name]:-0} + 1 ))
    if (( seen[$name] > keep )); then
      kb=$(du -sk "$d" | cut -f1); freed=$((freed + kb))
      [[ $dry == --dry-run ]] || rm -rf -- "$d"
    fi
  done < <(ls -1dt "$incr"/*/ 2>/dev/null | sed 's:/$::')
  # Size cap: drop least recently used crate dirs until under the limit.
  total=$(du -sk "$incr" | cut -f1)
  [[ $dry == --dry-run ]] && total=$((total - freed))
  while (( total > max_mb * 1024 )) && IFS= read -r d; do
    kb=$(du -sk "$d" | cut -f1); freed=$((freed + kb)); total=$((total - kb))
    [[ $dry == --dry-run ]] || rm -rf -- "$d"
  done < <(ls -1dtr "$incr"/*/ 2>/dev/null | sed 's:/$::')
  (( freed >= 1024 )) && echo "gc: $([[ $dry == --dry-run ]] && echo would free || echo freed) $((freed / 1024)) MiB in $incr"
  return 0
}
export -f prune; export keep max_mb dry

[[ -d $target ]] || exit 0
command -v flock >/dev/null || { echo "gc: flock not found; incremental not capped"; exit 0; }
for incr in "$target"/*/incremental "$target"/*/*/incremental; do
  [[ -d $incr ]] || continue
  # Cargo 1.99 splits its lock in three; hold every one that exists.
  cmd=(bash -c 'prune "$1"' _ "$incr")
  for lock in "${incr%/incremental}"/.cargo-{lock,build-lock,artifact-lock}; do
    [[ -e $lock ]] && cmd=(flock -n "$lock" "${cmd[@]}")
  done
  [[ ${cmd[0]} == flock ]] || continue   # no cargo lock: not a cargo build dir
  "${cmd[@]}" || echo "gc: ${incr%/incremental} is building; incremental not capped"
done
exit 0
