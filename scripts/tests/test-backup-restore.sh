#!/usr/bin/env bash
# Automated tests for scripts/backup-db.sh and scripts/restore-db.sh.
# Uses stub pg_dump/pg_restore binaries and real sha256sum/date/mktemp.
# No database or network access is required.

set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
BACKUP_SCRIPT="$ROOT/scripts/backup-db.sh"
RESTORE_SCRIPT="$ROOT/scripts/restore-db.sh"

TMPROOT="$(mktemp -d "${TMPDIR:-/tmp}/vault730-backup-tests.XXXXXX")"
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
printf 'DUMP_ARGS:%s\n' "$*" >> "${STUB_LOG:?}"
printf 'DUMP_TARGET:host=%s port=%s user=%s db=%s pw=%s\n' \
  "${PGHOST:-}" "${PGPORT:-}" "${PGUSER:-}" "${PGDATABASE:-}" "${PGPASSWORD:+set}" >> "$STUB_LOG"
printf 'DUMP_OPTIONS:sslmode=%s connect_timeout=%s\n' \
  "${PGSSLMODE:-}" "${PGCONNECT_TIMEOUT:-}" >> "$STUB_LOG"
if [[ -n "${PGPASSWORD:-}" ]]; then
  pw_hash="$(printf '%s' "$PGPASSWORD" | sha256sum | awk '{print $1}')"
else
  pw_hash="none"
fi
printf 'DUMP_PGPASSWORD_SHA256:%s\n' "$pw_hash" >> "$STUB_LOG"
out=""
while (($# > 0)); do
  case "$1" in
    -f)
      out="${2:-}"
      shift 2
      ;;
    *)
      shift
      ;;
  esac
done
case "${STUB_PGDUMP_MODE:-ok}" in
  ok)
    if [[ -z "$out" ]]; then
      printf 'stub pg_dump: missing -f\n' >&2
      exit 1
    fi
    printf 'PGDMP-FAKE-DUMP\nTABLE DATA public world_state\n' >"$out"
    ;;
  empty)
    : >"${out:-/dev/null}"
    ;;
  fail)
    if [[ -n "$out" ]]; then
      printf 'PARTIAL-DUMP' >"$out"
    fi
    printf 'pg_dump: error: connection failed: postgres://u:supersecret@db:5432/vault password=supersecret\n' >&2
    exit 1
    ;;
  *)
    printf 'stub pg_dump: unknown mode\n' >&2
    exit 1
    ;;
esac
STUB

cat >"$STUB_BIN/pg_restore" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
is_list=0
for arg in "$@"; do
  if [[ "$arg" == "--list" ]]; then
    is_list=1
  fi
done
log="${STUB_LOG:?}"
if ((is_list)); then
  printf 'LIST_ARGS:%s\n' "$*" >>"$log"
  if [[ "${STUB_PG_RESTORE_LIST_FAIL:-0}" == 1 ]]; then
    printf 'pg_restore: error: input is not a valid archive postgres://u:supersecret@db:5432/vault password=supersecret\n' >&2
    exit 1
  fi
  printf '; Archive created at 2026-12-22 00:00:00 UTC\n'
  printf 'TABLE DATA public world_state postgres\n'
else
  printf 'RESTORE_ARGS:%s\n' "$*" >>"$log"
  printf 'RESTORE_TARGET:host=%s port=%s user=%s db=%s pw=%s\n' \
    "${PGHOST:-}" "${PGPORT:-}" "${PGUSER:-}" "${PGDATABASE:-}" "${PGPASSWORD:+set}" >>"$log"
  if [[ -n "${PGPASSWORD:-}" ]]; then
    pw_hash="$(printf '%s' "$PGPASSWORD" | sha256sum | awk '{print $1}')"
  else
    pw_hash="none"
  fi
  printf 'RESTORE_PGPASSWORD_SHA256:%s\n' "$pw_hash" >>"$log"
  if [[ "${STUB_PG_RESTORE_FAIL:-0}" == 1 ]]; then
    printf 'pg_restore: error: could not execute query postgresql://u:supersecret@db:5432/vault password=supersecret\n' >&2
    exit 1
  fi
fi
STUB
chmod +x "$STUB_BIN/pg_dump" "$STUB_BIN/pg_restore"

# Minimal stand-in for `age` used to exercise the documented encrypted offsite
# hook/decrypt drill without requiring age, real keys, or network access.
cat >"$STUB_BIN/age" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
mode="encrypt"
recipient=""
identity=""
out=""
input=""
while (($# > 0)); do
  case "$1" in
    -r)
      (($# >= 2)) || { printf 'stub age: -r needs a value\n' >&2; exit 1; }
      recipient="$2"
      shift 2
      ;;
    -d)
      mode="decrypt"
      shift
      ;;
    -i)
      (($# >= 2)) || { printf 'stub age: -i needs a value\n' >&2; exit 1; }
      identity="$2"
      shift 2
      ;;
    -o)
      (($# >= 2)) || { printf 'stub age: -o needs a value\n' >&2; exit 1; }
      out="$2"
      shift 2
      ;;
    -*)
      printf 'stub age: unsupported option %s\n' "$1" >&2
      exit 1
      ;;
    *)
      [[ -z "$input" ]] || { printf 'stub age: multiple inputs\n' >&2; exit 1; }
      input="$1"
      shift
      ;;
  esac
done
[[ -n "$input" && -n "$out" ]] || { printf 'stub age: input and -o required\n' >&2; exit 1; }
if [[ -n "${STUB_AGE_FAIL_ON:-}" ]]; then
  case "$(basename "$input")" in
    $STUB_AGE_FAIL_ON)
      printf 'stub age: forced failure\n' >&2
      exit 1
      ;;
  esac
fi
umask 077
case "$mode" in
  encrypt)
    [[ -n "$recipient" ]] || { printf 'stub age: recipient required\n' >&2; exit 1; }
    {
      printf 'age-stub-v1\n'
      base64 <"$input"
    } >"$out"
    ;;
  decrypt)
    [[ -n "$identity" && -r "$identity" && -s "$identity" ]] || {
      printf 'stub age: identity file required\n' >&2
      exit 1
    }
    head -n 1 -- "$input" | grep -qx 'age-stub-v1' || {
      printf 'stub age: invalid ciphertext\n' >&2
      exit 1
    }
    tail -n +2 -- "$input" | base64 -d >"$out"
    ;;
  *)
    printf 'stub age: unknown mode\n' >&2
    exit 1
    ;;
esac
STUB
chmod +x "$STUB_BIN/age"

