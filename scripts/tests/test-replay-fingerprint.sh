#!/usr/bin/env bash
# Tests for scripts/compare_replay_fingerprints.sh (no network/CI required).

set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
COMPARE="$ROOT/scripts/compare_replay_fingerprints.sh"

TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/vault730-replay-tests.XXXXXX")"
cleanup() {
  rm -rf -- "$TMPROOT"
  return 0
}
trap cleanup EXIT

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  return 1
}

make_artifact() {
  local path="$1" fingerprint="$2" scenario="${3:-economy-depth-replay-v1}"
  mkdir -p "$(dirname "$path")"
  cat >"$path" <<EOF
scenario=${scenario}
seed=730
ticks=12
schema_version=2
fingerprint=${fingerprint}
target_os=linux
target_arch=x86_64
EOF
}

run_compare() {
  set +e
  OUT="$("$COMPARE" "$@" 2>&1)"
  RC=$?
  set -e
}

# Matching artifacts across three simulated platforms succeed.
case_dir="$TMPROOT/match"
make_artifact "$case_dir/linux/replay-fingerprint.txt" "ff387f43910acfe9"
make_artifact "$case_dir/macos/replay-fingerprint.txt" "ff387f43910acfe9"
make_artifact "$case_dir/windows/replay-fingerprint.txt" "ff387f43910acfe9"
run_compare "$case_dir" 3
[[ "$RC" == 0 ]] || fail "matching artifacts should pass: $OUT"
[[ "$OUT" == *"replay fingerprints match"* ]] || fail "missing match summary: $OUT"
printf 'ok - matching replay fingerprints pass\n'

# A single divergent platform fingerprint must fail loudly.
mismatch_dir="$TMPROOT/mismatch"
make_artifact "$mismatch_dir/linux/replay-fingerprint.txt" "ff387f43910acfe9"
make_artifact "$mismatch_dir/macos/replay-fingerprint.txt" "0000000000000000"
make_artifact "$mismatch_dir/windows/replay-fingerprint.txt" "ff387f43910acfe9"
run_compare "$mismatch_dir" 3
[[ "$RC" != 0 ]] || fail "mismatched fingerprints should fail"
[[ "$OUT" == *"mismatch"* ]] || fail "mismatch should be reported: $OUT"
printf 'ok - divergent replay fingerprint fails\n'

# Scenario/seed mismatch also fails even if fingerprint bytes match.
scenario_dir="$TMPROOT/scenario"
make_artifact "$scenario_dir/linux/replay-fingerprint.txt" "ff387f43910acfe9"
make_artifact "$scenario_dir/macos/replay-fingerprint.txt" "ff387f43910acfe9" "other-scenario"
run_compare "$scenario_dir" 2
[[ "$RC" != 0 ]] || fail "scenario mismatch should fail"
printf 'ok - scenario mismatch fails\n'

# Malformed fingerprint/schema, missing artifacts and wrong expected count fail.
malformed_dir="$TMPROOT/malformed"
make_artifact "$malformed_dir/linux/replay-fingerprint.txt" "not-hex"
run_compare "$malformed_dir" 1
[[ "$RC" != 0 ]] || fail "malformed fingerprint should fail"
malformed_schema_dir="$TMPROOT/malformed-schema"
make_artifact "$malformed_schema_dir/linux/replay-fingerprint.txt" "ff387f43910acfe9"
sed -i 's/^schema_version=2$/schema_version=abc/' "$malformed_schema_dir/linux/replay-fingerprint.txt"
run_compare "$malformed_schema_dir" 1
[[ "$RC" != 0 ]] || fail "malformed schema_version should fail"
run_compare "$TMPROOT/missing" 1
[[ "$RC" != 0 ]] || fail "missing artifacts should fail"
run_compare "$case_dir" 4
[[ "$RC" != 0 ]] || fail "count mismatch should fail"
printf 'ok - malformed/missing/count-mismatch artifacts fail\n'

printf 'replay fingerprint tests passed\n'
