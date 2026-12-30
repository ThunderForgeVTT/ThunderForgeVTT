#!/usr/bin/env bash
#
# Fetches the model files the local AI suite runs on (spec 112), verified.
#
#   scripts/local-ai-fetch-models.sh                     # the default model
#   scripts/local-ai-fetch-models.sh flux1-schnell-fp8   # another one
#
# Reads apps/thunderforge-local-ai/models/<model>.lock: one line per file,
# `<folder> <file> <bytes> <sha256> <url>`. Prints the model's licence first,
# downloads each file from its publisher with resume into
# ${MODELS_DIR:-<repo>/models}/<folder>/<file>, and checks its size and
# SHA-256. A file that does not match is deleted and reported; run the script
# again to fetch it again. Nothing else is ever deleted: the files of a model
# you used before stay where they are. Exits non-zero unless every file
# verifies.
#
# Needs bash, curl and sha256sum. The project never redistributes model
# weights: they come from the publisher, under the publisher's licence, and
# never from a third-party mirror.
#
# Gated models (a `# gated: <url>` line in the lock, as FLUX.1 [schnell] is)
# need a Hugging Face login that has accepted the model's terms: a token in
# HF_TOKEN, or the one `hf auth login` saved. The token is sent only to the
# publisher's host, and never on curl's command line.

set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
locks="$repo/apps/thunderforge-local-ai/models"
models_dir="${MODELS_DIR:-$repo/models}"
default_model="flux2-klein-4b"

known_models() {
  local lock
  for lock in "$locks"/*.lock; do
    basename "$lock" .lock
  done
}

usage() {
  cat <<USAGE
Usage: $(basename "$0") [model]

Downloads and verifies a model for ThunderForge's local AI suite into
\${MODELS_DIR:-$repo/models}.

Models:
$(known_models | sed 's/^/  /')

The default is $default_model (FLUX.2 [klein] 4B, about 9 GB). It needs no
account.

flux1-schnell-fp8 (about 17 GB, for the ComfyUI profile) is gated on Hugging
Face: accept its terms at
https://huggingface.co/black-forest-labs/FLUX.1-schnell with your account,
then either export HF_TOKEN=<a read token> or run \`hf auth login\` once.
USAGE
}

if [[ $# -gt 1 ]]; then
  usage >&2
  exit 2
fi
if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  usage
  exit 0
fi

model="${1:-$default_model}"
lock="$locks/$model.lock"
if [[ ! "$model" =~ ^[a-z0-9._-]+$ || ! -f "$lock" ]]; then
  echo "Unknown model: $model" >&2
  echo "Known models:" >&2
  known_models | sed 's/^/  /' >&2
  exit 2
fi

for tool in curl sha256sum; do
  command -v "$tool" >/dev/null || { echo "$tool is required" >&2; exit 2; }
done

# The licence, before anything is downloaded.
grep -E '^# (model|licence|gated):' "$lock" | sed 's/^# //'
echo

# A Hugging Face token: HF_TOKEN, then the one `hf auth login` saved.
hf_token="${HF_TOKEN:-${HUGGING_FACE_HUB_TOKEN:-}}"
token_file="${HF_TOKEN_PATH:-${HF_HOME:-$HOME/.cache/huggingface}/token}"
if [[ -z "$hf_token" && -r "$token_file" ]]; then
  hf_token="$(tr -d '[:space:]' <"$token_file")"
fi
gated="$(awk '$1 == "#" && $2 == "gated:" { print $3; exit }' "$lock")"
gated_hint() {
  local page="${gated:-https://huggingface.co}"
  echo "This model is gated: accept its terms at $page with your Hugging Face account, then log in (export HF_TOKEN=<read token>, or run: hf auth login)." >&2
}
if [[ -n "$gated" && -z "$hf_token" ]]; then
  gated_hint
  exit 2
fi

failed=0
while read -r folder file bytes sha url; do
  [[ -z "${folder:-}" || "$folder" == \#* ]] && continue
  if [[ "$folder" == */* || "$file" == */* || "$folder" == .* || "$file" == .* ]]; then
    echo "Refusing a lock entry with a path in it: $folder/$file" >&2
    failed=1
    continue
  fi
  dir="$models_dir/$folder"
  target="$dir/$file"
  mkdir -p "$dir"

  size_of() { stat -c %s "$1" 2>/dev/null || echo 0; }

  if [[ -f "$target" && "$(size_of "$target")" == "$bytes" ]] \
    && [[ "$(sha256sum "$target" | cut -d' ' -f1)" == "$sha" ]]; then
    echo "ok       $folder/$file (already verified)"
    continue
  fi

  # A file already at (or past) its full size failed the check above: resuming
  # it would ask for bytes past its end, so start it again.
  if [[ -f "$target" && "$(size_of "$target")" -ge "$bytes" ]]; then
    echo "MISMATCH $folder/$file: the file there does not verify; fetching it again" >&2
    rm -f -- "$target"
  fi

  echo "fetching $folder/$file ($bytes bytes)"
  # The token goes in a config read from stdin, so it is not in `ps`; only
  # for the publisher's own host.
  auth=""
  if [[ -n "$hf_token" && "$url" == https://huggingface.co/* ]]; then
    auth="header = \"Authorization: Bearer $hf_token\""
  fi
  status=0
  code="$(printf '%s\n' "$auth" | curl -K - -fL --retry 3 -C - -w '%{http_code}' -o "$target" "$url")" || status=$?
  if [[ $status -ne 0 ]]; then
    if [[ "$code" == "401" || "$code" == "403" ]]; then
      [[ -f "$target" && "$(size_of "$target")" == 0 ]] && rm -f -- "$target"
      gated_hint
      exit 2
    fi
    echo "FAILED   $folder/$file: the download did not finish; run again to resume" >&2
    failed=1
    continue
  fi

  actual_size="$(size_of "$target")"
  if [[ "$actual_size" != "$bytes" ]]; then
    echo "MISMATCH $folder/$file: $actual_size bytes, expected $bytes; deleted" >&2
    rm -f -- "$target"
    failed=1
    continue
  fi
  actual_sha="$(sha256sum "$target" | cut -d' ' -f1)"
  if [[ "$actual_sha" != "$sha" ]]; then
    echo "MISMATCH $folder/$file: SHA-256 $actual_sha, expected $sha; deleted" >&2
    rm -f -- "$target"
    failed=1
    continue
  fi
  echo "ok       $folder/$file"
done <"$lock"

if [[ $failed -ne 0 ]]; then
  echo "Some files did not verify. Run this again to fetch them." >&2
  exit 1
fi
echo "All files of $model verified in $models_dir."
