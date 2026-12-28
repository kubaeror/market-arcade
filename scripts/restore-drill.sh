#!/usr/bin/env bash
# VAULT730 automated backup restore drill.
#
# Verifies an existing backup dump with scripts/restore-db.sh --verify-only,
# restores it into an explicit scratch target (never the source/production
# database), runs an optional verification command, and enforces a bounded
# restore RTO budget. Uses no network beyond the explicitly configured target,
# prints no secrets/URLs, and exits non-zero on any failure.
#
# Usage:
#   scripts/restore-drill.sh --dump DUMP --target-url URL [--dry-run]
#                            [--yes] [--verify-cmd CMD] [--json]
#                            [--rto-budget-ms N]
#
# Environment:
#   DATABASE_URL / PG*             Source database env checked only to refuse
#                                  target == source (optional).
#   RESTORE_DRILL_RTO_BUDGET_MS    Default RTO budget in ms (900000 = 15 min).
#
# Exit codes:
#   0 success, 2 usage/config, 5 dump verification failed,
#   8 confirmation refused (missing --yes), 9 restore failed,
#   10 verification command failed, 11 RTO budget exceeded.

set -euo pipefail
umask 077

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
RESTORE_SCRIPT="$SCRIPT_DIR/restore-db.sh"

EXIT_USAGE=2
EXIT_DEP=3
EXIT_VERIFY=5
EXIT_CONFIRM=8
EXIT_RESTORE=9
EXIT_VERIFY_CMD=10
EXIT_RTO=11

log() {
  printf '[restore-drill] %s\n' "$*" >&2
}

die() {
  local code="${1:-1}"
  shift || true
  printf '[restore-drill] ERROR: %s\n' "$*" >&2
  exit "$code"
}

usage() {
  cat <<'EOF'
Usage: scripts/restore-drill.sh --dump DUMP --target-url URL [options]

Safe restore drill: verify a dump, restore into an explicit scratch target,
optionally run a verification command, and enforce an RTO budget.

Required:
  --dump PATH           Verified backup dump (with optional .sha256 file).
  --target-url URL      Explicit scratch PostgreSQL URL (never production/source).

Options:
  --dry-run             Verify the dump and print/dry-run the restore plan only.
  --yes                 Required for an actual restore into the scratch target.
  --verify-cmd CMD      Shell command run after restore with DRILL_DATABASE_URL
                        exported; non-zero exit fails the drill.
  --rto-budget-ms N     Max allowed restore+verify duration (default 900000).
  --json                Emit a one-line machine-readable success report.
  -h, --help            Show this help.

Safety: refuses the source DATABASE_URL as target, requires --yes for any
restore, never prints URLs/credentials, and leaves restore-db.sh in control of
checksum/archive verification and confirmation semantics.
EOF
}

json_escape() {
  local s="$1"
  s="${s//\\/\\\\}"
  s="${s//\"/\\\"}"
  s="${s//$'\n'/\\n}"
  s="${s//$'\r'/\\r}"
  s="${s//$'\t'/\\t}"
  printf '%s' "$s"
}

now_ms() {
  local ns
  ns="$(date +%N 2>/dev/null || true)"
  if [[ "$ns" =~ ^[0-9]+$ ]]; then
    printf '%s' "$(( $(date +%s) * 1000 + 10#${ns} / 1000000 ))"
  else
    printf '%s' "$(( $(date +%s) * 1000 ))"
  fi
}

DUMP=""
TARGET_URL="${RESTORE_DRILL_TARGET_URL:-}"
VERIFY_CMD=""
DRY_RUN=0
YES=0
JSON=0
RTO_BUDGET_MS="${RESTORE_DRILL_RTO_BUDGET_MS:-900000}"

while (($# > 0)); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --dump)
      (($# >= 2)) || die "$EXIT_USAGE" "--dump requires a value"
      DUMP="$2"
      shift
      ;;
    --dump=*)
      DUMP="${1#*=}"
      ;;
    --target-url)
      (($# >= 2)) || die "$EXIT_USAGE" "--target-url requires a value"
      TARGET_URL="$2"
      shift
      ;;
    --target-url=*)
      TARGET_URL="${1#*=}"
      ;;
    --verify-cmd)
      (($# >= 2)) || die "$EXIT_USAGE" "--verify-cmd requires a value"
      VERIFY_CMD="$2"
      shift
      ;;
    --verify-cmd=*)
      VERIFY_CMD="${1#*=}"
      ;;
    --rto-budget-ms)
      (($# >= 2)) || die "$EXIT_USAGE" "--rto-budget-ms requires a value"
      RTO_BUDGET_MS="$2"
      shift
      ;;
    --rto-budget-ms=*)
      RTO_BUDGET_MS="${1#*=}"
      ;;
    --dry-run)
      DRY_RUN=1
      ;;
    --yes|-y)
      YES=1
      ;;
    --json)
      JSON=1
      ;;
    --)
      shift
      break
      ;;
    -*)
      die "$EXIT_USAGE" "unknown option: ${1%%=*} (try --help)"
      ;;
    *)
      die "$EXIT_USAGE" "unexpected argument (try --help)"
      ;;
  esac
  shift
