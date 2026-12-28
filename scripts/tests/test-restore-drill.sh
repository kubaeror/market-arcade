#!/usr/bin/env bash
# Tests for scripts/restore-drill.sh using the same stub pg_dump/pg_restore
# approach as test-backup-restore.sh. No database/network is required.

set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
BACKUP_SCRIPT="$ROOT/scripts/backup-db.sh"
RESTORE_SCRIPT="$ROOT/scripts/restore-db.sh"
DRILL_SCRIPT="$ROOT/scripts/restore-drill.sh"

TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/vault730-drill-tests.XXXXXX")"
STUB_BIN="$TMPROOT/bin"
mkdir -p "$STUB_BIN"

cleanup() {
  rm -rf -- "$TMPROOT"
  return 0
}
trap cleanup EXIT

cat >"$STUB_BIN/pg_dump" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
out=""
while (($# > 0)); do
  case "$1" in
    -f) out="${2:-}"; shift 2 ;;
    *) shift ;;
  esac
done
printf 'STUB_DUMP_ARGS:%s\n' "$*" >> "${STUB_LOG:?}"
printf 'PGDMP-FAKE-DUMP\nTABLE DATA public world_state\n' >"$out"
STUB

cat >"$STUB_BIN/pg_restore" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
is_list=0
for arg in "$@"; do
  [[ "$arg" == "--list" ]] && is_list=1
done
if ((is_list)); then
  if [[ -n "${STUB_LIST_SLEEP:-}" ]]; then
    sleep "$STUB_LIST_SLEEP"
  fi
  if [[ "${STUB_PG_RESTORE_LIST_FAIL:-0}" == 1 ]]; then
    printf 'pg_restore: error: corrupt archive postgres://u:secret@db:5432/vault\n' >&2
    exit 1
  fi
  printf 'TABLE DATA public world_state postgres\n'
  exit 0
fi
printf 'RESTORE_ARGS:%s\n' "$*" >> "${STUB_LOG:?}"
if [[ "${STUB_PG_RESTORE_FAIL:-0}" == 1 ]]; then
  printf 'pg_restore: error: connection refused postgres://u:secret@db:5432/vault\n' >&2
  exit 1
fi
if [[ -n "${STUB_RESTORE_MARKER:-}" ]]; then
  printf 'restored\n' >"$STUB_RESTORE_MARKER"
fi
STUB
chmod +x "$STUB_BIN/pg_dump" "$STUB_BIN/pg_restore"

FAKE_SOURCE="postgres://vault:source-secret@db:5432/vault"
FAKE_TARGET="postgres://vault:target-secret@drill:55432/vault"
TESTS_RUN=0
FAILED=0

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  return 1
}

pass() {
  printf 'ok - %s\n' "$1"
}

assert_eq() {
  local expected="$1" actual="$2" message="$3"
  [[ "$expected" == "$actual" ]] || { fail "$message (expected '$expected', got '$actual')"; return 1; }
}

assert_contains() {
  local haystack="$1" needle="$2" message="$3"
  [[ "$haystack" == *"$needle"* ]] || { fail "$message (missing '$needle')"; return 1; }
}

assert_not_contains() {
  local haystack="$1" needle="$2" message="$3"
  [[ "$haystack" != *"$needle"* ]] || { fail "$message (unexpected '$needle')"; return 1; }
}

run_env() {
  local logfile="$1"
  shift
  [[ -e "$logfile" ]] || : >"$logfile"
  set +e
  OUT="$(env PATH="$STUB_BIN:$PATH" STUB_LOG="$logfile" "$@" </dev/null 2>&1)"
  RC=$?
  set -e
  TESTS_RUN=$((TESTS_RUN + 1))
}

make_backup() {
  local out_dir="$1" log="$2"
  run_env "$log" BACKUP_DIR="$out_dir" DATABASE_URL="$FAKE_SOURCE" "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup setup exit code: $OUT"
  local dump
  dump="$(find "$out_dir" -maxdepth 1 -name 'vault730-db-*.dump' -type f | sort | tail -n 1)"
  [[ -n "$dump" ]] || fail "backup setup produced no dump"
  printf '%s' "$dump"
}

test_dry_run_verifies_and_restores_nothing() {
  local dir="$TMPROOT/dry"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/dry-backup.log")"
  local log="$TMPROOT/dry.log"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_TARGET" --dry-run
  assert_eq 0 "$RC" "dry-run exit code: $OUT"
  assert_contains "$OUT" "restore-drill dry-run ok" "dry-run completion"
  assert_not_contains "$OUT" "source-secret" "dry-run does not leak source secret"
  assert_not_contains "$OUT" "target-secret" "dry-run does not leak target secret"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "dry-run must not run pg_restore"
  pass "restore drill dry-run verifies dump and restores nothing"
}

test_success_runs_restore_and_verify_command() {
  local dir="$TMPROOT/success"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/success-backup.log")"
  local marker="$TMPROOT/success-restored.marker"
  local log="$TMPROOT/success.log"
  run_env "$log" STUB_RESTORE_MARKER="$marker" DATABASE_URL="$FAKE_SOURCE" \
    "$DRILL_SCRIPT" --dump "$dump" --target-url "$FAKE_TARGET" --yes \
    --verify-cmd "test -f '$marker'" --json
  assert_eq 0 "$RC" "successful drill exit code: $OUT"
  assert_contains "$OUT" '"status":"ok"' "json success status"
  assert_contains "$OUT" '"restored":true' "json restored flag"
  assert_contains "$OUT" '"verified":true' "json verified flag"
  assert_contains "$(cat "$log")" "RESTORE_ARGS:--clean" "restore command ran"
  assert_not_contains "$OUT" "target-secret" "success output redacts target URL"
  pass "restore drill restores into scratch target, runs verify command and reports JSON"
}

