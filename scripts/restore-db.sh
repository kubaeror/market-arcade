#!/usr/bin/env bash
# VAULT730 PostgreSQL restore script.
#
# Restores a custom-format dump produced by scripts/backup-db.sh (or pg_dump
# -Fc), after verifying its .sha256 checksum when present and listing the
# archive with pg_restore. The restore uses --clean --if-exists --no-owner
# --exit-on-error. A URL target is parsed into PG* env vars in a subshell so
# the URL/password never appear in argv, and secrets/URLs are never printed.
#
# IMPORTANT: stop the API before restoring. VAULT730 has a single in-memory
# world writer and one durable JSONB snapshot; writes racing a restore can be
# lost or interleaved. Keep exactly one API replica after restart.
#
# Usage:
#   scripts/restore-db.sh [--verify-only | --dry-run] [--yes]
#                         [--database-url URL] DUMP
#
# Environment:
#   DATABASE_URL   Target URL (or pass --database-url), or PG* variables:
#                  PGHOST/PGPORT/PGUSER/PGDATABASE/PGPASSWORD/PGPASSFILE.
#
# Exit codes:
#   0 success, 2 usage/config/target missing, 3 missing dependency,
#   5 dump verification failed, 6 checksum mismatch, 8 confirmation refused
#   or reserved target refused, 9 pg_restore failed.

set -euo pipefail
umask 077

EXIT_USAGE=2
EXIT_DEP=3
EXIT_VERIFY=5
EXIT_CHECKSUM=6
EXIT_CONFIRM=8
EXIT_RESTORE=9

log() {
  printf '[restore-db] %s\n' "$*" >&2
}

die() {
  local code="${1:-1}"
  shift || true
  printf '[restore-db] ERROR: %s\n' "$*" >&2
  exit "$code"
}

usage() {
  cat <<'EOF'
Usage: scripts/restore-db.sh [--verify-only | --dry-run] [--yes]
                             [--database-url URL] DUMP

Verify and restore a VAULT730 PostgreSQL custom-format dump.

Options:
  --verify-only       Verify checksum (if .sha256 exists), run pg_restore
                      --list, print the archive table of contents, and exit.
                      No target database is required or contacted.
  --dry-run           Verify dump and target, print the planned restore, and
                      exit without changing the database.
  -y, --yes           Skip interactive confirmation (required for unattended
                      restores, including reserved targets like "postgres").
  --database-url URL  Target connection URL (prefer DATABASE_URL env to keep
                      the URL out of shell history/process arguments).
  -h, --help          Show this help.

Target selection:
  Set DATABASE_URL or --database-url (postgres:// or postgresql:// URL with
  host and database), or explicit PG* env vars
  (PGHOST/PGPORT/PGUSER/PGDATABASE/PGPASSWORD/PGPASSFILE). If none is set,
  the script refuses to run instead of falling back to libpq defaults.

Safety:
  Stop the API before restoring: only one writer may own the world snapshot.
  Obvious maintenance databases (postgres, template0, template1) require
  --yes and trigger a loud warning. A checksum file DUMP.sha256 is verified
  when present; a missing checksum is reported as a warning.
  Restore command: pg_restore --clean --if-exists --no-owner --exit-on-error.
  The target database must already exist.
EOF
}

sanitize() {
  sed -E \
    -e 's#postgres(ql)?://[^[:space:]"`]+#<redacted-url>#g' \
    -e 's#([Pp][Aa][Ss][Ss][Ww][Oo][Rr][Dd][[:space:]]*=[[:space:]]*)[^[:space:]]+#\1<redacted>#g' \
    -e 's#([Pp][Aa][Ss][Ss][Ww][Oo][Rr][Dd][[:space:]]*:[[:space:]]*)[^[:space:]]+#\1<redacted>#g'
}

print_sanitized_error() {
  local label="$1"
  local file="$2"
  if [[ -s "$file" ]]; then
    sanitize <"$file" | sed "s/^/[restore-db] ${label}: /" >&2
  fi
}

