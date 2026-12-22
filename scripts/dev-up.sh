#!/usr/bin/env bash
# Start the local VAULT730 development stack (db + api + web) with Docker
# Compose, wait until it is healthy, and optionally seed a disposable demo
# profile through the public API.
#
# Defaults are local-dev only (compose.yaml / .env.example). Secrets are never
# printed. The stack is published at http://localhost:8080.
#
# Usage:
#   scripts/dev-up.sh [--no-seed] [--no-web]
#
# Environment:
#   DEV_READY_TIMEOUT    Seconds to wait for API/web readiness (default 180)
#   DEV_DEMO_PROFILE     Seeded demo profile name (default "Demo Trader")
#   DEV_DEMO_DIFFICULTY  casual | standard | hardcore (default "standard")
#   DEV_DEMO_SEED        Set to 0 to skip seeding (same as --no-seed)
#   COMPOSE_PROJECT_NAME Optional dev-only compose project override
#                        (accepted names: vault730 or vault730-*)
#   DB_PORT              Host loopback Postgres port from compose/.env (default 5432)
#
# Requires: bash, docker with Compose v2+, curl, jq.

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

WITH_WEB=1
SEED=1
if [[ "${DEV_DEMO_SEED:-1}" == "0" ]]; then
  SEED=0
fi

usage() {
  cat <<'EOF'
Usage: scripts/dev-up.sh [--no-seed] [--no-web]

Starts the local compose stack (db + api + web), bounded-polls /api/health and
the web root, then seeds a disposable "Demo Trader" profile (standard
difficulty) via the public API unless --no-seed is given.

Options:
  --no-seed            Do not create the demo profile
  --no-web             Start only db + api (stops/removes any existing web
                       container; API stays internal, so seeding is skipped)
  -h, --help           Show this help

Environment: DEV_READY_TIMEOUT, DEV_DEMO_PROFILE, DEV_DEMO_DIFFICULTY,
DEV_DEMO_SEED, COMPOSE_PROJECT_NAME, DB_PORT. See docs/DEVELOPMENT.md.
EOF
}

fail() {
  echo "dev-up: $*" >&2
  exit 1
}

while (($# > 0)); do
  case "$1" in
    --no-seed) SEED=0 ;;
    --no-web) WITH_WEB=0 ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) fail "unknown argument: $1 (try --help)" ;;
  esac
  shift
done

command -v docker >/dev/null 2>&1 || fail "docker is required"
docker compose version >/dev/null 2>&1 || fail "docker compose (v2+) is required"
command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v jq >/dev/null 2>&1 || fail "jq is required"

READY_TIMEOUT="${DEV_READY_TIMEOUT:-180}"
[[ "${READY_TIMEOUT}" =~ ^[1-9][0-9]*$ ]] || fail "DEV_READY_TIMEOUT must be a positive integer (got: ${READY_TIMEOUT})"

compose=(docker compose)

config_json="$("${compose[@]}" config --format json)" || fail "failed to read compose.yaml (check docker and .env)"
PROJECT="$(jq -er '.name' <<<"${config_json}")" || fail "compose project name is missing"
case "${PROJECT}" in
  vault730 | vault730-*) ;;
  *) fail "refusing to start unexpected compose project '${PROJECT}' (expected vault730 or vault730-*)" ;;
esac

if [[ "${WITH_WEB}" == 1 ]]; then
  services=(db api web)
else
  if [[ -n "$("${compose[@]}" ps -aq web 2>/dev/null || true)" ]]; then
    echo "Removing existing web container (--no-web keeps host port 8080 free)."
    "${compose[@]}" rm -sf web >/dev/null
  fi
  services=(db api)
fi

echo "Starting VAULT730 local stack (project ${PROJECT}): ${services[*]}"
"${compose[@]}" up -d --build "${services[@]}"

health_body() {
  if [[ "${WITH_WEB}" == 1 ]]; then
    curl -fsS --max-time 3 "http://localhost:8080/api/health" 2>/dev/null
  else
    "${compose[@]}" exec -T api curl -fsS --max-time 3 "http://127.0.0.1:8080/api/health" 2>/dev/null
  fi
}

api_ready=0
web_ready=0
ready=0
deadline=$((SECONDS + READY_TIMEOUT))
echo "Waiting for readiness (timeout ${READY_TIMEOUT}s)..."
while ((SECONDS < deadline)); do
  if [[ "${api_ready}" == 0 ]]; then
    if body="$(health_body)" && jq -e '.status == "ok" and .database == "ok"' >/dev/null 2>&1 <<<"${body}"; then
      api_ready=1
      echo "  API ready (database ok)."
    fi
  fi
  if [[ "${WITH_WEB}" == 1 && "${web_ready}" == 0 ]]; then
    if curl -fsS --max-time 3 -o /dev/null "http://localhost:8080/" 2>/dev/null; then
      web_ready=1
      echo "  Web ready at http://localhost:8080/."
    fi
  fi
  if [[ "${api_ready}" == 1 ]]; then
    if [[ "${WITH_WEB}" == 0 || "${web_ready}" == 1 ]]; then
      ready=1
      break
    fi
  fi
  sleep 2
done

if [[ "${ready}" != 1 ]]; then
  if [[ "${WITH_WEB}" == 1 ]]; then
    fail "stack not ready within ${READY_TIMEOUT}s (API ready=${api_ready}, web ready=${web_ready}); run: make dev-logs (or raise DEV_READY_TIMEOUT)"
  else
    fail "API not ready within ${READY_TIMEOUT}s; run: make dev-logs (or raise DEV_READY_TIMEOUT)"
  fi
fi

if [[ "${WITH_WEB}" == 1 ]]; then
  if [[ "${SEED}" == 1 ]]; then
    scripts/dev-seed.sh --url "http://localhost:8080"
  else
    echo "Seed skipped (--no-seed); create a profile in the web UI or run: make dev-seed"
  fi
  echo
  echo "VAULT730 is ready at http://localhost:8080 (log in via the profile picker; no password)."
else
  if [[ "${SEED}" == 1 ]]; then
    echo "Seed skipped (--no-web): API is not published on the host; use: make dev-up"
  fi
  echo
  echo "db + api are running inside compose (API internal at api:8080, not published on the host)."
fi
echo "Logs:  make dev-logs"
echo "Stop:  make dev-down (keeps local pgdata volume)"
echo "Reset: make dev-reset (prompts before deleting local pgdata volume, then restarts fresh)"
