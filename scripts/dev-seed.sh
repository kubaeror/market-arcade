#!/usr/bin/env bash
# Seed a disposable local-dev demo profile through the public HTTP API.
#
# No credentials or cookies are needed: the public profile picker API is
# unauthenticated. This script never prints secrets, never selects a session
# (so it does not create an active session or a session cookie), and is
# idempotent by profile name. The profile has no password; the browser picker
# selects it and receives the HttpOnly `vault_session` cookie.
#
# Usage:
#   scripts/dev-seed.sh [--url URL] [--name NAME] [--difficulty LEVEL]
#
# Environment:
#   DEV_API_URL          API/web origin (default http://localhost:8080)
#   DEV_DEMO_PROFILE     Profile name (default "Demo Trader")
#   DEV_DEMO_DIFFICULTY  casual | standard | hardcore (default "standard")
#
# Requires: bash, curl, jq.

set -euo pipefail

API_URL="${DEV_API_URL:-http://localhost:8080}"
NAME="${DEV_DEMO_PROFILE:-Demo Trader}"
DIFFICULTY="${DEV_DEMO_DIFFICULTY:-standard}"

usage() {
  cat <<'EOF'
Usage: scripts/dev-seed.sh [--url URL] [--name NAME] [--difficulty LEVEL]

Seeds one disposable demo profile via POST /api/profiles for immediate play in
the local dev stack. Existing profile names are reused; creation is skipped
(exit 0) when another profile has an active session.

Options:
  --url URL            API/web origin (default: $DEV_API_URL or http://localhost:8080)
  --name NAME          Profile name, 1-24 chars (default: $DEV_DEMO_PROFILE or "Demo Trader")
  --difficulty LEVEL   casual | standard | hardcore (default: $DEV_DEMO_DIFFICULTY or standard)
  -h, --help           Show this help

No secrets are used or printed. See docs/DEVELOPMENT.md.
EOF
}

fail() {
  echo "dev-seed: $*" >&2
  exit 1
}

while (($# > 0)); do
  case "$1" in
    --url)
      (($# >= 2)) || fail "--url requires a value"
      API_URL="$2"
      shift 2
      ;;
    --name)
      (($# >= 2)) || fail "--name requires a value"
      NAME="$2"
      shift 2
      ;;
    --difficulty)
      (($# >= 2)) || fail "--difficulty requires a value"
      DIFFICULTY="$2"
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      fail "unknown argument: $1 (try --help)"
      ;;
  esac
done

API_URL="${API_URL%/}"
[[ -n "${API_URL}" ]] || fail "--url must not be empty"
[[ -n "${NAME}" ]] || fail "--name must not be empty"
[[ ${#NAME} -le 24 ]] || fail "--name must be at most 24 characters"
case "${DIFFICULTY}" in
  casual | standard | hardcore) ;;
  *) fail "--difficulty must be casual, standard or hardcore (got: ${DIFFICULTY})" ;;
esac

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v jq >/dev/null 2>&1 || fail "jq is required"

BODY=""
STATUS=""

# request METHOD PATH [JSON_BODY]
request() {
  local method="$1" path="$2" data="${3:-}" raw=""
  local -a args=(-sS --max-time 10 -X "${method}" -w $'\n%{http_code}')
  if [[ -n "${data}" ]]; then
    args+=(-H 'Content-Type: application/json' --data "${data}")
  fi
  if ! raw="$(curl "${args[@]}" "${API_URL}${path}")"; then
    fail "request failed: ${method} ${path} (${API_URL}); is the local stack running? Try: make dev-up"
  fi
  STATUS="${raw##*$'\n'}"
  BODY="${raw%$'\n'*}"
}

error_code() {
  jq -r '.error.code // empty' <<<"${BODY}" 2>/dev/null || true
}

request GET /api/profiles
if [[ "${STATUS}" != "200" ]]; then
  fail "GET /api/profiles returned HTTP ${STATUS}${BODY:+ (error: $(error_code))}"
fi

existing_id="$(jq -r --arg name "${NAME}" \
  '[.items[]? | select((.name // "" | ascii_downcase) == ($name | ascii_downcase))][0].id // empty' \
  <<<"${BODY}" 2>/dev/null || true)"
if [[ -n "${existing_id}" ]]; then
  echo "Demo profile '${NAME}' already exists (id ${existing_id}); nothing to seed."
  exit 0
fi

active_session="$(jq -r \
  'if .active_session == null then "" else (.active_session.profile_name // .active_session.profile_id // "active") end' \
  <<<"${BODY}" 2>/dev/null || true)"
if [[ -n "${active_session}" ]]; then
  echo "Seed skipped: profile session '${active_session}' is active (POST /api/profiles requires no active session)."
  echo "Leave that session in the web UI (or use the profile picker) and rerun: make dev-seed"
  exit 0
fi

payload="$(jq -cn --arg name "${NAME}" --arg difficulty "${DIFFICULTY}" \
  '{name: $name, difficulty: $difficulty}')"
request POST /api/profiles "${payload}"
case "${STATUS}" in
  201)
    created_id="$(jq -er '.profile.id' <<<"${BODY}" 2>/dev/null)" || fail "profile created but response was not valid JSON"
    created_name="$(jq -r '.profile.name // empty' <<<"${BODY}" 2>/dev/null || true)"
    echo "Seeded demo profile '${created_name:-$NAME}' (difficulty ${DIFFICULTY}, id ${created_id})."
    echo "Open the web UI and select it in the profile picker; no password or operator key is needed."
    ;;
  409)
    code="$(error_code)"
    case "${code}" in
      profile_name_taken)
        echo "Demo profile '${NAME}' already exists; nothing to seed."
        ;;
      session_active)
        echo "Seed skipped: another profile session is active; leave it in the web UI and rerun: make dev-seed"
        ;;
      profile_limit)
        fail "profile limit reached (12 active profiles); retire one in the operator UI or run: make dev-reset"
        ;;
      *)
        fail "POST /api/profiles returned HTTP 409 (${code:-unknown conflict})"
        ;;
    esac
    ;;
  *)
    fail "POST /api/profiles returned HTTP ${STATUS} ($(error_code))"
    ;;
esac
