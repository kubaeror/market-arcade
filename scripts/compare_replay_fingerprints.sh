#!/usr/bin/env bash
# Compare deterministic replay fingerprint artifacts across CI matrix runners.
#
# Usage: scripts/compare_replay_fingerprints.sh ARTIFACT_DIR [EXPECTED_COUNT]
#
# Recursively finds replay-fingerprint.txt files, validates scenario/seed/ticks/
# schema/fingerprint fields, and fails (exit 1) if any platform/artifact differs,
# is malformed, or fewer than EXPECTED_COUNT (default 1) artifacts are present.

set -euo pipefail

if (($# < 1 || $# > 2)); then
  printf 'usage: %s ARTIFACT_DIR [EXPECTED_COUNT]\n' "$0" >&2
  exit 2
fi

DIR="$1"
EXPECTED_COUNT="${2:-1}"
[[ "$EXPECTED_COUNT" =~ ^[1-9][0-9]*$ ]] || {
  printf '[compare-replay] ERROR: EXPECTED_COUNT must be a positive integer\n' >&2
  exit 2
}
[[ -d "$DIR" ]] || {
  printf '[compare-replay] ERROR: artifact directory not found: %s\n' "$DIR" >&2
  exit 1
}

mapfile -d '' -t FILES < <(find "$DIR" -type f -name 'replay-fingerprint.txt' -print0 | sort -z)
COUNT="${#FILES[@]}"
if ((COUNT < EXPECTED_COUNT)); then
  printf '[compare-replay] ERROR: expected at least %d artifacts, found %d under %s\n' \
    "$EXPECTED_COUNT" "$COUNT" "$DIR" >&2
  exit 1
fi
if ((COUNT == 0)); then
  printf '[compare-replay] ERROR: no replay-fingerprint.txt artifacts under %s\n' "$DIR" >&2
  exit 1
fi

read_field() {
  local file="$1" key="$2"
  local value
  value="$(awk -F= -v key="$key" '$1 == key { print substr($0, length($1) + 2); found = 1 } END { if (!found) exit 1 }' "$file")" || return 1
  printf '%s' "$value"
}

ref_file="${FILES[0]}"
ref_scenario="$(read_field "$ref_file" scenario)" || { printf '[compare-replay] ERROR: missing scenario in %s\n' "$ref_file" >&2; exit 1; }
ref_seed="$(read_field "$ref_file" seed)" || { printf '[compare-replay] ERROR: missing seed in %s\n' "$ref_file" >&2; exit 1; }
ref_ticks="$(read_field "$ref_file" ticks)" || { printf '[compare-replay] ERROR: missing ticks in %s\n' "$ref_file" >&2; exit 1; }
ref_schema="$(read_field "$ref_file" schema_version)" || { printf '[compare-replay] ERROR: missing schema_version in %s\n' "$ref_file" >&2; exit 1; }
ref_fp="$(read_field "$ref_file" fingerprint)" || { printf '[compare-replay] ERROR: missing fingerprint in %s\n' "$ref_file" >&2; exit 1; }
if [[ ! "$ref_fp" =~ ^[0-9a-f]{16}$ ]]; then
  printf '[compare-replay] ERROR: malformed fingerprint in %s: %s\n' "$ref_file" "$ref_fp" >&2
  exit 1
fi
if [[ ! "$ref_schema" =~ ^[0-9]+$ ]]; then
  printf '[compare-replay] ERROR: malformed schema_version in %s: %s\n' "$ref_file" "$ref_schema" >&2
  exit 1
fi

for file in "${FILES[@]:1}"; do
  scenario="$(read_field "$file" scenario)" || { printf '[compare-replay] ERROR: missing scenario in %s\n' "$file" >&2; exit 1; }
  seed="$(read_field "$file" seed)" || { printf '[compare-replay] ERROR: missing seed in %s\n' "$file" >&2; exit 1; }
  ticks="$(read_field "$file" ticks)" || { printf '[compare-replay] ERROR: missing ticks in %s\n' "$file" >&2; exit 1; }
  schema="$(read_field "$file" schema_version)" || { printf '[compare-replay] ERROR: missing schema_version in %s\n' "$file" >&2; exit 1; }
  fp="$(read_field "$file" fingerprint)" || { printf '[compare-replay] ERROR: missing fingerprint in %s\n' "$file" >&2; exit 1; }
  if [[ ! "$fp" =~ ^[0-9a-f]{16}$ ]]; then
    printf '[compare-replay] ERROR: malformed fingerprint in %s: %s\n' "$file" "$fp" >&2
    exit 1
  fi
  if [[ ! "$schema" =~ ^[0-9]+$ ]]; then
    printf '[compare-replay] ERROR: malformed schema_version in %s: %s\n' "$file" "$schema" >&2
    exit 1
  fi
  if [[ "$scenario" != "$ref_scenario" || "$seed" != "$ref_seed" || "$ticks" != "$ref_ticks" || "$schema" != "$ref_schema" ]]; then
    printf '[compare-replay] ERROR: replay input mismatch: reference=%s/%s/%s/schema%s artifact=%s (%s/%s/%s/schema%s)\n' \
      "$ref_scenario" "$ref_seed" "$ref_ticks" "$ref_schema" "$file" "$scenario" "$seed" "$ticks" "$schema" >&2
    exit 1
  fi
  if [[ "$fp" != "$ref_fp" ]]; then
    printf '[compare-replay] ERROR: replay fingerprint mismatch: reference=%s artifact=%s (%s)\n' \
      "$ref_fp" "$fp" "$file" >&2
    exit 1
  fi
done

printf '[compare-replay] replay fingerprints match: %d artifact(s) scenario=%s seed=%s ticks=%s schema=%s fingerprint=%s\n' \
  "$COUNT" "$ref_scenario" "$ref_seed" "$ref_ticks" "$ref_schema" "$ref_fp"