FAKE_URL="postgres://vault:supersecret@db:5432/vault"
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
  if [[ "$expected" != "$actual" ]]; then
    fail "$message (expected '$expected', got '$actual')"
    return 1
  fi
  return 0
}

assert_contains() {
  local haystack="$1" needle="$2" message="$3"
  if [[ "$haystack" != *"$needle"* ]]; then
    fail "$message (missing '$needle')"
    return 1
  fi
  return 0
}

assert_not_contains() {
  local haystack="$1" needle="$2" message="$3"
  if [[ "$haystack" == *"$needle"* ]]; then
    fail "$message (unexpected '$needle')"
    return 1
  fi
  return 0
}

assert_file() {
  local path="$1" message="$2"
  if [[ ! -f "$path" ]]; then
    fail "$message (missing $path)"
    return 1
  fi
  return 0
}

assert_no_file() {
  local path="$1" message="$2"
  if [[ -e "$path" ]]; then
    fail "$message (unexpected $path)"
    return 1
  fi
  return 0
}

assert_no_secrets() {
  local text="$1" message="$2"
  assert_not_contains "$text" "supersecret" "$message: password leaked" || return 1
  assert_not_contains "$text" "postgres://" "$message: URL leaked" || return 1
  assert_not_contains "$text" "postgresql://" "$message: URL leaked" || return 1
  return 0
}

# run_env LOGFILE ENV-ASSIGNMENTS... COMMAND ARGS...
# Sets global OUT and RC; stdin is /dev/null so prompts are non-interactive.
run_env() {
  local logfile="$1"
  shift
  set +e
  OUT="$(env PATH="$STUB_BIN:$PATH" STUB_LOG="$logfile" "$@" </dev/null 2>&1)"
  RC=$?
  set -e
}