url_decode_into() {
  local input="$1" out="" i char hex
  for ((i = 0; i < ${#input}; i++)); do
    char="${input:i:1}"
    if [[ "$char" == "%" && "${input:i+1:2}" =~ ^[0-9A-Fa-f]{2}$ ]]; then
      hex="${input:i+1:2}"
      printf -v char '%b' "\\x${hex}"
      i=$((i + 2))
    fi
    out+="$char"
  done
  DECODED="$out"
}

# Parse a postgres:// URL into PG* parameters without echo/argv exposure.
# Sets PARSE_HOST/PORT/USER/PASSWORD/DATABASE/HAS_PASSWORD/SSLMODE/...
parse_database_url() {
  local url="$1" rest authority path query userinfo hostport user pass host port
  local keyval key val after env_key
  local -a query_parts=()
  PARSE_HOST=""
  PARSE_PORT=""
  PARSE_USER=""
  PARSE_PASSWORD=""
  PARSE_DATABASE=""
  PARSE_HAS_PASSWORD=0
  PARSE_SSLMODE=""
  PARSE_CONNECT_TIMEOUT=""
  PARSE_APPNAME=""
  PARSE_OPTIONS=""
  PARSE_TARGET_ATTRS=""
  PARSE_EXTRA_ENV=()
  if [[ "$url" == postgres://* ]]; then
    rest="${url#postgres://}"
  elif [[ "$url" == postgresql://* ]]; then
    rest="${url#postgresql://}"
  else
    return 1
  fi
  [[ -n "$rest" ]] || return 1
  rest="${rest%%#*}"
  if [[ "$rest" == *\?* ]]; then
    query="${rest#*\?}"
    rest="${rest%%\?*}"
  else
    query=""
  fi
  if [[ "$rest" == */* ]]; then
    authority="${rest%%/*}"
    path="${rest#*/}"
  else
    authority="$rest"
    path=""
  fi
  [[ -n "$authority" ]] || return 1
  if [[ "$authority" == *@* ]]; then
    userinfo="${authority%@*}"
    hostport="${authority##*@}"
  else
    userinfo=""
    hostport="$authority"
  fi
  if [[ -n "$userinfo" ]]; then
    if [[ "$userinfo" == *:* ]]; then
      user="${userinfo%%:*}"
      pass="${userinfo#*:}"
      PARSE_HAS_PASSWORD=1
    else
      user="$userinfo"
      pass=""
    fi
  else
    user=""
    pass=""
  fi
  if [[ "$hostport" == \[*\]* ]]; then
    host="${hostport#\[}"
    host="${host%%\]*}"
    after="${hostport#*\]}"
    if [[ "$after" == :* ]]; then
      port="${after#:}"
    else
      port=""
    fi
  elif [[ "$hostport" == *:* ]]; then
    host="${hostport%:*}"
    port="${hostport##*:}"
  else
    host="$hostport"
    port=""
  fi
  url_decode_into "$host"
  PARSE_HOST="$DECODED"
  url_decode_into "$user"
  PARSE_USER="$DECODED"
  url_decode_into "$pass"
  PARSE_PASSWORD="$DECODED"
  url_decode_into "$path"
  PARSE_DATABASE="$DECODED"
  if [[ -n "$port" ]]; then
    [[ "$port" =~ ^[0-9]+$ ]] || return 1
    PARSE_PORT="$port"
  fi
  if [[ -n "$query" ]]; then
    IFS='&' read -r -a query_parts <<<"$query"
    for keyval in "${query_parts[@]}"; do
      [[ -n "$keyval" ]] || continue
      if [[ "$keyval" == *=* ]]; then
        key="${keyval%%=*}"
        val="${keyval#*=}"
      else
        key="$keyval"
        val=""
      fi
      url_decode_into "$key"
      key="$DECODED"
      url_decode_into "$val"
      val="$DECODED"
      case "${key,,}" in
        sslmode) PARSE_SSLMODE="$val" ;;
        connect_timeout) PARSE_CONNECT_TIMEOUT="$val" ;;
        application_name) PARSE_APPNAME="$val" ;;
        options) PARSE_OPTIONS="$val" ;;
        target_session_attrs) PARSE_TARGET_ATTRS="$val" ;;
        *)
          if [[ "${key,,}" =~ ^[a-z_]+$ ]]; then
            env_key="PG${key^^}"
            PARSE_EXTRA_ENV+=("${env_key//_/}=${val}")
          fi
          ;;
      esac
    done
  fi
  [[ -n "$PARSE_HOST" && -n "$PARSE_DATABASE" ]] || return 1
  return 0
}

# Run pg_restore with URL-derived PG* variables in the child environment only,
# so a password/URL never reaches argv or outer logs.
run_pg_restore() {
  local dump_path="$1" err_file="$2" kv
  if ((USE_URL)); then
    local -a env_args=(
      -u PGHOST -u PGPORT -u PGUSER -u PGPASSWORD -u PGDATABASE
      -u PGSSLMODE -u PGAPPNAME -u PGOPTIONS -u PGTARGETSESSIONATTRS
      "PGHOST=$PARSE_HOST" "PGDATABASE=$PARSE_DATABASE"
    )
    if [[ -n "$PARSE_PORT" ]]; then env_args+=("PGPORT=$PARSE_PORT"); fi
    if [[ -n "$PARSE_USER" ]]; then env_args+=("PGUSER=$PARSE_USER"); fi
    if ((PARSE_HAS_PASSWORD)); then env_args+=("PGPASSWORD=$PARSE_PASSWORD"); fi
    if [[ -n "$PARSE_SSLMODE" ]]; then env_args+=("PGSSLMODE=$PARSE_SSLMODE"); fi
    if [[ -n "$PARSE_APPNAME" ]]; then env_args+=("PGAPPNAME=$PARSE_APPNAME"); fi
    if [[ -n "$PARSE_OPTIONS" ]]; then env_args+=("PGOPTIONS=$PARSE_OPTIONS"); fi
    if [[ -n "$PARSE_TARGET_ATTRS" ]]; then env_args+=("PGTARGETSESSIONATTRS=$PARSE_TARGET_ATTRS"); fi
    if [[ -n "$PARSE_CONNECT_TIMEOUT" ]]; then env_args+=("PGCONNECT_TIMEOUT=$PARSE_CONNECT_TIMEOUT"); fi
    for kv in "${PARSE_EXTRA_ENV[@]}"; do
      env_args+=("$kv")
    done
    env "${env_args[@]}" pg_restore --clean --if-exists --no-owner --exit-on-error --no-password "$dump_path" 2>"$err_file"
  else
    pg_restore --clean --if-exists --no-owner --exit-on-error --no-password "$dump_path" 2>"$err_file"
  fi
}

DRY_RUN=0
VERIFY_ONLY=0
YES=0
DUMP=""
TARGET_URL="${DATABASE_URL:-}"
TARGET_SOURCE="DATABASE_URL"
while (($# > 0)); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --verify-only)
      VERIFY_ONLY=1
      ;;
    --dry-run)
      DRY_RUN=1
      ;;
    -y|--yes)
      YES=1
      ;;
    --database-url)
      (($# >= 2)) || die "$EXIT_USAGE" "--database-url requires a value"
      TARGET_URL="$2"
      TARGET_SOURCE="--database-url"
      shift
      ;;
    --database-url=*)
      TARGET_URL="${1#*=}"
      TARGET_SOURCE="--database-url"
      ;;
    --)
      shift
      break
      ;;
    -*)
      die "$EXIT_USAGE" "unknown option: ${1%%=*} (try --help)"
      ;;
    *)
      [[ -z "$DUMP" ]] || die "$EXIT_USAGE" "unexpected extra argument (try --help)"
      DUMP="$1"
      ;;
  esac
  shift
