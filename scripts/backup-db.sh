#!/usr/bin/env bash
# VAULT730 PostgreSQL backup script.
#
# Creates a compressed custom-format dump (pg_dump -Fc), writes a .sha256
# checksum, verifies the archive with pg_restore --list, optionally runs an
# offsite copy hook, and prunes old backups using strict filename matching
# inside BACKUP_DIR only.
#
# The target database is read from DATABASE_URL (parsed into PG* env vars in a
# subshell so the URL/password never appear in argv) or from the standard PG*
# environment variables (PGHOST/PGPORT/PGUSER/PGDATABASE/PGPASSWORD/PGPASSFILE).
# Secrets and full connection URLs are never printed.
#
# Usage: scripts/backup-db.sh [--dry-run] [--help]
#
# Environment:
#   DATABASE_URL            PostgreSQL connection URL (preferred in Coolify).
#   PG*                     libpq env vars when DATABASE_URL is unset.
#   BACKUP_DIR              Output directory (default: ./backups).
#   BACKUP_RETENTION_DAYS   Delete own dumps older than N days (default: 7).
#   BACKUP_RETENTION_COUNT  If set, keep only the newest N own dumps instead.
#   BACKUP_OFFSITE_CMD      Optional shell command run after verification with
#                           $1=<dump> and $2=<checksum file>; also exported as
#                           BACKUP_FILE / BACKUP_SHA256_FILE. Command is not
#                           echoed to logs.
#
# Exit codes:
#   0 success, 2 usage/config, 3 missing dependency, 4 pg_dump failed,
#   5 archive verification failed, 6 checksum verification failed,
#   7 offsite hook failed, 8 retention failed.

set -euo pipefail
umask 077

PREFIX="vault730-db"

EXIT_USAGE=2
EXIT_DEP=3
EXIT_DUMP=4
EXIT_VERIFY=5
EXIT_CHECKSUM=6
EXIT_OFFSITE=7
EXIT_RETENTION=8

log() {
  printf '[backup-db] %s\n' "$*" >&2
}

die() {
  local code="${1:-1}"
  shift || true
  printf '[backup-db] ERROR: %s\n' "$*" >&2
  exit "$code"
}