only_dump() {
  local dir="$1"
  local matches=()
  shopt -s nullglob
  matches=("$dir"/vault730-db-*.dump)
  shopt -u nullglob
  if ((${#matches[@]} != 1)); then
    printf 'expected exactly one dump in %s, found %d\n' "$dir" "${#matches[@]}" >&2
    return 1
  fi
  printf '%s\n' "${matches[0]}"
}

create_dump() {
  local dir="$1" log="$2"
  env PATH="$STUB_BIN:$PATH" STUB_LOG="$log" BACKUP_DIR="$dir" DATABASE_URL="$FAKE_URL" \
    "$BACKUP_SCRIPT" >/dev/null 2>&1
  only_dump "$dir"
}

test_backup_success_checksum_verify() {
  local case_dir="$TMPROOT/backup-ok"
  local log="$TMPROOT/backup-ok.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup success exit code"
  assert_contains "$OUT" "backup ok" "backup success message"
  assert_no_secrets "$OUT" "backup success output"
  local dump
  dump="$(only_dump "$case_dir")"
  local base
  base="$(basename "$dump")"
  [[ "$base" =~ ^vault730-db-[0-9]{8}T[0-9]{6}Z\.dump$ ]] || fail "dump filename format: $base"
  assert_file "$dump" "dump exists"
  assert_file "${dump}.sha256" "checksum exists"
  grep -q '^PGDMP-FAKE-DUMP$' "$dump" || fail "dump payload written"
  (cd "$case_dir" && sha256sum -c --status "${base}.sha256") || fail "checksum verifies"
  assert_eq "600" "$(stat -c '%a' "$dump")" "dump permissions are 0600"
  assert_eq "600" "$(stat -c '%a' "${dump}.sha256")" "checksum permissions are 0600"
  assert_eq "700" "$(stat -c '%a' "$case_dir")" "backup dir created with 0700"
  assert_contains "$(cat "$log")" "DUMP_ARGS:-Fc --no-password -f" "pg_dump custom format flags"
  assert_contains "$(cat "$log")" "DUMP_TARGET:host=db port=5432 user=vault db=vault pw=set" \
    "URL parsed into PG* target env"
  assert_contains "$(cat "$log")" "LIST_ARGS:--list" "pg_restore --list verification ran"
  assert_no_secrets "$(cat "$log")" "stub log"
  pass "backup success + checksum + pg_restore --list verify"
}

test_backup_dry_run() {
  local case_dir="$TMPROOT/backup-dry"
  local log="$TMPROOT/backup-dry.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" "$BACKUP_SCRIPT" --dry-run
  assert_eq 0 "$RC" "backup dry-run exit code"
  assert_contains "$OUT" "dry run" "backup dry-run message"
  assert_contains "$OUT" "vault730-db-" "backup dry-run planned filename"
  assert_no_secrets "$OUT" "backup dry-run output"
  assert_no_file "$case_dir" "backup dry-run creates nothing"
  pass "backup dry-run"
}

test_backup_dry_run_hook_marker() {
  local case_dir="$TMPROOT/backup-dry-hook"
  local log="$TMPROOT/backup-dry-hook.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" \
    BACKUP_OFFSITE_CMD='echo offsite-secret-value' "$BACKUP_SCRIPT" --dry-run
  assert_eq 0 "$RC" "backup dry-run with hook exit code"
  assert_contains "$OUT" "offsite hook: configured" "dry-run reports offsite hook configured"
  assert_not_contains "$OUT" "offsite-secret-value" "dry-run does not print hook command"
  assert_no_file "$case_dir" "dry-run with hook creates nothing"
  pass "backup dry-run redacts offsite hook"
}

test_backup_missing_target() {
  local case_dir="$TMPROOT/backup-no-target"
  local log="$TMPROOT/backup-no-target.log"
  run_env "$log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT -u PGUSER \
    -u PGPASSWORD -u PGPASSFILE BACKUP_DIR="$case_dir" "$BACKUP_SCRIPT"
  assert_eq 2 "$RC" "backup without target exit code"
  assert_contains "$OUT" "no database target configured" "backup without target message"
  assert_no_file "$case_dir" "backup without target creates nothing"
  pass "backup refuses missing target"
}

test_backup_pg_env_vars() {
  local case_dir="$TMPROOT/backup-pgenv"
  local log="$TMPROOT/backup-pgenv.log"
  run_env "$log" env -u DATABASE_URL BACKUP_DIR="$case_dir" PGHOST=db.local PGPORT=5432 \
    PGUSER=vault PGDATABASE=vault PGPASSWORD=supersecret "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup via PG* env exit code"
  assert_contains "$OUT" "host=db.local" "backup PG target description"
  assert_contains "$OUT" "database=vault" "backup PG database description"
  assert_no_secrets "$OUT" "backup PG env output"
  assert_contains "$(cat "$log")" "DUMP_TARGET:host=db.local port=5432 user=vault db=vault pw=set" \
    "PG env used directly"
  pass "backup reads PG* env vars without printing password"
}

test_backup_url_parsing_encoded() {
  local case_dir="$TMPROOT/backup-url-encoded"
  local log="$TMPROOT/backup-url-encoded.log"
  local encoded_url="postgres://vault:p%40ss%3Aword@db.local:5433/vault?sslmode=require&connect_timeout=4"
  local expected_hash
  expected_hash="$(printf '%s' 'p@ss:word' | sha256sum | awk '{print $1}')"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$encoded_url" "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "encoded URL backup exit code"
  assert_no_secrets "$OUT" "encoded URL backup output"
  local logged
  logged="$(cat "$log")"
  assert_contains "$logged" "DUMP_TARGET:host=db.local port=5433 user=vault db=vault pw=set" \
    "URL host/port/user/db parsed"
  assert_contains "$logged" "DUMP_OPTIONS:sslmode=require connect_timeout=4" \
    "URL query params mapped to PG env"
  assert_contains "$logged" "DUMP_PGPASSWORD_SHA256:${expected_hash}" \
    "URL password percent-decoded"
  assert_not_contains "$logged" "p%40ss" "raw URL not passed to pg_dump"
  pass "backup parses percent-encoded URL and query params into PG* env"
}

test_backup_invalid_url_rejected() {
  local case_dir="$TMPROOT/backup-invalid-url"
  local log="$TMPROOT/backup-invalid-url.log"
  run_env "$log" BACKUP_DIR="$case_dir" \
    DATABASE_URL="postgres://user:supersecret@:5432/vault" "$BACKUP_SCRIPT"
  assert_eq 2 "$RC" "invalid URL exit code"
  assert_contains "$OUT" "not a valid PostgreSQL URI" "invalid URL message"
  assert_no_secrets "$OUT" "invalid URL output"
  assert_no_file "$case_dir" "invalid URL creates nothing"
  pass "backup rejects malformed DATABASE_URL without leaking it"
}

test_backup_failure_cleanup_and_redaction() {
  local case_dir="$TMPROOT/backup-fail"
  local log="$TMPROOT/backup-fail.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" STUB_PGDUMP_MODE=fail "$BACKUP_SCRIPT"
  assert_eq 4 "$RC" "pg_dump failure exit code"
  assert_no_secrets "$OUT" "pg_dump failure output"
  assert_contains "$OUT" "<redacted-url>" "pg_dump failure URL redacted"
  if [[ -d "$case_dir" ]]; then
    assert_eq "0" "$(find "$case_dir" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')" \
      "no partial or temp files left after pg_dump failure"
  fi
  pass "backup failure cleanup + secret redaction"
}

test_backup_empty_dump_cleanup() {
  local case_dir="$TMPROOT/backup-empty"
  local log="$TMPROOT/backup-empty.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" STUB_PGDUMP_MODE=empty "$BACKUP_SCRIPT"
  assert_eq 4 "$RC" "empty dump exit code"
  assert_eq "0" "$(find "$case_dir" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')" \
    "no files left after empty dump"
  pass "backup rejects empty dump and cleans up"
}

test_backup_verify_failure_cleanup() {
  local case_dir="$TMPROOT/backup-verify-fail"
  local log="$TMPROOT/backup-verify-fail.log"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" \
    STUB_PG_RESTORE_LIST_FAIL=1 "$BACKUP_SCRIPT"
  assert_eq 5 "$RC" "pg_restore --list failure exit code"
  assert_no_secrets "$OUT" "verification failure output"
  assert_contains "$OUT" "<redacted-url>" "verification failure URL redacted"
  assert_eq "0" "$(find "$case_dir" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')" \
    "no files left after verification failure"
  pass "backup verification failure cleanup + redaction"
}

test_backup_retention_days() {
  local case_dir="$TMPROOT/backup-retention-days"
  local log="$TMPROOT/backup-retention-days.log"
  local parent="$TMPROOT"
  mkdir -p "$case_dir/nested"
  local old_stamp recent_stamp
  old_stamp="$(date -u -d '10 days ago' +%Y%m%dT%H%M%SZ)"
  recent_stamp="$(date -u -d '2 days ago' +%Y%m%dT%H%M%SZ)"
  local old="$case_dir/vault730-db-${old_stamp}.dump"
  local recent="$case_dir/vault730-db-${recent_stamp}.dump"
  printf 'old' >"$old"
  printf 'old-sha' >"${old}.sha256"
  printf 'recent' >"$recent"
  printf 'recent-sha' >"${recent}.sha256"
  local invalid_prefix="$case_dir/vault730-db-manual.dump"
  local unrelated="$case_dir/other-db.dump"
  local odd_suffix="$case_dir/vault730-db-${old_stamp}.dump.bak"
  local nested="$case_dir/nested/vault730-db-${old_stamp}.dump"
  local outside="$parent/vault730-db-${old_stamp}.dump"
  printf 'keep' >"$invalid_prefix"
  printf 'keep' >"$unrelated"
  printf 'keep' >"$odd_suffix"
  printf 'keep' >"$nested"
  printf 'keep' >"$outside"
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" BACKUP_RETENTION_DAYS=7 "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup with day retention exit code"
  assert_no_file "$old" "old matching dump pruned"
  assert_no_file "${old}.sha256" "old matching checksum pruned"
  assert_file "$recent" "recent matching dump kept"
  assert_file "${recent}.sha256" "recent matching checksum kept"
  assert_file "$invalid_prefix" "non-timestamp matching-prefix file untouched"
  assert_file "$unrelated" "unrelated file untouched"
  assert_file "$odd_suffix" "odd-suffix file untouched"
  assert_file "$nested" "nested matching file untouched"
  assert_file "$outside" "file outside BACKUP_DIR untouched"
  local total
  total="$(find "$case_dir" -maxdepth 1 -type f -name 'vault730-db-*.dump' -printf '%f\n' \
    | grep -Ec '^vault730-db-[0-9]{8}T[0-9]{6}Z\.dump$')"
  assert_eq "2" "$total" "retention keeps recent dummy + new backup only"
  pass "backup retention days prunes only own files inside BACKUP_DIR"
}

test_backup_retention_count_and_validation() {
  local case_dir="$TMPROOT/backup-retention-count"
  local log="$TMPROOT/backup-retention-count.log"
  mkdir -p "$case_dir"
  local stamp day2 day3 day4
  day2="$(date -u -d '2 days ago' +%Y%m%dT%H%M%SZ)"
  day3="$(date -u -d '3 days ago' +%Y%m%dT%H%M%SZ)"
  day4="$(date -u -d '4 days ago' +%Y%m%dT%H%M%SZ)"
  for stamp in "$day2" "$day3" "$day4"; do
    printf 'dummy' >"$case_dir/vault730-db-${stamp}.dump"
    printf 'dummy-sha' >"$case_dir/vault730-db-${stamp}.dump.sha256"
  done
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" BACKUP_RETENTION_COUNT=2 "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup with count retention exit code"
  assert_no_file "$case_dir/vault730-db-${day4}.dump" "oldest dummy pruned"
  assert_no_file "$case_dir/vault730-db-${day3}.dump" "second oldest dummy pruned"
  assert_file "$case_dir/vault730-db-${day2}.dump" "newest dummy kept"
  assert_file "$case_dir/vault730-db-${day2}.dump.sha256" "newest dummy checksum kept"
  local total
  total="$(find "$case_dir" -maxdepth 1 -type f -name 'vault730-db-*.dump' | wc -l | tr -d ' ')"
  assert_eq "2" "$total" "count retention keeps newest 2 including new backup"

  run_env "$TMPROOT/invalid-retention.log" BACKUP_DIR="$TMPROOT/backup-invalid" \
    DATABASE_URL="$FAKE_URL" BACKUP_RETENTION_COUNT=0 "$BACKUP_SCRIPT"
  assert_eq 2 "$RC" "invalid retention count rejected"
  pass "backup count retention + validation"
}

test_backup_retention_skips_symlinks() {
  local case_dir="$TMPROOT/backup-retention-symlinks"
  local log="$TMPROOT/backup-retention-symlinks.log"
  mkdir -p "$case_dir"
  local stamp_old stamp_mixed stamp_dangling stamp_prune
  stamp_old="$(date -u -d '10 days ago' +%Y%m%dT%H%M%SZ)"
  stamp_mixed="$(date -u -d '9 days ago' +%Y%m%dT%H%M%SZ)"
  stamp_dangling="$(date -u -d '8 days ago' +%Y%m%dT%H%M%SZ)"
  stamp_prune="$(date -u -d '15 days ago' +%Y%m%dT%H%M%SZ)"
  local target="$case_dir/nonmatching-target"
  local target_sha="$case_dir/nonmatching-target-sha"
  printf 'target' >"$target"
  printf 'target-sha' >"$target_sha"

  # Matching old dump name that is a symlink (plus paired symlink checksum).
  local symlink_dump="$case_dir/vault730-db-${stamp_old}.dump"
  ln -s "$target" "$symlink_dump"
  ln -s "$target_sha" "${symlink_dump}.sha256"

  # Regular old dump paired with a symlink checksum: skip the whole pair.
  local mixed_dump="$case_dir/vault730-db-${stamp_mixed}.dump"
  printf 'old-dump' >"$mixed_dump"
  ln -s "$target_sha" "${mixed_dump}.sha256"

  # Dangling symlink with matching dump name.
  local dangling_dump="$case_dir/vault730-db-${stamp_dangling}.dump"
  ln -s "$case_dir/does-not-exist" "$dangling_dump"

  # A normal old regular pair must still be pruned.
  local prune_dump="$case_dir/vault730-db-${stamp_prune}.dump"
  printf 'prune-me' >"$prune_dump"
  printf 'prune-me-sha' >"${prune_dump}.sha256"

  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" \
    BACKUP_RETENTION_DAYS=7 "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup with symlink retention exit code"
  assert_contains "$OUT" "backup ok" "backup with symlink retention succeeded"
  assert_no_file "$prune_dump" "old regular matching dump pruned"
  assert_no_file "${prune_dump}.sha256" "old regular matching checksum pruned"
  [[ -L "$symlink_dump" ]] || fail "matching symlink dump preserved"
  [[ -L "${symlink_dump}.sha256" ]] || fail "matching symlink checksum preserved"
  assert_file "$target" "symlink dump target preserved"
  assert_file "$target_sha" "symlink checksum target preserved"
  assert_file "$mixed_dump" "old regular dump with symlink checksum skipped"
  [[ -L "${mixed_dump}.sha256" ]] || fail "paired symlink checksum preserved"
  [[ -L "$dangling_dump" ]] || fail "dangling matching symlink preserved"

  # Count retention must also ignore symlinks and prune only regular dumps.
  local count_dir="$TMPROOT/backup-retention-symlinks-count"
  mkdir -p "$count_dir"
  local count_regular="$count_dir/vault730-db-${stamp_old}.dump"
  printf 'old-regular' >"$count_regular"
  printf 'old-regular-sha' >"${count_regular}.sha256"
  local count_symlink="$count_dir/vault730-db-${stamp_mixed}.dump"
  ln -s "$target" "$count_symlink"

  run_env "$TMPROOT/backup-retention-symlinks-count.log" BACKUP_DIR="$count_dir" \
    DATABASE_URL="$FAKE_URL" BACKUP_RETENTION_COUNT=1 "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup with symlink count retention exit code"
  assert_no_file "$count_regular" "count retention prunes old regular dump"
  assert_no_file "${count_regular}.sha256" "count retention prunes old regular checksum"
  [[ -L "$count_symlink" ]] || fail "count retention preserves matching symlink"
  assert_file "$target" "count retention preserves symlink target"
  pass "retention skips symlink/non-regular entries and preserves targets"
}

test_backup_offsite_hook() {
  local case_dir="$TMPROOT/backup-offsite"
  local log="$TMPROOT/backup-offsite.log"
  local hook_log="$TMPROOT/backup-offsite-hook.log"
  # Single quotes are intentional: the hook expands variables in its own sh -c.
  # shellcheck disable=SC2016
  run_env "$log" BACKUP_DIR="$case_dir" DATABASE_URL="$FAKE_URL" STUB_OFFSITE_LOG="$hook_log" \
    BACKUP_OFFSITE_CMD='printf "%s\n%s\n" "$BACKUP_FILE" "$BACKUP_SHA256_FILE" >> "$STUB_OFFSITE_LOG"
      test "$1" = "$BACKUP_FILE"
      test "$2" = "$BACKUP_SHA256_FILE"
      test -s "$1"
      test -s "$2"' "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "backup offsite hook exit code"
  local dump
  dump="$(only_dump "$case_dir")"
  assert_file "$hook_log" "offsite hook ran"
  local line1 line2
  line1="$(sed -n '1p' "$hook_log")"
  line2="$(sed -n '2p' "$hook_log")"
  assert_eq "$dump" "$line1" "offsite hook arg/env dump path"
  assert_eq "${dump}.sha256" "$line2" "offsite hook arg/env checksum path"

  local fail_dir="$TMPROOT/backup-offsite-fail"
  local fail_log="$TMPROOT/backup-offsite-fail.log"
  run_env "$fail_log" BACKUP_DIR="$fail_dir" DATABASE_URL="$FAKE_URL" \
    BACKUP_OFFSITE_CMD='echo hook-supersecret-value; exit 3' "$BACKUP_SCRIPT"
  assert_eq 7 "$RC" "offsite hook failure exit code"
  assert_not_contains "$OUT" "hook-supersecret-value" "offsite hook output not printed"
  assert_no_secrets "$OUT" "offsite hook failure output"
  assert_file "$(only_dump "$fail_dir")" "local backup kept after offsite failure"
  pass "backup offsite hook args + failure keeps local backup"
}

# Run a backup that copies its verified dump+checksum pair to a separate
# directory standing in for an offsite remote (no network required).
run_fake_offsite_backup() {
  local local_dir="$1"
  local offsite_dir="$2"
  local log="$3"
  mkdir -p "$offsite_dir"
  # Single quotes are intentional: the hook expands variables in its own sh -c.
  # shellcheck disable=SC2016
  run_env "$log" BACKUP_DIR="$local_dir" DATABASE_URL="$FAKE_URL" \
    OFFSITE_DIR="$offsite_dir" \
    BACKUP_OFFSITE_CMD='set -eu
      cp -- "$1" "$2" "$OFFSITE_DIR"/' "$BACKUP_SCRIPT"
}

test_offsite_roundtrip_restore_drill() {
  local local_dir="$TMPROOT/offsite-rt-local"
  local offsite_dir="$TMPROOT/offsite-rt-remote"
  local drill_dir="$TMPROOT/offsite-rt-drill"
  local log="$TMPROOT/offsite-rt-backup.log"
  run_fake_offsite_backup "$local_dir" "$offsite_dir" "$log"
  assert_eq 0 "$RC" "offsite backup exit code"
  assert_no_secrets "$OUT" "offsite backup output"
  local local_dump base
  local_dump="$(only_dump "$local_dir")"
  base="$(basename "$local_dump")"
  assert_file "$offsite_dir/$base" "offsite dump copied"
  assert_file "$offsite_dir/${base}.sha256" "offsite checksum copied"
  cmp -s "$local_dump" "$offsite_dir/$base" || fail "offsite dump matches local"
  cmp -s "${local_dump}.sha256" "$offsite_dir/${base}.sha256" || fail "offsite checksum matches local"

  # Simulate complete loss of the local backup volume.
  rm -f -- "$local_dump" "${local_dump}.sha256"
  assert_no_file "$local_dump" "local dump removed to simulate loss"
  assert_no_file "${local_dump}.sha256" "local checksum removed to simulate loss"

  # Fetch the pair from offsite into a clean drill directory.
  mkdir -p "$drill_dir"
  cp -- "$offsite_dir/$base" "$offsite_dir/${base}.sha256" "$drill_dir"/
  local fetched="$drill_dir/$base"

  local verify_log="$TMPROOT/offsite-rt-verify.log"
  run_env "$verify_log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT \
    -u PGUSER -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$fetched"
  assert_eq 0 "$RC" "offsite verify-only exit code"
  assert_contains "$OUT" "checksum ok" "offsite verify-only checks checksum"
  assert_contains "$OUT" "TABLE DATA public world_state" "offsite verify-only lists TOC"
  assert_no_secrets "$OUT" "offsite verify-only output"

  local dry_log="$TMPROOT/offsite-rt-dry.log"
  run_env "$dry_log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --dry-run "$fetched"
  assert_eq 0 "$RC" "offsite dry-run exit code"
  assert_contains "$OUT" "dry run" "offsite dry-run message"
  assert_no_secrets "$OUT" "offsite dry-run output"
  assert_not_contains "$(cat "$dry_log")" "RESTORE_ARGS" "offsite dry-run does not restore"

  local restore_log="$TMPROOT/offsite-rt-restore.log"
  run_env "$restore_log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --yes "$fetched"
  assert_eq 0 "$RC" "offsite restore exit code"
  assert_contains "$OUT" "restore complete" "offsite restore completion"
  assert_no_secrets "$OUT" "offsite restore output"
  assert_contains "$(cat "$restore_log")" \
    "RESTORE_ARGS:--clean --if-exists --no-owner --exit-on-error --no-password" \
    "offsite restore uses safe flags"
  assert_contains "$(cat "$restore_log")" \
    "RESTORE_TARGET:host=db port=5432 user=vault db=vault pw=set" \
    "offsite restore parses target URL into PG* env"
  assert_no_secrets "$(cat "$restore_log")" "offsite restore stub log"
  pass "offsite roundtrip: backup -> offsite copy -> local loss -> fetch -> verify -> restore"
}

test_offsite_corrupted_copy_refused() {
  local local_dir="$TMPROOT/offsite-corrupt-local"
  local offsite_dir="$TMPROOT/offsite-corrupt-remote"
  local drill_dir="$TMPROOT/offsite-corrupt-drill"
  local log="$TMPROOT/offsite-corrupt-backup.log"
  run_fake_offsite_backup "$local_dir" "$offsite_dir" "$log"
  assert_eq 0 "$RC" "offsite corrupt-case backup exit code"
  local local_dump base
  local_dump="$(only_dump "$local_dir")"
  base="$(basename "$local_dump")"

  mkdir -p "$drill_dir"
  cp -- "$offsite_dir/$base" "$offsite_dir/${base}.sha256" "$drill_dir"/
  printf 'tampered-offsite-byte' >>"$drill_dir/$base"

  local verify_log="$TMPROOT/offsite-corrupt-verify.log"
  run_env "$verify_log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT \
    -u PGUSER -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$drill_dir/$base"
  assert_eq 6 "$RC" "offsite corrupted dump verify-only exit code"
  assert_contains "$OUT" "checksum verification failed" "offsite corrupted dump message"
  assert_no_secrets "$OUT" "offsite corrupted dump output"
  if [[ -f "$verify_log" ]]; then
    assert_not_contains "$(cat "$verify_log")" "LIST_ARGS" "corrupted offsite copy not listed"
  fi

  local restore_log="$TMPROOT/offsite-corrupt-restore.log"
  run_env "$restore_log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --yes "$drill_dir/$base"
  assert_eq 6 "$RC" "offsite corrupted dump restore exit code"
  assert_no_secrets "$OUT" "offsite corrupted restore output"
  if [[ -f "$restore_log" ]]; then
    assert_not_contains "$(cat "$restore_log")" "RESTORE_ARGS" "corrupted offsite copy not restored"
  fi

  # Fresh copies: corrupt only the checksum fetched from offsite.
  cp -- "$offsite_dir/$base" "$offsite_dir/${base}.sha256" "$drill_dir"/
  local zeros
  zeros="$(printf '%064d' 0)"
  printf '%s  %s\n' "$zeros" "$base" >"$drill_dir/${base}.sha256"
  local sha_log="$TMPROOT/offsite-corrupt-sha.log"
  run_env "$sha_log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT \
    -u PGUSER -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$drill_dir/$base"
  assert_eq 6 "$RC" "offsite corrupted checksum exit code"
  assert_contains "$OUT" "checksum verification failed" "offsite corrupted checksum message"
  if [[ -f "$sha_log" ]]; then
    assert_not_contains "$(cat "$sha_log")" "LIST_ARGS" "corrupted checksum copy not listed"
  fi
  pass "offsite corrupted dump or checksum refused before pg_restore"
}

test_offsite_encrypted_pipeline_roundtrip() {
  local local_dir="$TMPROOT/offsite-enc-local"
  local offsite_dir="$TMPROOT/offsite-enc-remote"
  local drill_dir="$TMPROOT/offsite-enc-drill"
  local log="$TMPROOT/offsite-enc-backup.log"
  local key_file="$TMPROOT/offsite-age-identity.txt"
  printf 'AGE-SECRET-KEY-TEST-ONLY-NOT-REAL\n' >"$key_file"
  chmod 600 "$key_file"
  local recipient="age1testonlyrecipientnotarealkey"
  mkdir -p "$offsite_dir"

  # Mirrors the documented encrypted hook: encrypt both artifacts into a
  # private temp dir, copy ciphertext offsite, clean up temp files on exit.
  # Single quotes are intentional: the hook expands variables in its own sh -c.
  # shellcheck disable=SC2016
  run_env "$log" BACKUP_DIR="$local_dir" DATABASE_URL="$FAKE_URL" \
    OFFSITE_DIR="$offsite_dir" AGE_RECIPIENT="$recipient" TMPDIR="$TMPROOT" \
    BACKUP_OFFSITE_CMD='
      set -eu
      tmp="$(mktemp -d "${TMPDIR:-/tmp}/vault730-offsite-enc.XXXXXX")"
      cleanup() {
        rm -f -- "$tmp"/*.age 2>/dev/null || true
        rmdir -- "$tmp" 2>/dev/null || true
      }
      trap cleanup EXIT
      age -r "$AGE_RECIPIENT" -o "$tmp/$(basename "$1").age" "$1"
      age -r "$AGE_RECIPIENT" -o "$tmp/$(basename "$2").age" "$2"
      cp -- "$tmp"/*.age "$OFFSITE_DIR"/
    ' "$BACKUP_SCRIPT"
  assert_eq 0 "$RC" "encrypted offsite backup exit code"
  assert_no_secrets "$OUT" "encrypted offsite backup output"
  assert_not_contains "$OUT" "AGE-SECRET-KEY-TEST-ONLY-NOT-REAL" "age identity not printed"
  assert_not_contains "$OUT" "$recipient" "age recipient not printed"

  local local_dump base
  local_dump="$(only_dump "$local_dir")"
  base="$(basename "$local_dump")"
  assert_file "$offsite_dir/${base}.age" "encrypted offsite dump stored"
  assert_file "$offsite_dir/${base}.sha256.age" "encrypted offsite checksum stored"
  assert_no_file "$offsite_dir/$base" "plaintext dump not stored offsite"
  assert_no_file "$offsite_dir/${base}.sha256" "plaintext checksum not stored offsite"
  assert_eq "0" "$(find "$TMPROOT" -maxdepth 1 -name 'vault730-offsite-enc.*' | wc -l | tr -d ' ')" \
    "encrypted hook temp dir/files cleaned up"
  assert_contains "$(head -n 1 "$offsite_dir/${base}.age")" "age-stub-v1" \
    "offsite artifact is wrapped ciphertext"

  # Simulate loss of local backups, fetch ciphertext, decrypt into drill dir.
  rm -f -- "$local_dump" "${local_dump}.sha256"
  mkdir -p "$drill_dir"
  cp -- "$offsite_dir/${base}.age" "$offsite_dir/${base}.sha256.age" "$drill_dir"/
  PATH="$STUB_BIN:$PATH" age -d -i "$key_file" -o "$drill_dir/$base" \
    "$drill_dir/${base}.age" || fail "decrypt offsite dump"
  PATH="$STUB_BIN:$PATH" age -d -i "$key_file" -o "$drill_dir/${base}.sha256" \
    "$drill_dir/${base}.sha256.age" || fail "decrypt offsite checksum"
  local fetched="$drill_dir/$base"
  grep -q '^PGDMP-FAKE-DUMP$' "$fetched" || fail "decrypted dump matches original payload"
  (cd "$drill_dir" && sha256sum -c --status "${base}.sha256") || fail "decrypted checksum verifies"

  local verify_log="$TMPROOT/offsite-enc-verify.log"
  run_env "$verify_log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT \
    -u PGUSER -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$fetched"
  assert_eq 0 "$RC" "encrypted offsite verify-only exit code"
  assert_contains "$OUT" "checksum ok" "encrypted offsite verify-only checks checksum"
  assert_contains "$OUT" "TABLE DATA public world_state" "encrypted offsite verify-only lists TOC"
  assert_no_secrets "$OUT" "encrypted offsite verify-only output"

  local restore_log="$TMPROOT/offsite-enc-restore.log"
  run_env "$restore_log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --yes "$fetched"
  assert_eq 0 "$RC" "encrypted offsite restore exit code"
  assert_contains "$OUT" "restore complete" "encrypted offsite restore completion"
  assert_no_secrets "$OUT" "encrypted offsite restore output"
  assert_contains "$(cat "$restore_log")" \
    "RESTORE_ARGS:--clean --if-exists --no-owner --exit-on-error --no-password" \
    "encrypted offsite restore uses safe flags"

  # Failure path: second encryption fails after the first temp ciphertext was
  # written; the hook cleanup trap must still remove the temp dir/files, backup
  # must exit 7, and the verified local backup must remain.
  local fail_local="$TMPROOT/offsite-enc-fail-local"
  local fail_offsite="$TMPROOT/offsite-enc-fail-remote"
  local fail_log="$TMPROOT/offsite-enc-fail.log"
  mkdir -p "$fail_offsite"
  # Single quotes are intentional: the hook expands variables in its own sh -c.
  # shellcheck disable=SC2016
  run_env "$fail_log" BACKUP_DIR="$fail_local" DATABASE_URL="$FAKE_URL" \
    OFFSITE_DIR="$fail_offsite" AGE_RECIPIENT="$recipient" TMPDIR="$TMPROOT" \
    STUB_AGE_FAIL_ON='*.sha256' \
    BACKUP_OFFSITE_CMD='
      set -eu
      tmp="$(mktemp -d "${TMPDIR:-/tmp}/vault730-offsite-enc.XXXXXX")"
      cleanup() {
        rm -f -- "$tmp"/*.age 2>/dev/null || true
        rmdir -- "$tmp" 2>/dev/null || true
      }
      trap cleanup EXIT
      age -r "$AGE_RECIPIENT" -o "$tmp/$(basename "$1").age" "$1"
      age -r "$AGE_RECIPIENT" -o "$tmp/$(basename "$2").age" "$2"
      cp -- "$tmp"/*.age "$OFFSITE_DIR"/
    ' "$BACKUP_SCRIPT"
  assert_eq 7 "$RC" "encrypted hook failure exit code"
  assert_no_secrets "$OUT" "encrypted hook failure output"
  assert_not_contains "$OUT" "AGE-SECRET-KEY-TEST-ONLY-NOT-REAL" \
    "age identity not printed on failure"
  local fail_dump
  fail_dump="$(only_dump "$fail_local")"
  assert_file "$fail_dump" "local dump kept after encrypted hook failure"
  assert_file "${fail_dump}.sha256" "local checksum kept after encrypted hook failure"
  assert_eq "0" "$(find "$TMPROOT" -maxdepth 1 -name 'vault730-offsite-enc.*' | wc -l | tr -d ' ')" \
    "encrypted hook temp dir/files cleaned up after failure"
  assert_eq "0" "$(find "$fail_offsite" -mindepth 1 | wc -l | tr -d ' ')" \
    "nothing copied offsite after encrypted hook failure"
  pass "encrypted offsite hook (stub age) roundtrip restores after decrypt + checksum"
}

test_restore_verify_only() {
  local work="$TMPROOT/restore-verify"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-verify-create.log")"
  local log="$TMPROOT/restore-verify.log"
  run_env "$log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT -u PGUSER \
    -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$dump"
  assert_eq 0 "$RC" "restore verify-only exit code"
  assert_contains "$OUT" "checksum ok" "verify-only checks checksum"
  assert_contains "$OUT" "TABLE DATA public world_state" "verify-only lists TOC"
  assert_no_secrets "$OUT" "verify-only output"
  assert_contains "$(cat "$log")" "LIST_ARGS:--list" "verify-only calls pg_restore --list"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "verify-only does not restore"
  pass "restore --verify-only lists contents without target or writes"
}

test_restore_verify_only_missing_checksum_warns() {
  local work="$TMPROOT/restore-nosha"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-nosha-create.log")"
  local copy="$TMPROOT/standalone.dump"
  cp "$dump" "$copy"
  local log="$TMPROOT/restore-nosha.log"
  run_env "$log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT -u PGUSER \
    -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --verify-only "$copy"
  assert_eq 0 "$RC" "verify-only without checksum exit code"
  assert_contains "$OUT" "WARNING: no standalone.dump.sha256" "missing checksum warning"
  pass "restore warns when checksum file is absent"
}

test_restore_checksum_mismatch_refused() {
  local work="$TMPROOT/restore-mismatch"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-mismatch-create.log")"
  local zeros
  zeros="$(printf '%064d' 0)"
  printf '%s  %s\n' "$zeros" "$(basename "$dump")" >"${dump}.sha256"
  local log="$TMPROOT/restore-mismatch.log"
  run_env "$log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --yes "$dump"
  assert_eq 6 "$RC" "checksum mismatch exit code"
  assert_no_secrets "$OUT" "checksum mismatch output"
  assert_contains "$OUT" "checksum verification failed" "checksum mismatch message"
  if [[ -f "$log" ]]; then
    assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "pg_restore not invoked on checksum mismatch"
    assert_not_contains "$(cat "$log")" "LIST_ARGS" "pg_restore --list not invoked on checksum mismatch"
  fi
  pass "restore refuses checksum mismatch before touching database"
}

test_restore_success_flags_and_env() {
  local work="$TMPROOT/restore-ok"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-ok-create.log")"
  local log="$TMPROOT/restore-ok.log"
  run_env "$log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --yes "$dump"
  assert_eq 0 "$RC" "restore success exit code"
  assert_contains "$OUT" "restore complete" "restore completion message"
  assert_contains "$OUT" "ensure the API is stopped" "restore single-writer reminder"
  assert_no_secrets "$OUT" "restore success output"
  local logged
  logged="$(cat "$log")"
  assert_contains "$logged" "LIST_ARGS:--list" "restore verifies archive first"
  assert_contains "$logged" "RESTORE_ARGS:--clean --if-exists --no-owner --exit-on-error --no-password" \
    "restore uses safe flags"
  assert_contains "$logged" "RESTORE_TARGET:host=db port=5432 user=vault db=vault pw=set" \
    "restore URL parsed into PG* target env"
  assert_no_secrets "$logged" "restore stub log"
  pass "restore success uses --clean --if-exists --no-owner and redacted env target"
}

test_restore_database_url_option_and_pg_env() {
  local work="$TMPROOT/restore-url-option"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-url-option-create.log")"
  local log="$TMPROOT/restore-url-option.log"
  local encoded_url="postgres://vault:p%40ss%3Aword@db.local:5433/vault?sslmode=require&connect_timeout=4"
  local expected_hash
  expected_hash="$(printf '%s' 'p@ss:word' | sha256sum | awk '{print $1}')"
  run_env "$log" env -u DATABASE_URL "$RESTORE_SCRIPT" --yes --database-url "$encoded_url" "$dump"
  assert_eq 0 "$RC" "restore --database-url exit code"
  assert_no_secrets "$OUT" "restore --database-url output"
  assert_contains "$(cat "$log")" "RESTORE_TARGET:host=db.local port=5433 user=vault db=vault pw=set" \
    "--database-url percent-decoded into PG* env"
  assert_contains "$(cat "$log")" "RESTORE_PGPASSWORD_SHA256:${expected_hash}" \
    "--database-url password percent-decoded"
  assert_contains "$(cat "$log")" "RESTORE_ARGS:--clean --if-exists --no-owner" \
    "--database-url restore flags"
  assert_not_contains "$(cat "$log")" "p%40ss" "--database-url raw URL not logged"

  local pg_log="$TMPROOT/restore-pgenv.log"
  run_env "$pg_log" env -u DATABASE_URL PGHOST=localhost PGPORT=5432 PGUSER=vault \
    PGDATABASE=vault PGPASSWORD=supersecret "$RESTORE_SCRIPT" --yes "$dump"
  assert_eq 0 "$RC" "restore via PG* env exit code"
  assert_contains "$OUT" "database=vault" "restore PG target description"
  assert_no_secrets "$OUT" "restore PG env output"
  assert_contains "$(cat "$pg_log")" "RESTORE_TARGET:host=localhost port=5432 user=vault db=vault pw=set" \
    "PG env passed directly"
  pass "restore supports --database-url and PG* env without leaking secrets"
}

test_restore_dry_run() {
  local work="$TMPROOT/restore-dry"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-dry-create.log")"
  local log="$TMPROOT/restore-dry.log"
  run_env "$log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" --dry-run "$dump"
  assert_eq 0 "$RC" "restore dry-run exit code"
  assert_contains "$OUT" "dry run" "restore dry-run message"
  assert_contains "$OUT" "pg_restore --clean --if-exists --no-owner --exit-on-error" \
    "restore dry-run planned command"
  assert_no_secrets "$OUT" "restore dry-run output"
  assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "restore dry-run does not restore"
  pass "restore --dry-run verifies and prints planned restore"
}

test_restore_requires_target_and_confirmation() {
  local work="$TMPROOT/restore-guards"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-guards-create.log")"
  local log="$TMPROOT/restore-guards.log"
  run_env "$log" env -u DATABASE_URL -u PGDATABASE -u PGHOST -u PGPORT -u PGUSER \
    -u PGPASSWORD -u PGPASSFILE "$RESTORE_SCRIPT" --yes "$dump"
  assert_eq 2 "$RC" "restore without target exit code"
  assert_contains "$OUT" "no restore target configured" "restore without target message"

  run_env "$log" DATABASE_URL="$FAKE_URL" "$RESTORE_SCRIPT" "$dump"
  assert_eq 8 "$RC" "restore without --yes non-interactive exit code"
  assert_contains "$OUT" "--yes" "restore refusal names --yes"
  assert_no_secrets "$OUT" "restore confirmation refusal output"
  if [[ -f "$log" ]]; then
    assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "restore not executed when confirmation refused"
  fi
  pass "restore requires explicit target and confirmation"
}

test_restore_refuses_reserved_target_unless_yes() {
  local work="$TMPROOT/restore-reserved"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-reserved-create.log")"
  local log="$TMPROOT/restore-reserved.log"
  run_env "$log" env -u DATABASE_URL "$RESTORE_SCRIPT" \
    --database-url "postgres://vault:supersecret@db:5432/postgres" "$dump"
  assert_eq 8 "$RC" "reserved target without --yes exit code"
  assert_contains "$OUT" "reserved target database 'postgres'" "reserved target refusal message"
  assert_no_secrets "$OUT" "reserved target refusal output"
  if [[ -f "$log" ]]; then
    assert_not_contains "$(cat "$log")" "RESTORE_ARGS" "reserved target not restored without --yes"
  fi

  local log_yes="$TMPROOT/restore-reserved-yes.log"
  run_env "$log_yes" env -u DATABASE_URL "$RESTORE_SCRIPT" --yes \
    --database-url "postgres://vault:supersecret@db:5432/postgres" "$dump"
  assert_eq 0 "$RC" "reserved target with --yes exit code"
  assert_contains "$OUT" "maintenance database" "reserved target warning with --yes"
  assert_no_secrets "$OUT" "reserved target --yes output"
  pass "restore refuses obvious maintenance target unless --yes"
}

test_restore_pg_restore_failure_redaction() {
  local work="$TMPROOT/restore-fail"
  local dump
  dump="$(create_dump "$work" "$TMPROOT/restore-fail-create.log")"
  local log="$TMPROOT/restore-fail.log"
  run_env "$log" DATABASE_URL="$FAKE_URL" STUB_PG_RESTORE_FAIL=1 "$RESTORE_SCRIPT" --yes "$dump"
  assert_eq 9 "$RC" "pg_restore failure exit code"
  assert_contains "$OUT" "<redacted-url>" "restore failure URL redacted"
  assert_no_secrets "$OUT" "restore failure output"
  pass "restore failure reports sanitized error"
}

test_help_and_syntax() {
  local out rc
  set +e
  out="$("$BACKUP_SCRIPT" --help 2>&1)"
  rc=$?
  set -e
  assert_eq 0 "$rc" "backup --help exit code"
  assert_contains "$out" "Usage: scripts/backup-db.sh" "backup --help usage"
  set +e
  out="$("$RESTORE_SCRIPT" --help 2>&1)"
  rc=$?
  set -e
  assert_eq 0 "$rc" "restore --help exit code"
  assert_contains "$out" "Usage: scripts/restore-db.sh" "restore --help usage"
  pass "scripts support --help"
}

# Run each test in its own subshell with errexit so one failure does not hide
# the remaining tests.
for test_fn in \
  test_backup_success_checksum_verify \
  test_backup_dry_run \
  test_backup_dry_run_hook_marker \
  test_backup_missing_target \
  test_backup_pg_env_vars \
  test_backup_url_parsing_encoded \
  test_backup_invalid_url_rejected \
  test_backup_failure_cleanup_and_redaction \
  test_backup_empty_dump_cleanup \
  test_backup_verify_failure_cleanup \
  test_backup_retention_days \
  test_backup_retention_count_and_validation \
  test_backup_retention_skips_symlinks \
  test_backup_offsite_hook \
  test_offsite_roundtrip_restore_drill \
  test_offsite_corrupted_copy_refused \
  test_offsite_encrypted_pipeline_roundtrip \
  test_restore_verify_only \
  test_restore_verify_only_missing_checksum_warns \
  test_restore_checksum_mismatch_refused \
  test_restore_success_flags_and_env \
  test_restore_database_url_option_and_pg_env \
  test_restore_dry_run \
  test_restore_requires_target_and_confirmation \
  test_restore_refuses_reserved_target_unless_yes \
  test_restore_pg_restore_failure_redaction \
  test_help_and_syntax
do
  TESTS_RUN=$((TESTS_RUN + 1))
  set +e
  ( set -e; "$test_fn" )
  test_rc=$?
  set -e
  if ((test_rc != 0)); then
    FAILED=$((FAILED + 1))
    printf 'not ok - %s\n' "$test_fn" >&2
  fi
done

if ((FAILED > 0)); then
  printf '\n%d of %d test(s) failed\n' "$FAILED" "$TESTS_RUN" >&2
  exit 1
fi
printf '\n%d test(s) passed\n' "$TESTS_RUN"