done
if (($# > 0)); then
  [[ -z "$DUMP" ]] || die "$EXIT_USAGE" "unexpected extra argument (try --help)"
  DUMP="$1"
  shift
fi
(($# == 0)) || die "$EXIT_USAGE" "unexpected extra argument (try --help)"

if ((VERIFY_ONLY && DRY_RUN)); then
  die "$EXIT_USAGE" "--verify-only and --dry-run are mutually exclusive"
fi
[[ -n "$DUMP" ]] || die "$EXIT_USAGE" "missing DUMP path (try --help)"
[[ -f "$DUMP" ]] || die "$EXIT_USAGE" "dump file not found: $DUMP"
[[ -s "$DUMP" ]] || die "$EXIT_USAGE" "dump file is empty: $DUMP"

for cmd in pg_restore sha256sum sed env; do
  command -v "$cmd" >/dev/null 2>&1 || die "$EXIT_DEP" "required command not found: $cmd"
done

DUMP_DIR="$(cd -- "$(dirname -- "$DUMP")" && pwd)" || die "$EXIT_USAGE" "cannot resolve dump directory"
DUMP_BASE="$(basename -- "$DUMP")"
DUMP_PATH="${DUMP_DIR}/${DUMP_BASE}"
SHA_FILE="${DUMP_PATH}.sha256"

if [[ -f "$SHA_FILE" ]]; then
  SHA_BASE="$(basename -- "$SHA_FILE")"
  set +e
  (cd -- "$DUMP_DIR" && sha256sum -c --status -- "$SHA_BASE") 2>/dev/null
  sha_rc=$?
  set -e
  if ((sha_rc != 0)); then
    die "$EXIT_CHECKSUM" "checksum verification failed for ${DUMP_BASE}; refusing to restore"
  fi
  log "checksum ok: ${DUMP_BASE}.sha256"
else
  log "WARNING: no ${DUMP_BASE}.sha256 checksum file found; skipping checksum verification"
fi

TMP_LIST=""
TMP_ERR=""
cleanup() {
  [[ -n "$TMP_LIST" && -e "$TMP_LIST" ]] && rm -f -- "$TMP_LIST"
  [[ -n "$TMP_ERR" && -e "$TMP_ERR" ]] && rm -f -- "$TMP_ERR"
  return 0
}
trap cleanup EXIT

TMP_LIST="$(mktemp "${TMPDIR:-/tmp}/vault730-restore-list.XXXXXX")"
TMP_ERR="$(mktemp "${TMPDIR:-/tmp}/vault730-restore-err.XXXXXX")"

set +e
pg_restore --list "$DUMP_PATH" >"$TMP_LIST" 2>"$TMP_ERR"
list_rc=$?
set -e
if ((list_rc != 0)); then
  print_sanitized_error "pg_restore --list" "$TMP_ERR"
  die "$EXIT_VERIFY" "dump verification failed (pg_restore --list exit ${list_rc})"
fi
if [[ ! -s "$TMP_LIST" ]]; then
  die "$EXIT_VERIFY" "dump verification failed (empty table of contents)"
fi
TOC_ENTRIES="$(wc -l <"$TMP_LIST" | tr -d '[:space:]')"
log "archive verified: ${TOC_ENTRIES} table-of-contents lines"

if ((VERIFY_ONLY)); then
  cat -- "$TMP_LIST"
  exit 0
fi

# Resolve the explicit restore target (verify-only never needs one).
USE_URL=0
TARGET_DESC=""
DB_NAME=""
if [[ -n "$TARGET_URL" ]]; then
  USE_URL=1
  TARGET_DESC="${TARGET_SOURCE} (redacted)"
  parse_database_url "$TARGET_URL" || \
    die "$EXIT_USAGE" "${TARGET_SOURCE} is not a valid PostgreSQL URI with host and database (use PG* env vars for other conninfo forms)"
  DB_NAME="$PARSE_DATABASE"
elif [[ -n "${PGDATABASE:-}${PGHOST:-}${PGPORT:-}${PGUSER:-}${PGPASSWORD:-}${PGPASSFILE:-}" ]]; then
  pg_db="${PGDATABASE:-}"
  pg_host="${PGHOST:-local}"
  DB_NAME="$pg_db"
  if [[ ! "$pg_db" =~ ^[A-Za-z0-9_.-]+$ ]]; then
    pg_db="<redacted>"
  fi
  if [[ ! "$pg_host" =~ ^[A-Za-z0-9_.:-]+$ ]]; then
    pg_host="<redacted>"
  fi
  TARGET_DESC="PG* environment (host=${pg_host}, database=${pg_db:-<default>})"
  if [[ -z "$DB_NAME" ]]; then
    DB_NAME="${PGUSER:-}"
  fi
else
  die "$EXIT_USAGE" "no restore target configured: set DATABASE_URL/--database-url or explicit PG* variables"
fi
DB_NAME_LOWER="$(printf '%s' "$DB_NAME" | tr '[:upper:]' '[:lower:]')"
RESERVED_TARGET=0
case "$DB_NAME_LOWER" in
  postgres|template0|template1)
    RESERVED_TARGET=1
    ;;
esac

if ((RESERVED_TARGET)); then
  log "WARNING: target database '${DB_NAME}' looks like a maintenance database, not the VAULT730 database"
fi

if ((DRY_RUN)); then
  log "dry run: no database changes"
  log "dump: ${DUMP_PATH}"
  log "target: ${TARGET_DESC}"
  log "would run: pg_restore --clean --if-exists --no-owner --exit-on-error --no-password <dump>"
  log "remember to stop the API before an actual restore"
  exit 0
fi

if ((RESERVED_TARGET && !YES)); then
  if [[ -t 0 ]]; then
    printf '[restore-db] DANGER: restore into maintenance database "%s".\n' "$DB_NAME" >&2
    printf '[restore-db] Type the database name "%s" to confirm: ' "$DB_NAME" >&2
    IFS= read -r answer || answer=""
    [[ "$answer" == "$DB_NAME" ]] || die "$EXIT_CONFIRM" "confirmation did not match; restore aborted"
  else
    die "$EXIT_CONFIRM" "refusing to restore into reserved target database '${DB_NAME}' without --yes"
  fi
elif ((!YES)); then
  if [[ -t 0 ]]; then
    printf '[restore-db] This will overwrite database objects in %s with %s.\n' "$TARGET_DESC" "$DUMP_BASE" >&2
    if [[ -z "$DB_NAME" ]]; then
      printf '[restore-db] Stop the API first. Type "yes" to confirm: ' >&2
      IFS= read -r answer || answer=""
      [[ "$answer" == "yes" ]] || die "$EXIT_CONFIRM" "confirmation did not match; restore aborted"
    else
      printf '[restore-db] Stop the API first. Type the target database name "%s" to confirm: ' "$DB_NAME" >&2
      IFS= read -r answer || answer=""
      [[ "$answer" == "$DB_NAME" ]] || die "$EXIT_CONFIRM" "confirmation did not match; restore aborted"
    fi
  else
    die "$EXIT_CONFIRM" "refusing to restore without confirmation (pass --yes for unattended restore)"
  fi
fi

log "restoring ${DUMP_BASE} into ${TARGET_DESC}"
log "ensure the API is stopped; keeping a single API writer after restart"
export PGCONNECT_TIMEOUT="${PGCONNECT_TIMEOUT:-10}"

: >"$TMP_ERR"
set +e
run_pg_restore "$DUMP_PATH" "$TMP_ERR"
restore_rc=$?
set -e
if ((restore_rc != 0)); then
  print_sanitized_error "pg_restore" "$TMP_ERR"
  die "$EXIT_RESTORE" "pg_restore failed (exit ${restore_rc}); database may be partially restored, investigate before restarting the API"
fi

log "restore complete: ${TOC_ENTRIES} table-of-contents lines loaded into ${TARGET_DESC}"
log "start the API (one replica), check /api/health, and run the post-deploy smoke"