usage() {
  cat <<'EOF'
Usage: scripts/backup-db.sh [--dry-run] [--help]

Create a verified, checksummed PostgreSQL custom-format backup.

Options:
  --dry-run   Validate configuration and print the planned paths without
              writing, copying, or deleting anything.
  -h, --help  Show this help.

Environment:
  DATABASE_URL            postgres:// or postgresql:// URL with host and
                          database (parsed into PG* vars; never logged).
  PGHOST/PGPORT/PGUSER/   Used when DATABASE_URL is unset (PGPASSWORD /
  PGDATABASE/PGPASSWORD   PGPASSFILE also honored by libpq).
  BACKUP_DIR              Backup directory (default: ./backups).
  BACKUP_RETENTION_DAYS   Delete own dumps older than N days (default: 7).
  BACKUP_RETENTION_COUNT  Keep only the newest N own dumps (overrides days).
  BACKUP_OFFSITE_CMD      Shell hook run with $1=dump and $2=checksum file.
  PGCONNECT_TIMEOUT       libpq connect timeout in seconds (default: 10).

Files are named vault730-db-<UTC YYYYMMDDTHHMMSSZ>.dump / .dump.sha256.
Retention only considers regular, non-symlink files in BACKUP_DIR whose names
match that exact pattern; symlinks and unrelated files are never touched.
Requires pg_dump, pg_restore, and sha256sum.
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
    sanitize <"$file" | sed "s/^/[backup-db] ${label}: /" >&2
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

# Run pg_dump with URL-derived PG* variables in the child environment only, so
# a password/URL never reaches argv or outer logs.
run_pg_dump() {
  local out_file="$1" err_file="$2" kv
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
    env "${env_args[@]}" pg_dump -Fc --no-password -f "$out_file" 2>"$err_file"
  else
    pg_dump -Fc --no-password -f "$out_file" 2>"$err_file"
  fi
}

DRY_RUN=0
while (($# > 0)); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --dry-run)
      DRY_RUN=1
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

BACKUP_DIR="${BACKUP_DIR:-./backups}"
RETENTION_DAYS="${BACKUP_RETENTION_DAYS:-7}"
RETENTION_COUNT="${BACKUP_RETENTION_COUNT:-}"
OFFSITE_CMD="${BACKUP_OFFSITE_CMD:-}"
PGCONNECT_TIMEOUT="${PGCONNECT_TIMEOUT:-10}"

[[ -n "$BACKUP_DIR" ]] || die "$EXIT_USAGE" "BACKUP_DIR must not be empty"
[[ "$BACKUP_DIR" != *$'\n'* ]] || die "$EXIT_USAGE" "BACKUP_DIR must not contain newlines"

[[ "$RETENTION_DAYS" =~ ^[1-9][0-9]*$ ]] || \
  die "$EXIT_USAGE" "BACKUP_RETENTION_DAYS must be a positive integer (got: $RETENTION_DAYS)"
if [[ -n "$RETENTION_COUNT" ]]; then
  [[ "$RETENTION_COUNT" =~ ^[1-9][0-9]*$ ]] || \
    die "$EXIT_USAGE" "BACKUP_RETENTION_COUNT must be a positive integer (got: $RETENTION_COUNT)"
fi

USE_URL=0
TARGET_DESC=""
if [[ -n "${DATABASE_URL:-}" ]]; then
  USE_URL=1
  TARGET_DESC="DATABASE_URL (redacted)"
elif [[ -n "${PGDATABASE:-}${PGHOST:-}${PGPORT:-}${PGUSER:-}${PGPASSWORD:-}${PGPASSFILE:-}" ]]; then
  pg_db="${PGDATABASE:-}"
  pg_host="${PGHOST:-local}"
  if [[ ! "$pg_db" =~ ^[A-Za-z0-9_.-]+$ ]]; then
    pg_db="<redacted>"
  fi
  if [[ ! "$pg_host" =~ ^[A-Za-z0-9_.:-]+$ ]]; then
    pg_host="<redacted>"
  fi
  TARGET_DESC="PG* environment (host=${pg_host}, database=${pg_db:-<default>})"
else
  die "$EXIT_USAGE" "no database target configured: set DATABASE_URL or PG* variables (PGHOST/PGPORT/PGUSER/PGDATABASE/PGPASSWORD/PGPASSFILE)"
fi
if ((USE_URL)); then
  parse_database_url "$DATABASE_URL" || \
    die "$EXIT_USAGE" "DATABASE_URL is not a valid PostgreSQL URI with host and database (use PG* env vars for other conninfo forms)"
fi

for cmd in pg_dump pg_restore sha256sum mktemp sed date env; do
  command -v "$cmd" >/dev/null 2>&1 || die "$EXIT_DEP" "required command not found: $cmd"
done

# Capture the UTC timestamp once for the whole run.
read -r STAMP NOW_EPOCH < <(date -u '+%Y%m%dT%H%M%SZ %s')
[[ "$STAMP" =~ ^[0-9]{8}T[0-9]{6}Z$ ]] || die "$EXIT_USAGE" "failed to capture UTC timestamp"
[[ "$NOW_EPOCH" =~ ^[0-9]+$ ]] || die "$EXIT_USAGE" "failed to capture UTC epoch"

BASE_NAME="${PREFIX}-${STAMP}.dump"
FINAL_DUMP="${BACKUP_DIR%/}/${BASE_NAME}"
FINAL_SHA="${FINAL_DUMP}.sha256"

if [[ -n "$RETENTION_COUNT" ]]; then
  RETENTION_DESC="keep newest ${RETENTION_COUNT} matching dumps"
else
  RETENTION_DESC="delete matching dumps older than ${RETENTION_DAYS} days"
fi

if ((DRY_RUN)); then
  log "dry run: no files will be written, copied, or deleted"
  log "target: ${TARGET_DESC}"
  log "backup dir: ${BACKUP_DIR}"
  log "dump file: ${FINAL_DUMP}"
  log "checksum file: ${FINAL_SHA}"
  log "retention: ${RETENTION_DESC}"
  if [[ -n "$OFFSITE_CMD" ]]; then
    log "offsite hook: configured (command redacted)"
  fi
  exit 0
fi

if ! mkdir -p -- "$BACKUP_DIR"; then
  die "$EXIT_USAGE" "cannot create BACKUP_DIR: $BACKUP_DIR"
fi
[[ -d "$BACKUP_DIR" ]] || die "$EXIT_USAGE" "BACKUP_DIR is not a directory: $BACKUP_DIR"
[[ -w "$BACKUP_DIR" ]] || die "$EXIT_USAGE" "BACKUP_DIR is not writable: $BACKUP_DIR"

if [[ -e "$FINAL_DUMP" || -e "$FINAL_SHA" ]]; then
  die "$EXIT_USAGE" "backup for timestamp ${STAMP} already exists in ${BACKUP_DIR}"
fi

TMP_DUMP=""
TMP_SHA=""
TMP_LIST=""
TMP_ERR=""
cleanup() {
  [[ -n "$TMP_DUMP" && -e "$TMP_DUMP" ]] && rm -f -- "$TMP_DUMP"
  [[ -n "$TMP_SHA" && -e "$TMP_SHA" ]] && rm -f -- "$TMP_SHA"
  [[ -n "$TMP_LIST" && -e "$TMP_LIST" ]] && rm -f -- "$TMP_LIST"
  [[ -n "$TMP_ERR" && -e "$TMP_ERR" ]] && rm -f -- "$TMP_ERR"
  return 0
}
trap cleanup EXIT

TMP_DUMP="$(mktemp "${BACKUP_DIR%/}/.${BASE_NAME}.XXXXXX.tmp")"
TMP_SHA="$(mktemp "${BACKUP_DIR%/}/.${BASE_NAME}.XXXXXX.sha.tmp")"
TMP_LIST="$(mktemp "${TMPDIR:-/tmp}/vault730-backup-list.XXXXXX")"
TMP_ERR="$(mktemp "${TMPDIR:-/tmp}/vault730-backup-err.XXXXXX")"

log "backing up ${TARGET_DESC} to ${FINAL_DUMP}"
export PGCONNECT_TIMEOUT

set +e
run_pg_dump "$TMP_DUMP" "$TMP_ERR"
dump_rc=$?
set -e

if ((dump_rc != 0)); then
  print_sanitized_error "pg_dump" "$TMP_ERR"
  die "$EXIT_DUMP" "pg_dump failed (exit ${dump_rc}); no backup written"
fi
if [[ ! -s "$TMP_DUMP" ]]; then
  die "$EXIT_DUMP" "pg_dump produced an empty dump; no backup written"
fi

set +e
pg_restore --list "$TMP_DUMP" >"$TMP_LIST" 2>"$TMP_ERR"
list_rc=$?
set -e
if ((list_rc != 0)); then
  print_sanitized_error "pg_restore --list" "$TMP_ERR"
  die "$EXIT_VERIFY" "archive verification failed (pg_restore --list exit ${list_rc}); no backup written"
fi
if [[ ! -s "$TMP_LIST" ]]; then
  die "$EXIT_VERIFY" "archive verification failed (empty table of contents); no backup written"
fi

if ! DIGEST="$(sha256sum -- "$TMP_DUMP" | awk '{print $1}')"; then
  die "$EXIT_CHECKSUM" "failed to compute sha256 checksum; no backup written"
fi
[[ "$DIGEST" =~ ^[0-9a-f]{64}$ ]] || die "$EXIT_CHECKSUM" "unexpected sha256 output; no backup written"
printf '%s  %s\n' "$DIGEST" "$BASE_NAME" >"$TMP_SHA"

# Publish atomically: move fully written dump then its checksum into place.
if ! mv -f -- "$TMP_DUMP" "$FINAL_DUMP"; then
  die "$EXIT_CHECKSUM" "failed to move dump into place: $FINAL_DUMP"
fi
TMP_DUMP=""
if ! mv -f -- "$TMP_SHA" "$FINAL_SHA"; then
  rm -f -- "$FINAL_DUMP"
  die "$EXIT_CHECKSUM" "failed to move checksum into place: $FINAL_SHA"
fi
TMP_SHA=""

# Verify the published file against its checksum file.
if ! (cd -- "$BACKUP_DIR" && sha256sum -c --status -- "${BASE_NAME}.sha256"); then
  rm -f -- "$FINAL_DUMP" "$FINAL_SHA"
  die "$EXIT_CHECKSUM" "published checksum verification failed; backup removed"
fi

if [[ -n "$OFFSITE_CMD" ]]; then
  log "running offsite hook"
  : >"$TMP_ERR"
  set +e
  BACKUP_FILE="$FINAL_DUMP" BACKUP_SHA256_FILE="$FINAL_SHA" \
    sh -c "$OFFSITE_CMD" vault730-offsite "$FINAL_DUMP" "$FINAL_SHA" >"$TMP_ERR" 2>&1
  offsite_rc=$?
  set -e
  if ((offsite_rc != 0)); then
    # Never print hook output/command: it may contain secrets. Local backup
    # stays in place for manual retry/offsite copy.
    die "$EXIT_OFFSITE" "offsite hook failed (exit ${offsite_rc}); local backup kept at ${FINAL_DUMP}"
  fi
fi

# Retention: strictly own regular, non-symlink vault730-db-<UTC>.dump files
# directly in BACKUP_DIR. Never remove symlinks or non-regular entries.
remove_own_dump_pair() {
  local dump_path="$1"
  local sha_path="${dump_path}.sha256"
  if [[ -L "$dump_path" || ! -f "$dump_path" ]]; then
    log "retention: skipping non-regular dump ${dump_path##*/}"
    return 0
  fi
  if [[ -L "$sha_path" || ( -e "$sha_path" && ! -f "$sha_path" ) ]]; then
    log "retention: skipping non-regular checksum for ${dump_path##*/}"
    return 0
  fi
  log "retention: deleting ${dump_path##*/}"
  rm -f -- "$dump_path" "$sha_path" || return 1
  return 0
}

prune_own_backups() {
  local dumps=() kept=0
  local path name ts cutoff_stamp idx
  local old_glob=""
  shopt -s nullglob
  for path in "$BACKUP_DIR/${PREFIX}-"*.dump; do
    name="${path##*/}"
    if [[ "$name" =~ ^vault730-db-[0-9]{8}T[0-9]{6}Z\.dump$ ]] &&
      [[ ! -L "$path" && -f "$path" ]]; then
      dumps+=("$path")
    fi
  done
  shopt -u nullglob
  # Glob expansion is lexicographic; filenames embed UTC timestamps.
  if [[ -n "$RETENTION_COUNT" ]]; then
    kept="${#dumps[@]}"
    for ((idx = 0; idx < kept - RETENTION_COUNT; idx++)); do
      old_glob="${dumps[$idx]}"
      remove_own_dump_pair "$old_glob" || return 1
    done
  else
    cutoff_stamp="$(date -u -d "@$((NOW_EPOCH - RETENTION_DAYS * 86400))" +%Y%m%dT%H%M%SZ)"
    for path in "${dumps[@]}"; do
      name="${path##*/}"
      ts="${name#"${PREFIX}-"}"
      ts="${ts%.dump}"
      if [[ "$ts" < "$cutoff_stamp" ]]; then
        remove_own_dump_pair "$path" || return 1
      fi
    done
  fi
  return 0
}

if ! prune_own_backups; then
  die "$EXIT_RETENTION" "retention pruning failed; new backup kept at ${FINAL_DUMP}"
fi

size_bytes="$(wc -c <"$FINAL_DUMP" | tr -d '[:space:]')"
log "backup ok: ${FINAL_DUMP} (${size_bytes} bytes, sha256 ${DIGEST})"
log "checksum file: ${FINAL_SHA}"