test_tampered_checksum_refused_before_restore() {
  local dir="$TMPROOT/tamper"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/tamper-backup.log")"
  printf 'tampered' >>"$dump"
  local log="$TMPROOT/tamper.log"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_TARGET" --yes
  assert_eq 6 "$RC" "checksum mismatch exit code: $OUT"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "tampered dump must not be restored"
  pass "restore drill refuses tampered backup before pg_restore"
}

test_restore_failure_exits_nonzero() {
  local dir="$TMPROOT/restore-fail"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/restore-fail-backup.log")"
  local log="$TMPROOT/restore-fail.log"
  run_env "$log" STUB_PG_RESTORE_FAIL=1 DATABASE_URL="$FAKE_SOURCE" \
    "$DRILL_SCRIPT" --dump "$dump" --target-url "$FAKE_TARGET" --yes
  assert_eq 9 "$RC" "restore failure exit code: $OUT"
  assert_not_contains "$OUT" "secret" "restore failure output redacts secrets"
  pass "restore drill propagates pg_restore failure as nonzero exit"
}

test_verify_cmd_failure_and_rto_budget_exit_nonzero() {
  local dir="$TMPROOT/verify-fail"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/verify-fail-backup.log")"
  local log="$TMPROOT/verify-fail.log"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_TARGET" --yes --verify-cmd "exit 7"
  assert_eq 10 "$RC" "verify command failure exit code: $OUT"

  local rto_log="$TMPROOT/rto.log"
  run_env "$rto_log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_TARGET" --yes \
    --verify-cmd "sleep 0.05" --rto-budget-ms 0
  assert_eq 11 "$RC" "RTO budget exceeded exit code: $OUT"
  pass "restore drill fails on verification command failure and RTO overrun"
}

test_verification_failure_exit_and_rto_includes_verify() {
  local dir="$TMPROOT/verify-dump-fail"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/verify-dump-fail-backup.log")"
  local log="$TMPROOT/verify-dump-fail.log"
  run_env "$log" STUB_PG_RESTORE_LIST_FAIL=1 DATABASE_URL="$FAKE_SOURCE" \
    "$DRILL_SCRIPT" --dump "$dump" --target-url "$FAKE_TARGET" --yes
  assert_eq 5 "$RC" "archive verification failure exit code: $OUT"
  assert_not_contains "$OUT" "secret" "verify failure redacts secrets"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "verify failure must not restore"

  local slow_log="$TMPROOT/rto-verify-included.log"
  run_env "$slow_log" STUB_LIST_SLEEP=0.05 DATABASE_URL="$FAKE_SOURCE" \
    "$DRILL_SCRIPT" --dump "$dump" --target-url "$FAKE_TARGET" --yes \
    --rto-budget-ms 10
  assert_eq 11 "$RC" "RTO budget must include dump verification time: $OUT"
  pass "restore drill propagates verification failure (5) and counts verify time in RTO"
}

test_json_output_escapes_dump_basename() {
  local dir="$TMPROOT/json-escape"
  local base_dir="$TMPROOT/json-escape-src"
  local dump
  dump="$(make_backup "$base_dir/backups" "$TMPROOT/json-escape-backup.log")"
  mkdir -p "$dir"
  local weird_name='vault730-db-weird"name.dump'
  local weird_dump="$dir/$weird_name"
  cp -- "$dump" "$weird_dump"
  (cd -- "$dir" && sha256sum -- "$weird_name" >"${weird_name}.sha256")
  local log="$TMPROOT/json-escape.log"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$weird_dump" --target-url "$FAKE_TARGET" --dry-run --json
  assert_eq 0 "$RC" "json escape dry-run exit code: $OUT"
  local json_line=""
  while IFS= read -r line; do
    if [[ "$line" == *'"schema":"restore_drill.v1"'* ]]; then
      json_line="$line"
    fi
  done <<<"$OUT"
  assert_contains "$json_line" '"dump":"vault730-db-weird\"name.dump"' "JSON dump basename quote escaped"
  assert_not_contains "$json_line" '"dump":"vault730-db-weird"name.dump"' "raw quote must not break JSON"
  pass "restore drill JSON output escapes dump basename"
}

test_usage_guards_require_yes_and_distinct_target() {
  local dir="$TMPROOT/guards"
  local dump
  dump="$(make_backup "$dir/backups" "$TMPROOT/guards-backup.log")"
  local log="$TMPROOT/guards.log"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_TARGET"
  assert_eq 8 "$RC" "drill without --yes exit code: $OUT"
  run_env "$log" DATABASE_URL="$FAKE_SOURCE" "$DRILL_SCRIPT" \
    --dump "$dump" --target-url "$FAKE_SOURCE" --yes
  assert_eq 2 "$RC" "same source/target exit code: $OUT"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "guards must not restore"
  pass "restore drill requires --yes and refuses the source target"
}

test_dry_run_verifies_and_restores_nothing
test_success_runs_restore_and_verify_command
test_tampered_checksum_refused_before_restore
test_restore_failure_exits_nonzero
test_verify_cmd_failure_and_rto_budget_exit_nonzero
test_verification_failure_exit_and_rto_includes_verify
test_json_output_escapes_dump_basename
test_usage_guards_require_yes_and_distinct_target

printf '%s tests passed\n' "$TESTS_RUN"