done
(($# == 0)) || die "$EXIT_USAGE" "unexpected argument (try --help)"

[[ -n "$DUMP" ]] || die "$EXIT_USAGE" "missing --dump PATH (try --help)"
[[ -f "$DUMP" ]] || die "$EXIT_USAGE" "dump file not found: $DUMP"
[[ -s "$DUMP" ]] || die "$EXIT_USAGE" "dump file is empty: $DUMP"
[[ -n "$TARGET_URL" ]] || die "$EXIT_USAGE" "missing --target-url URL (try --help)"
[[ "$RTO_BUDGET_MS" =~ ^[0-9]+$ ]] || die "$EXIT_USAGE" "--rto-budget-ms must be a non-negative integer"

for cmd in bash sha256sum date; do
  command -v "$cmd" >/dev/null 2>&1 || die "$EXIT_DEP" "required command not found: $cmd"
done
[[ -f "$RESTORE_SCRIPT" ]] || die "$EXIT_DEP" "restore script not found: $RESTORE_SCRIPT"

if [[ -n "${DATABASE_URL:-}" && "$TARGET_URL" == "$DATABASE_URL" ]]; then
  die "$EXIT_USAGE" "refusing target equal to source DATABASE_URL; point at a disposable scratch database"
fi
if ((!DRY_RUN && !YES)); then
  die "$EXIT_CONFIRM" "refusing restore drill without --yes (scratch target restores require explicit confirmation)"
fi

DUMP_BASE="$(basename -- "$DUMP")"
DUMP_BASE_JSON="$(json_escape "$DUMP_BASE")"

# RTO clock includes archive verification, restore and the optional verify
# command. Start it before --verify-only so verification time is counted.
START_MS="$(now_ms)"

# Always verify checksum/archive first without mutating anything.
set +e
VERIFY_OUT="$("$RESTORE_SCRIPT" --verify-only "$DUMP" 2>&1)"
verify_rc=$?
set -e
if ((verify_rc != 0)); then
  printf '%s\n' "$VERIFY_OUT" >&2
  die "$verify_rc" "dump verification failed; refusing restore drill"
fi
log "dump verified: $DUMP_BASE"

if ((DRY_RUN)); then
  set +e
  DRY_OUT="$(DATABASE_URL="$TARGET_URL" "$RESTORE_SCRIPT" --dry-run "$DUMP" 2>&1)"
  dry_rc=$?
  set -e
  if ((dry_rc != 0)); then
    printf '%s\n' "$DRY_OUT" >&2
    die "$dry_rc" "restore dry-run failed"
  fi
  log "dry run: no database changes"
  log "would restore verified dump into configured scratch target"
  if [[ -n "$VERIFY_CMD" ]]; then
    log "would run verify command (output suppressed in dry-run)"
  fi
  if ((JSON)); then
    printf '{"schema":"restore_drill.v1","status":"dry_run_ok","dump":"%s","elapsed_ms":0,"rto_budget_ms":%s,"verified":true,"restored":false,"verify_cmd":%s}\n' \
      "$DUMP_BASE_JSON" "$RTO_BUDGET_MS" "$([[ -n "$VERIFY_CMD" ]] && printf true || printf false)"
  else
    log "restore-drill dry-run ok"
  fi
  exit 0
fi

set +e
RESTORE_OUT="$(DATABASE_URL="$TARGET_URL" "$RESTORE_SCRIPT" --yes "$DUMP" 2>&1)"
restore_rc=$?
set -e
if ((restore_rc != 0)); then
  printf '%s\n' "$RESTORE_OUT" >&2
  die "$restore_rc" "restore failed"
fi
log "restore complete: $DUMP_BASE"

VERIFY_CMD_RAN=false
if [[ -n "$VERIFY_CMD" ]]; then
  VERIFY_CMD_RAN=true
  set +e
  DRILL_DATABASE_URL="$TARGET_URL" sh -c "$VERIFY_CMD"
  verify_cmd_rc=$?
  set -e
  if ((verify_cmd_rc != 0)); then
    die "$EXIT_VERIFY_CMD" "verify command failed (exit $verify_cmd_rc)"
  fi
  log "verify command passed"
fi

END_MS="$(now_ms)"
ELAPSED_MS=$((END_MS - START_MS))
if ((ELAPSED_MS < 0)); then ELAPSED_MS=0; fi
if ((ELAPSED_MS > RTO_BUDGET_MS)); then
  die "$EXIT_RTO" "restore drill took ${ELAPSED_MS} ms, exceeding RTO budget ${RTO_BUDGET_MS} ms"
fi

if ((JSON)); then
  printf '{"schema":"restore_drill.v1","status":"ok","dump":"%s","elapsed_ms":%s,"rto_budget_ms":%s,"verified":true,"restored":true,"verify_cmd":%s}\n' \
    "$DUMP_BASE_JSON" "$ELAPSED_MS" "$RTO_BUDGET_MS" "$VERIFY_CMD_RAN"
else
  log "restore-drill ok elapsed_ms=${ELAPSED_MS} rto_budget_ms=${RTO_BUDGET_MS}"
fi
