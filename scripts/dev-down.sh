#!/usr/bin/env bash
# Stop the local VAULT730 development stack (docker compose project).
#
# By default this preserves the local Postgres volume (vault730_pgdata).
# `--volumes` additionally deletes ONLY the project's `pgdata` volume after
# safety checks (project name + Docker volume labels); it requires `--yes` in
# non-interactive shells and otherwise prompts interactively. Never implied by
# plain `make dev-down`.
#
# Usage:
#   scripts/dev-down.sh [--volumes [--yes]]
#
# Environment:
#   COMPOSE_PROJECT_NAME Optional dev-only compose project override
#                        (accepted names: vault730 or vault730-*)
#
# Requires: bash, docker with Compose v2+, jq.

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

REMOVE_VOLUMES=0
ASSUME_YES=0

usage() {
  cat <<'EOF'
Usage: scripts/dev-down.sh [--volumes [--yes]]

Stops and removes the local compose containers/network for the vault730 dev
project. Preserves the Postgres named volume (pgdata) by default.

Options:
  --volumes   Also remove ONLY this project's pgdata volume after verifying
              the compose project name and volume labels
  --yes, -y   Skip the interactive confirmation for --volumes (required when
              stdin is not a terminal)
  -h, --help  Show this help

See docs/DEVELOPMENT.md.
EOF
}

fail() {
  echo "dev-down: $*" >&2
  exit 1
}

while (($# > 0)); do
  case "$1" in
    --volumes) REMOVE_VOLUMES=1 ;;
    --yes | -y) ASSUME_YES=1 ;;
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
command -v jq >/dev/null 2>&1 || fail "jq is required"

compose=(docker compose)
config_json="$("${compose[@]}" config --format json)" || fail "failed to read compose.yaml (check docker and .env)"
PROJECT="$(jq -er '.name' <<<"${config_json}")" || fail "compose project name is missing"
VOLUME="$(jq -er '.volumes.pgdata.name // empty' <<<"${config_json}")" || true

case "${PROJECT}" in
  vault730 | vault730-*) ;;
  *) fail "refusing to operate on unexpected compose project '${PROJECT}' (expected vault730 or vault730-*)" ;;
esac

if [[ "${REMOVE_VOLUMES}" == 1 ]]; then
  [[ -n "${VOLUME}" ]] || fail "could not resolve the project pgdata volume name from compose config"
  [[ "${VOLUME}" == "${PROJECT}_pgdata" ]] || fail "refusing to remove unexpected volume '${VOLUME}' for project '${PROJECT}'"
  if [[ "${ASSUME_YES}" != 1 ]]; then
    if [[ -t 0 ]]; then
      printf 'Remove the local dev Postgres volume %s? [y/N] ' "${VOLUME}"
      read -r reply
      case "${reply}" in
        y | Y | yes | YES) ;;
        *) fail "aborted (volume preserved)" ;;
      esac
    else
      fail "--volumes requires --yes in a non-interactive shell"
    fi
  fi
fi

"${compose[@]}" down

if [[ "${REMOVE_VOLUMES}" == 1 ]]; then
  if docker volume inspect "${VOLUME}" >/dev/null 2>&1; then
    vol_project="$(docker volume inspect --format '{{ index .Labels "com.docker.compose.project" }}' "${VOLUME}")"
    vol_name="$(docker volume inspect --format '{{ index .Labels "com.docker.compose.volume" }}' "${VOLUME}")"
    [[ "${vol_project}" == "${PROJECT}" ]] || fail "refusing to remove volume '${VOLUME}': compose project label '${vol_project}' != '${PROJECT}'"
    [[ "${vol_name}" == "pgdata" ]] || fail "refusing to remove volume '${VOLUME}': compose volume label '${vol_name}' != 'pgdata'"
    docker volume rm "${VOLUME}" >/dev/null
    echo "Removed local dev volume ${VOLUME}."
  else
    echo "Local dev volume ${VOLUME} does not exist; nothing to remove."
  fi
  echo "Stopped local dev stack for project ${PROJECT} (containers and volume removed)."
else
  echo "Stopped local dev stack for project ${PROJECT} (containers removed; volume preserved)."
fi
