#!/usr/bin/env bash
# Fails if any tracked Rust or TypeScript source file exceeds MAX_LINES,
# except files in EXEMPT (pure data-struct files, where "split it" buys
# nothing — see the discussion that introduced this script: a 1000+-line file
# full of row structs isn't a testability problem the way a 1000+-line file
# full of logic is).
#
# Clippy has no "file too long" lint (only `too-many-lines-threshold`, which
# caps individual *function* length, configured in clippy.toml) — this
# script is the file-level counterpart. TypeScript joined it on 2026-10-12.
set -euo pipefail

MAX_LINES=1000

EXEMPT=(
  "crates/thunderforge-server/src/models.rs"   # row structs only, no logic to split out
)

cd "$(git rev-parse --show-toplevel)"

listed() {
  local f="$1"
  shift
  for e in "$@"; do
    [[ "$f" == "$e" ]] && return 0
  done
  return 1
}

files=()
while IFS= read -r -d '' file; do
  # Tracked but deleted in the worktree (not yet staged): nothing to measure.
  [[ -f "$file" ]] && files+=("$file")
done < <(git ls-files -z -- '*.rs' '*.ts' '*.tsx' '*.mts' '*.cts')

failed=0
# One `wc` for the lot: one per file took 22 s in the CI container. xargs may
# split the list, and `wc` totals each part, so a line named "total" is skipped
# (every real path here has an extension).
while read -r lines file; do
  [[ "$file" == total ]] && continue
  if [[ "$lines" -gt "$MAX_LINES" ]] && ! listed "$file" "${EXEMPT[@]}"; then
    echo "FAIL: $file has $lines lines (max $MAX_LINES) — split it by responsibility (Rust: a module directory, see auth/ and map_import/; TypeScript: sibling modules or hooks, see pages/world/)"
    failed=1
  fi
done < <(printf '%s\0' "${files[@]}" | xargs -0 wc -l)

if [[ "$failed" -eq 0 ]]; then
  echo "OK: no tracked .rs/.ts/.tsx file exceeds $MAX_LINES lines (outside the exempt list)."
fi

exit "$failed"
